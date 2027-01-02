//! Your own settings and defaults, in files that only say what differs from what
//! ships. This lays them over that, and writes down what you want to keep.
//!
//! One mistake never costs you the rest of a file. Finding the files is up to
//! others, as not every place that this runs in has a disk.

use toml_edit::{Document, DocumentMut, Item, Table, TableLike, Value};

use crate::patch::tidy;
use crate::slider::Param;
use crate::spec::{Read, line_at, not_toml, number, sliders};

/// What your files can say about a slider, in the order that it is put in: where the
/// value may go depends on the range.
const KEYS: [&str; 5] = ["range", "step", "label", "value", "follows"];

/// What ships with yours over it, and what had to be skipped.
pub struct Laid {
    pub text: String,
    pub mistakes: Vec<String>,
}

/// Lays your file over one that ships. `check` reads the result, and says what is
/// wrong with it. This only fails if yours isn't TOML at all.
pub fn lay(shipped: &str, yours: &str, check: &dyn Fn(&str) -> Read<()>) -> Read<Laid> {
    let mut lay = Lay::new(shipped, yours, check)?;
    let over = lay.over.clone();
    lay.section(&[], over.as_table());
    Ok(lay.done())
}

/// The sliders of a component that ships, after the one that they all have. The
/// component's file can say how that one differs.
pub fn with_amount(spec: &str, amount: &Param) -> Read<Laid> {
    let mut all = amount.write();
    let own: DocumentMut = spec.parse().unwrap_or_default();
    let mut over = None;
    for (name, item) in own
        .get("sliders")
        .and_then(Item::as_table_like)
        .iter()
        .flat_map(|t| t.iter())
    {
        if name == "amount" {
            over = Some(item);
        } else {
            all += &format!("{name} = {}\n", item.to_string().trim());
        }
    }
    let all = format!("[sliders]\n{all}");
    let check = |text: &str| sliders(text).map(drop);
    let mut lay = Lay::new(&all, spec, &check)?;
    if let Some(over) = over {
        lay.setting(&["sliders", "amount"], over);
    }
    Ok(lay.done())
}

struct Lay<'a> {
    yours: &'a str,
    /// The same file twice: one knows the lines, and parts of the other can be used
    /// elsewhere.
    lines: Document<&'a str>,
    over: DocumentMut,
    result: DocumentMut,
    check: &'a dyn Fn(&str) -> Read<()>,
    mistakes: Vec<String>,
}

impl<'a> Lay<'a> {
    fn new(shipped: &str, yours: &'a str, check: &'a dyn Fn(&str) -> Read<()>) -> Read<Self> {
        let lines = Document::parse(yours).map_err(|e| not_toml(yours, &e))?;
        Ok(Self {
            yours,
            lines,
            over: yours.parse().unwrap_or_default(),
            result: shipped.parse().expect("what ships is valid"),
            check,
            mistakes: Vec::new(),
        })
    }

    fn done(self) -> Laid {
        Laid {
            text: self.result.to_string(),
            mistakes: self.mistakes,
        }
    }

    fn wrong(&mut self, path: &[&str], what: &str) {
        let (key, folders) = path.split_last().expect("it is about something");
        let mut table: Option<&dyn TableLike> = Some(self.lines.as_table());
        for folder in folders {
            table = table.and_then(|t| t.get(folder)?.as_table_like());
        }
        let key = table.and_then(|t| t.get_key_value(key)?.0.span());
        let line = line_at(self.yours, key.map_or(0, |s| s.start));
        self.mistakes.push(format!("line {line}: {what}"));
    }

    fn section(&mut self, path: &[&str], over: &dyn TableLike) {
        for (key, item) in over.iter() {
            let path = [path, &[key]].concat();
            let there = find(self.result.as_item(), &path);
            let inner = there.and_then(Item::as_table_like);
            let is_section = inner.is_some_and(|t| !t.contains_key("value"));
            match item.as_table_like() {
                _ if there.is_none() => {
                    let folder = find(self.result.as_item(), &path[..path.len() - 1]);
                    let all = folder.and_then(Item::as_table_like);
                    let all: Vec<&str> = all.iter().flat_map(|t| t.iter()).map(|e| e.0).collect();
                    let all = all.join(", ");
                    self.wrong(&path, &format!("no `{key}` here, only {all}"));
                }
                Some(table) if is_section => self.section(&path, table),
                None if is_section => self.wrong(&path, &format!("`{key}` has to be a table")),
                _ => self.setting(&path, item),
            }
        }
    }

