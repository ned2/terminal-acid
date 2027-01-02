//! Reads the TOML files that describe the components and the settings. It is
//! strict, and every mistake says which line it is on. Finding the files is up to
//! others, as not every place that this runs in has a disk.

use std::collections::BTreeMap;

use toml_edit::{Document, Item, TableLike, TomlError};

use crate::signals::{Link, Signal};
use crate::slider::{MAX_PARAMS, Param};

/// What was read, or what is wrong with it.
pub type Read<T> = Result<T, String>;

/// Reads a whole file. Whatever `read` doesn't ask for is a mistake.
pub fn file<T>(text: &str, read: impl FnOnce(&mut Fields) -> Read<T>) -> Read<T> {
    parse(text, |f| f.read(read))?
}

/// The same, but it is up to `read` what to do about mistakes.
pub fn parse<T>(text: &str, read: impl FnOnce(Fields) -> T) -> Read<T> {
    let document = Document::parse(text).map_err(|e| not_toml(text, &e))?;
    Ok(read(Fields::new(text, 1, document.as_table())))
}

/// What to say about a file that isn't valid TOML.
pub fn not_toml(text: &str, e: &TomlError) -> String {
    let line = line_at(text, e.span().map_or(0, |s| s.start));
    format!("line {line}: {}", e.message().replace('\n', ", "))
}

pub fn line_at(text: &str, at: usize) -> usize {
    1 + text.bytes().take(at).filter(|b| *b == b'\n').count()
}

/// A table, or a part of one in braces.
pub struct Fields<'a> {
    text: &'a str,
    line: usize,
    table: &'a dyn TableLike,
    /// What can be in it, which is what has been asked for.
    known: Vec<&'static str>,
}

impl<'a> Fields<'a> {
    fn new(text: &'a str, line: usize, table: &'a dyn TableLike) -> Self {
        Self {
            text,
            line,
            table,
            known: Vec::new(),
        }
    }

    fn read<T>(mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        let result = read(&mut self)?;
        match self.unknown().into_iter().next() {
            Some(mistake) => Err(mistake),
            None => Ok(result),
        }
    }

    /// What is wrong with each entry that nothing has asked for.
    pub fn unknown(&self) -> Vec<String> {
        let keys = self.table.iter().map(|(key, _)| key);
        keys.filter(|key| !self.known.contains(key))
            .map(|key| {
                let message = format!("no `{key}` goes here, only {}", self.known.join(", "));
                self.wrong(key, &message)
            })
            .collect()
    }

    /// The line that something in here is on, or that this begins on.
    fn line_of(&self, key: &str) -> usize {
        let key = self.table.get_key_value(key).and_then(|(k, _)| k.span());
        key.map_or(self.line, |s| line_at(self.text, s.start))
    }

    pub fn wrong(&self, key: &str, what: &str) -> String {
        format!("line {}: {what}", self.line_of(key))
    }

    /// Whether this is in it, for what can be left out.
    pub fn has(&mut self, key: &'static str) -> bool {
        self.known.push(key);
        self.table.contains_key(key)
    }