    /// Puts in one setting, which is either a slider or something plain. In a slider,
    /// each part is tried by itself, so that the others still count.
    fn setting(&mut self, path: &[&str], item: &Item) {
        let there = find(self.result.as_item(), path);
        if there.and_then(Item::as_table_like).is_none() {
            return self.put(path, None, item);
        }
        let Some(parts) = item.as_table_like() else {
            return self.put(path, Some("value"), item);
        };
        let strange = parts.iter().filter(|(k, _)| !KEYS.contains(k));
        for (key, _) in strange {
            let all = "value, follows, range, step, label";
            let message = format!("no `{key}` goes here, only {all}");
            self.wrong(&[path, &[key]].concat(), &message);
        }
        for key in KEYS {
            if let Some(part) = parts.get(key) {
                self.put(path, Some(key), part);
            }
        }
    }

    fn put(&mut self, path: &[&str], key: Option<&str>, item: &Item) {
        let name = path.last().copied().unwrap_or_default();
        let plain = match item.clone().into_value() {
            Ok(value) => Item::Value(value.decorated("", "")),
            Err(_) => return self.wrong(path, &format!("`{name}` has no value")),
        };
        let mut result = self.result.clone();
        let slot = find_mut(result.as_item_mut(), path).expect("it is there");
        let mut moved = None;
        match (key, slot.as_table_like_mut()) {
            (Some(key), Some(table)) => {
                table.insert(key, plain);
                moved = fit(table, name);
            }
            _ => *slot = plain,
        }
        match (self.check)(&result.to_string()) {
            Ok(()) => {
                self.result = result;
                // A range of yours can leave out what ships. That is no mistake.
                if let Some(message) = moved.filter(|_| matches!(key, Some("value" | "follows"))) {
                    self.wrong(path, &message);
                }
            }
            Err(e) => {
                let e = e.split_once(": ").map_or(e.as_str(), |(_, what)| what);
                let e = e.replace("`value`", &format!("`{name}`"));
                let message = match key {
                    Some("value") | None => e,
                    Some(_) => format!("`{name}`: {e}"),
                };
                self.wrong(path, &message);
            }
        }
    }
}

fn find<'a>(item: &'a Item, path: &[&str]) -> Option<&'a Item> {
    path.iter().try_fold(item, |item, key| item.get(key))
}

fn find_mut<'a>(item: &'a mut Item, path: &[&str]) -> Option<&'a mut Item> {
    path.iter().try_fold(item, |item, key| item.get_mut(key))
}

/// Brings a slider inside its range, and what it follows down to that. Returns what
/// there is to say if anything had to move.
fn fit(slider: &mut dyn TableLike, name: &str) -> Option<String> {
    let ends = slider.get("range")?.as_array()?;
    let ends: Vec<f64> = ends
        .iter()
        .filter_map(|v| number(&v.clone().into()))
        .collect();
    let [min, max] = ends[..] else { return None };
    if min >= max {
        return None;
    }
    let mut moved = None;
    if let Some(value) = slider.get("value").and_then(number)
        && !(min..=max).contains(&value)
    {
        let value = value.clamp(min, max);
        slider.insert("value", plain(value));
        moved = Some(format!(
            "`{name}` has to be from {min} to {max}, so it is {value}"
        ));
    }
    let follows = slider.get_mut("follows").and_then(Item::as_table_like_mut);
    let wide = tidy(max - min);
    for (signal, item) in follows.into_iter().flat_map(|f| f.iter_mut()) {
        if let Some(amount) = number(item).filter(|a| a.abs() > wide) {
            *item = plain(amount.clamp(-wide, wide));
            moved = Some(format!(
                "`{name}` can follow {signal} by {wide} at most, its whole range"
            ));
        }
    }
    moved
}

fn plain(n: f64) -> Item {
    Item::Value(value(&n.to_string()))
}

fn value(text: &str) -> Value {
    text.parse().expect("it was made here")
}

/// What to write down about one setting.
pub struct Mine {
    /// Where it is in the file.
    pub path: Vec<String>,
    /// As TOML, or `None` if it is as it ships, which needs no saying.
    pub value: Option<String>,
    pub follows: Option<String>,
}

/// Puts these into your file, and leaves everything else in it alone.
pub fn keep(text: &str, all: &[Mine]) -> Read<String> {
    let mut document = match text.parse::<DocumentMut>() {
        Ok(document) => document,
        Err(e) => return Err(not_toml(text, &e)),
    };
    // Removing what is left empty could take a comment with it.
    let tidies = !text.contains('#');
    for mine in all {
        let path: Vec<&str> = mine.path.iter().map(String::as_str).collect();
        write(document.as_table_mut(), &path, mine, tidies)?;
    }
    Ok(document.to_string())
}

fn write(table: &mut dyn TableLike, path: &[&str], mine: &Mine, tidies: bool) -> Read<()> {
    let (key, rest) = path.split_first().expect("a setting has a name");
    if rest.is_empty() {
        write_here(table, key, mine);
        return Ok(());
    }
    if !table.contains_key(key) {
        if mine.value.is_none() && mine.follows.is_none() {
            return Ok(());
        }
        let mut new = Table::new();
        new.set_implicit(true); // no heading, if it only has other tables in it
        table.insert(key, Item::Table(new));
    }
    let inner = table.get_mut(key).and_then(Item::as_table_like_mut);
    let inner = inner.ok_or_else(|| format!("`{key}` has to be a table"))?;
    write(inner, rest, mine, tidies)?;
    if tidies && inner.is_empty() {
        table.remove(key);
    }
    Ok(())
}

fn write_here(table: &mut dyn TableLike, key: &str, mine: &Mine) {
    let parts = [("value", &mine.value), ("follows", &mine.follows)];
    // Something may be there already, with a range or a comment of yours.
    if let Some(item) = table.get_mut(key).filter(|i| i.is_table_like()) {
        let space = end(item, "");
        let there = item.as_table_like_mut().expect("it is one");
        for (part, new) in parts {
            put(there, part, new.as_deref());
        }
        if let Some(space) = space {
            end(item, &space);
        }
        let there = item.as_table_like_mut().expect("it is one");
        if there.is_empty() {
            table.remove(key);
        }
        return;
    }
    let given = parts
        .iter()
        .filter_map(|(part, new)| Some(format!("{part} = {}", new.as_ref()?)));
    let given: Vec<String> = given.collect();
    let whole = match &mine.follows {
        Some(_) => Some(format!("{{ {} }}", given.join(", "))),
        None => mine.value.clone(),
    };
    put(table, key, whole.as_deref());
}

/// Puts this between the last value and the closing brace, if there are braces.
/// Returns what was there.
fn end(item: &mut Item, space: &str) -> Option<String> {
    let (_, last) = item.as_inline_table_mut()?.iter_mut().last()?;
    let old = last.decor().suffix().and_then(|s| s.as_str());
    let old = old.unwrap_or_default().to_owned();
    last.decor_mut().set_suffix(space);
    Some(old)
}