    fn get<T>(
        &mut self,
        key: &'static str,
        what: &str,
        pick: impl FnOnce(&'a Item) -> Option<T>,
    ) -> Read<T> {
        self.known.push(key);
        let item = self
            .table
            .get(key)
            .ok_or_else(|| format!("line {}: `{key}` is missing", self.line))?;
        pick(item).ok_or_else(|| self.wrong(key, &format!("`{key}` has to be {what}")))
    }

    pub fn text(&mut self, key: &'static str) -> Read<&'a str> {
        self.get(key, "a text in quotes", Item::as_str)
    }

    pub fn flag(&mut self, key: &'static str) -> Read<bool> {
        self.get(key, "true or false", Item::as_bool)
    }

    pub fn number(&mut self, key: &'static str) -> Read<f64> {
        self.get(key, "a number", number)
    }

    /// A number that has to be in this range.
    pub fn number_in(&mut self, key: &'static str, (min, max): (f64, f64)) -> Read<f64> {
        let n = self.number(key)?;
        if (min..=max).contains(&n) {
            return Ok(n);
        }
        Err(self.wrong(key, &format!("`{key}` has to be from {min} to {max}")))
    }

    /// The place of a name among these.
    pub fn one_of(&mut self, key: &'static str, names: &[&str]) -> Read<usize> {
        let chosen = self.text(key)?;
        names.iter().position(|n| *n == chosen).ok_or_else(|| {
            self.wrong(
                key,
                &format!("`{key}` has to be one of {}", names.join(", ")),
            )
        })
    }

    pub fn names(&mut self, key: &'static str) -> Read<Vec<&'a str>> {
        self.get(key, "a list of names", |i| {
            i.as_array()?.iter().map(|v| v.as_str()).collect()
        })
    }

    pub fn signals(&mut self, key: &'static str) -> Read<Vec<Signal>> {
        let names = self.names(key)?;
        let signals = names.iter().map(|n| self.signal(key, n));
        let signals = signals.collect::<Read<Vec<_>>>()?;
        match signals.is_empty() {
            true => Err(self.wrong(key, &format!("`{key}` needs at least one"))),
            false => Ok(signals),
        }
    }

    fn signal(&self, key: &str, name: &str) -> Read<Signal> {
        Signal::named(name).ok_or_else(|| {
            let all = Signal::ALL.map(Signal::name).join(", ");
            self.wrong(
                key,
                &format!("there is no signal called {name}, only {all}"),
            )
        })
    }

    pub fn table<T>(
        &mut self,
        key: &'static str,
        read: impl FnOnce(&mut Fields<'a>) -> Read<T>,
    ) -> Read<T> {
        let table = self.get(key, "a table", Item::as_table_like)?;
        Fields::new(self.text, self.line_of(key), table).read(read)
    }

    /// Every table of a list, as in `[[component]]`.
    pub fn tables(&mut self, key: &'static str) -> Vec<Fields<'a>> {
        self.known.push(key);
        let list = self.table.get(key).and_then(Item::as_array_of_tables);
        let tables = list.into_iter().flatten();
        tables
            .map(|t| {
                let line = t.span().map_or(self.line, |s| line_at(self.text, s.start));
                Fields::new(self.text, line, t)
            })
            .collect()
    }

    /// Everything in a table: its name, and either a number or what is in the
    /// braces. Anything else is a mistake.
    pub fn entries(&mut self, key: &'static str) -> Read<Vec<Read<(&'a str, Entry<'a>)>>> {
        let table = self.get(key, "a table", Item::as_table_like)?;
        let fields = Fields::new(self.text, self.line_of(key), table);
        let entries = table.iter().map(|(name, item)| {
            if let Some(n) = number(item) {
                return Ok((name, Entry::Number(n)));
            }
            let message = || format!("`{name}` has to be a number, or have a value in braces");
            let inner = item.as_table_like();
            let inner = inner.ok_or_else(|| fields.wrong(name, &message()))?;
            let inner = Fields::new(fields.text, fields.line_of(name), inner);
            Ok((name, Entry::Table(inner)))
        });
        Ok(entries.collect())
    }

    /// Two numbers, the lower one first.
    pub fn ends(&mut self, key: &'static str) -> Read<(f64, f64)> {
        let (min, max) = self.get(key, "two numbers, as in [0, 1]", |i| {
            let ends: Vec<_> = i.as_array()?.iter().cloned().map(Item::Value).collect();
            match ends.as_slice() {
                [min, max] => Some((number(min)?, number(max)?)),
                _ => None,
            }
        })?;
        if min >= max {
            let message = format!("`{key}` has to go from low to high");
            return Err(self.wrong(key, &message));
        }
        Ok((min, max))
    }

    /// What a slider follows, the clock first, and how much that adds to its value
    /// when the signal is at its highest.
    pub fn follows(&mut self) -> Read<[Option<(Signal, f64)>; 2]> {
        let what = "signals and strengths, as in { bass = 0.5 }";
        let table = self.get("follows", what, Item::as_table_like)?;
        let mut all = [None; 2];
        for (name, item) in table.iter() {
            let signal = self.signal("follows", name)?;
            let amount = number(item)
                .ok_or_else(|| self.wrong("follows", &format!("`{name}` has to be a number")))?;
            if all[signal.kind() as usize]
                .replace((signal, amount))
                .is_some()
            {
                let message = "a slider can follow one clock and one thing that is heard, not two";
                return Err(self.wrong("follows", message));
            }
        }
        Ok(all)
    }

    /// The slider with this name.
    pub fn slider(&mut self, key: &'static str, place: Place) -> Read<Param> {
        self.table(key, |f| slider(key, f, place))
    }

    /// Every entry, whatever it is called, as a slider. For `amount`, which every
    /// component has, its file only says what is different.
    fn sliders(&mut self) -> Read<Vec<Param>> {
        let mut params = Vec::new();
        for (name, item) in self.table.iter() {
            if name == "amount"
                && !item
                    .as_table_like()
                    .is_some_and(|t| t.contains_key("label"))
            {
                continue;
            }
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if !name.chars().all(plain) || name.starts_with(|c: char| c.is_ascii_digit()) {
                return Err(self.wrong(name, &format!("a shader can't use the name `{name}`")));
            }
            let Some(table) = item.as_table_like() else {
                let message = format!("`{name}` needs a label, range, step and value, in braces");
                return Err(self.wrong(name, &message));
            };
            let fields = Fields::new(self.text, self.line_of(name), table);
            params.push(fields.read(|f| slider(name, f, Place::Component))?);
        }
        Ok(params)
    }
}

/// Something in a table of sliders.
pub enum Entry<'a> {
    Number(f64),
    Table(Fields<'a>),
}

pub fn number(item: &Item) -> Option<f64> {
    let whole = item.as_integer().map(|n| n as f64);
    item.as_float().or(whole).filter(|n| n.is_finite())
}

/// Where a slider is. Only those of components can follow something, and only the
/// settings say what their numbers count.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Component,
    Settings,
}

fn slider(name: &str, f: &mut Fields, place: Place) -> Read<Param> {
    let label = f.text("label")?.to_owned();
    let (min, max) = f.ends("range")?;
    let step = f.number("step")?;
    if step <= 0.0 {
        return Err(f.wrong("step", "`step` has to be more than 0"));
    }
    let value = f.number_in("value", (min, max))? as f32;
    let unit = match place == Place::Settings && f.has("unit") {
        true => f.text("unit")?.to_owned(),
        false => String::new(),
    };
    let follows = match place == Place::Component && f.has("follows") {
        true => follows(f, max - min)?,
        false => [None; 2],
    };
    Ok(Param {
        name: name.to_owned(),
        label,
        min: min as f32,
        max: max as f32,
        step: step as f32,
        times: None,
        decimals: step.to_string().split_once('.').map_or(0, |(_, d)| d.len()),
        default: value,
        value,
        unit,
        follows,
        shipped: (value, follows),
    })
}

/// A file with nothing but sliders.
pub fn sliders(text: &str) -> Read<Vec<Param>> {
    file(text, |f| {
        let table = f.get("sliders", "a table", Item::as_table_like)?;
        Fields::new(f.text, f.line_of("sliders"), table).sliders()
    })
}

/// What a slider follows, as shares of its range.
fn follows(f: &mut Fields, range: f64) -> Read<[Option<Link>; 2]> {
    let amounts = f.follows()?;
    for (signal, amount) in amounts.into_iter().flatten() {
        // A little more may be from rounding.
        if (amount / range).abs() > 1.0 + 1e-6 {
            let name = signal.name();
            let message = format!("`{name}` has to be a number from {} to {range}", -range);
            return Err(f.wrong("follows", &message));
        }
    }
    Ok(amounts.map(|a| {
        a.map(|(signal, amount)| Link {
            signal,
            depth: (amount / range) as f32,
        })
    }))
}

/// The sliders of many components, each in a table with its name.
pub fn by_component(text: &str) -> Read<BTreeMap<String, Vec<Param>>> {
    parse(text, |f| {
        let components = f.table.iter().filter_map(|(name, item)| {
            let table = item.as_table_like()?;
            Some((name, Fields::new(f.text, f.line_of(name), table)))
        });
        components
            .map(|(name, mut f)| Ok((name.to_owned(), f.sliders()?)))
            .collect()
    })?
}

/// What the file beside a component's shader says.
pub struct Spec {
    pub title: String,
    pub is_source: bool,
    /// Where it is drawn among those of its kind, if it is new in a patch. Without
    /// one it goes last.
    pub layer: f64,
    pub params: Vec<Param>,
}

impl Spec {
    pub fn read(text: &str) -> Read<Self> {
        file(text, |f| {
            let title = f.text("title")?.to_owned();
            let is_source = f.one_of("kind", &["source", "operator"])? == 0;
            f.text("about")?;
            let layer = match f.has("layer") {
                true => f.number("layer")?,
                false => f64::INFINITY,
            };
            let mut params = match f.has("sliders") {
                true => {
                    let table = f.get("sliders", "a table", Item::as_table_like)?;
                    Fields::new(f.text, f.line_of("sliders"), table).sliders()?
                }
                false => Vec::new(),
            };
            params.retain(|p| p.name != "amount"); // that isn't the shader's
            if params.len() > MAX_PARAMS {
                let message = format!("{} sliders; the most is {MAX_PARAMS}", params.len());
                return Err(f.wrong("sliders", &message));
            }
            Ok(Self {
                title,
                is_source,
                layer,
                params,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"title = "Ball"
kind = "source"
about = "a ball"

[sliders]
size = { label = "Size", range = [0.5, 2.5], step = 0.05, value = 1, follows = { bass = 0.5, wave = -2 } }
speed = { label = "Spin", range = [-4, 4], step = 1, value = 0 }
"#;

    #[test]
    fn a_component_is_read_in_order() {
        let spec = Spec::read(GOOD).unwrap();
        assert!(spec.title == "Ball" && spec.is_source);
        let size = &spec.params[0];
        assert_eq!((size.min, size.max, size.step), (0.5, 2.5, 0.05));
        assert_eq!((size.default, size.value, size.decimals), (1.0, 1.0, 2));
        // Shares of the range, the clock first.
        let depths = size.follows.map(|l| l.map(|l| (l.signal, l.depth)));
        let want = [(Signal::Wave, -1.0), (Signal::Bass, 0.25)].map(Some);
        assert_eq!(depths, want);
        let speed = &spec.params[1];
        assert_eq!((speed.name.as_str(), speed.decimals), ("speed", 0));
        assert_eq!(speed.follows, [None; 2]);
        let bare = GOOD.split("[sliders]").next().unwrap();
        assert!(Spec::read(bare).unwrap().params.is_empty());
    }

    #[test]
    fn mistakes_name_the_line() {
        for (from, to, line, want) in [
            ("title = ", "title ", 1, ""),
            ("title = \"Ball\"", "", 1, "`title` is missing"),
            ("source", "sauce", 2, "one of source, operator"),
            ("about =", "abuot =", 1, "`about` is missing"),
            ("[sliders]", "[slides]", 5, "no `slides` goes here"),
            ("step = 1, ", "", 7, "`step` is missing"),
            ("step = 1", "step = 0", 7, "more than 0"),
            ("value = 0", "value = 9", 7, "from -4 to 4"),
            ("value = 0", "value = nan", 7, "a number"),
            ("value = 0", "default = 0", 7, "`value` is missing"),
            ("value = 0", "value = 0, unit = \"s\"", 7, "no `unit` goes"),
            ("[-4, 4]", "[4, -4]", 7, "low to high"),
            ("[-4, 4]", "[4]", 7, "two numbers"),
            ("\nspeed", "\nsp-eed", 7, "can't use the name"),
            ("bass", "base", 6, "no signal called base, only pulse, bar"),
            ("bass = 0.5", "bass = 2.1", 6, "from -2 to 2"),
            ("bass", "slow", 6, "not two"),
            (
                "{ label = \"Spin\", range = [-4, 4], step = 1, value = 0 }",
                "3",
                7,
                "in braces",
            ),
        ] {
            assert!(GOOD.contains(from), "{from}");
            let bad = GOOD.replacen(from, to, 1);
            let error = Spec::read(&bad).err().expect(to);
            let start = format!("line {line}: ");
            assert!(
                error.starts_with(&start) && error.contains(want),
                "{to}: {error}"
            );
            assert!(!error.contains('\n'), "{error}");
        }
    }
}