/// Puts in a value, or takes it out. A comment after it stays.
fn put(table: &mut dyn TableLike, key: &str, new: Option<&str>) {
    let Some(new) = new else {
        table.remove(key);
        return;
    };
    let mut new = value(new);
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => {
            table.insert(key, Item::Value(new));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::sliders;

    const SHIPPED: &str = "[sliders]
size = { label = \"Size\", range = [0, 2], step = 0.1, value = 0.5, follows = { bass = 1 } }
spin = { label = \"Spin\", range = [-4, 4], step = 1, value = 3 }
";

    fn over(yours: &str) -> (Vec<Param>, Vec<String>) {
        let laid = lay(SHIPPED, yours, &|t| sliders(t).map(drop)).unwrap();
        (sliders(&laid.text).unwrap(), laid.mistakes)
    }

    #[test]
    fn yours_goes_over_what_ships() {
        let (all, mistakes) = over("sliders.size = 0.7\nsliders.spin = { range = [-2, 2] }");
        assert_eq!(mistakes, [""; 0]);
        // What ships is brought inside your range without a word.
        assert_eq!(
            (all[0].default, all[1].default, all[1].max),
            (0.7, 2.0, 2.0)
        );
        assert_eq!(all[0].follows[1].unwrap().depth, 0.5);
        // The shipped strength would be twice this range.
        let (all, mistakes) = over("[sliders]\nsize = { range = [0, 0.5], step = 0.05 }");
        assert!(mistakes.is_empty() && all[0].follows[1].unwrap().depth == 1.0);
        assert_eq!(all[0].decimals, 2);
        // What it follows is replaced as a whole.
        let (all, _) = over("[sliders]\nsize = { follows = { wave = -1 } }\nspin.follows = {}");
        assert_eq!(
            all[0].follows.map(|l| l.map(|l| l.depth)),
            [Some(-0.5), None]
        );
    }

    #[test]
    fn a_mistake_only_costs_what_it_is_in() {
        for (bad, line, want) in [
            ("spni = 1", 3, "no `spni` here, only size, spin"),
            ("spin = \"fast\"", 3, "`spin` has to be a number"),
            ("spin = 9", 3, "`spin` has to be from -4 to 4, so it is 4"),
            ("spin = { range = [2, 1] }", 3, "low to high"),
            ("spin = { step = 0 }", 3, "more than 0"),
            (
                "spin = { vlaue = 1 }",
                3,
                "no `vlaue` goes here, only value",
            ),
            (
                "spin = { follows = { base = 1 } }",
                3,
                "no signal called base",
            ),
            ("spin = { follows = { bass = 9 } }", 3, "by 8 at most"),
            ("[slides]\nspin = 1", 3, "no `slides` here, only sliders"),
        ] {
            let (all, mistakes) = over(&format!("[sliders]\nsize = 0.7\n{bad}"));
            assert_eq!(mistakes.len(), 1, "{bad}: {mistakes:?}");
            let start = format!("line {line}: ");
            assert!(mistakes[0].starts_with(&start), "{mistakes:?}");
            assert!(mistakes[0].contains(want), "{mistakes:?}");
            assert_eq!(all[0].default, 0.7, "{bad}");
        }
        // The rest of the same slider counts too.
        let (all, mistakes) = over("[sliders]\nspin = { value = 1, step = -1, range = [0, 2] }");
        assert!(mistakes.len() == 1 && all[1].default == 1.0 && all[1].max == 2.0);
        let check = |t: &str| sliders(t).map(drop);
        let e = lay(SHIPPED, "[sliders]\nsize = = 1", &check).err().unwrap();
        assert!(e.starts_with("line 2: "), "{e}");
    }

    fn mine(path: &str, value: Option<&str>, follows: Option<&str>) -> Mine {
        Mine {
            path: path.split('.').map(str::to_owned).collect(),
            value: value.map(str::to_owned),
            follows: follows.map(str::to_owned),
        }
    }

    #[test]
    fn only_what_you_keep_changes() {
        let text = "# my cube\n[sliders]\nsize = 0.3 # small\n\n# wilder\nspin = { range = [0, 9], value = 1 }\n";
        let size = |v| mine("sliders.size", v, None);
        let new = keep(text, &[size(Some("0.4"))]).unwrap();
        assert_eq!(new, text.replace("0.3 ", "0.4 "));
        let new = keep(
            text,
            &[mine("sliders.spin", Some("2"), Some("{ bass = 1 }"))],
        )
        .unwrap();
        assert!(
            new.contains("range = [0, 9], value = 2, follows = { bass = 1 }"),
            "{new}"
        );
        // As it ships again, but for the range.
        let new = keep(text, &[mine("sliders.spin", None, None), size(None)]).unwrap();
        assert!(!new.contains("size") && new.contains("# wilder"), "{new}");
        assert!(new.contains("spin = { range = [0, 9]"), "{new}");
        assert!(!new.contains("value"), "{new}");
    }

    #[test]
    fn a_new_file_looks_like_one_written_by_hand() {
        let size = mine("sliders.size", Some("0.4"), None);
        let spin = mine("sliders.spin", None, Some("{ bass = 1 }"));
        let text = keep("", &[size, spin]).unwrap();
        assert_eq!(
            text,
            "[sliders]\nsize = 0.4\nspin = { follows = { bass = 1 } }\n"
        );
        let none = ["size", "spin"].map(|s| mine(&format!("sliders.{s}"), None, None));
        assert_eq!(keep(&text, &none).unwrap(), "");
        let does = mine("triggers.hit.does", Some("\"swap\""), None);
        let text = keep("", &[does]).unwrap();
        assert_eq!(text, "[triggers.hit]\ndoes = \"swap\"\n");
    }

    #[test]
    fn however_you_write_it_what_you_keep_goes_in() {
        for text in [
            "triggers.hit = { does = \"swap\" }\n",
            "triggers.hit.does = \"swap\"\n",
            "[triggers]\nhit.does = \"swap\"\n",
            "[triggers.hit]\ndoes = \"swap\"\n\n[change]\nhold = 1\n",
            "[change]\nhold = 1\n\n[triggers]\n",
        ] {
            let new = keep(text, &[mine("triggers.hit.rest", Some("9"), None)]).unwrap();
            let new: DocumentMut = new.parse().unwrap();
            assert_eq!(
                new["triggers"]["hit"]["rest"].as_integer(),
                Some(9),
                "{new}"
            );
            let old: DocumentMut = text.parse().unwrap();
            let does = |d: &DocumentMut| {
                Some(
                    d.get("triggers")?
                        .get("hit")?
                        .get("does")?
                        .as_str()?
                        .to_owned(),
                )
            };
            assert_eq!(does(&new), does(&old), "{new}");
        }
        let rest = || mine("triggers.hit.rest", Some("9"), None);
        assert!(keep("triggers = 3", &[rest()]).is_err());
        let e = keep("a = 1\nb = = 2", &[rest()]).unwrap_err();
        assert!(e.starts_with("line 2: "), "{e}");
    }
}
