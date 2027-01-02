//! What is in the file of a patch:
//!
//! ```toml
//! [[component]]
//! name = "cube"
//! on = true
//!
//! [component.sliders]
//! amount = 1
//! size = { value = 0.7, follows = { beat = 0.38 }, within = [0.1, 2] }
//! ```
//!
//! They are in the order that they are drawn in. Finding the files is up to others,
//! as not every place that this runs in has a disk.

use toml_edit::{Key, Value};

use crate::signals::Signal;
use crate::spec::{Entry, Fields, Read, parse};

/// A patch as it is in its file.
pub struct Patch {
    /// The saved patch that it began as. Only the copy of a session says so.
    pub began_as: Option<String>,
    pub parts: Vec<Part>,
    /// What had to be skipped, and why.
    pub mistakes: Vec<String>,
}

/// One component in a patch.
#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub name: String,
    pub on: bool,
    pub locked: bool,
    pub sliders: Vec<(String, Setting)>,
}

/// How a slider is set.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Setting {
    pub value: f32,
    /// A clock and something heard, and how much they add at their highest.
    pub follows: [Option<(Signal, f64)>; 2],
    /// Where that stops, if it isn't where the slider ends now.
    pub within: Option<(f32, f32)>,
}

impl Patch {
    /// Skips what it can't make sense of, as one mistake shouldn't cost you the
    /// patch. It only fails if there is nothing left.
    pub fn read(text: &str) -> Read<Self> {
        let mut mistakes = Vec::new();
        let (began_as, parts) = parse(text, |mut f| {
            let m = &mut mistakes;
            let began_as = f.has("patch").then(|| or_skip(f.text("patch"), m));
            let parts = f.tables("component").into_iter();
            let parts: Vec<Part> = parts.filter_map(|f| Part::read(f, m)).collect();
            m.extend(f.unknown());
            (began_as.flatten().map(str::to_owned), parts)
        })?;
        if parts.is_empty() {
            return Err("there is no patch in that file".into());
        }
        Ok(Self {
            began_as,
            parts,
            mistakes,
        })
    }
}

fn or_skip<T>(read: Read<T>, mistakes: &mut Vec<String>) -> Option<T> {
    read.map_err(|e| mistakes.push(e)).ok()
}

impl Part {
    fn read(mut f: Fields, mistakes: &mut Vec<String>) -> Option<Self> {
        let name = or_skip(f.text("name"), mistakes)?.to_owned();
        let mut flag = |f: &mut Fields, key, usual| match f.has(key) {
            true => or_skip(f.flag(key), mistakes).unwrap_or(usual),
            false => usual,
        };
        let (on, locked) = (flag(&mut f, "on", true), flag(&mut f, "locked", false));
        let mut sliders = Vec::new();
        if f.has("sliders") {
            let entries = or_skip(f.entries("sliders"), mistakes);
            for entry in entries.into_iter().flatten() {
                let setting = or_skip(entry, mistakes).and_then(|(name, entry)| {
                    Some((name.to_owned(), Setting::read(entry, mistakes)?))
                });
                sliders.extend(setting);
            }
        }
        mistakes.extend(f.unknown());
        Some(Self {
            name,
            on,
            locked,
            sliders,
        })
    }

    pub fn write(&self) -> String {
        let name = quoted(&self.name);
        let mut text = format!("[[component]]\nname = {name}\non = {}\n", self.on);
        if self.locked {
            text += "locked = true\n";
        }
        text += "\n[component.sliders]\n";
        for (name, setting) in &self.sliders {
            if is_plain(name) {
                text += name;
            } else {
                text += &Key::new(name).to_string();
            }
            text += &format!(" = {}\n", setting.write());
        }
        text + "\n"
    }
}

impl Setting {
    /// One that follows nothing.
    pub fn plain(value: f32) -> Self {
        Self {
            value,
            follows: [None; 2],
            within: None,
        }
    }

    fn read(entry: Entry, mistakes: &mut Vec<String>) -> Option<Self> {
        let mut f = match entry {
            Entry::Number(n) => return Some(Self::plain(n as f32)),
            Entry::Table(f) => f,
        };
        let mut setting = Self::plain(or_skip(f.number("value"), mistakes)? as f32);
        if f.has("follows") {
            setting.follows = or_skip(f.follows(), mistakes).unwrap_or_default();
        }
        if f.has("within") {
            let within = or_skip(f.ends("within"), mistakes);
            setting.within = within.map(|(min, max)| (min as f32, max as f32));
        }
        mistakes.extend(f.unknown());
        Some(setting)
    }

    fn write(&self) -> String {
        let value = tidy(self.value.into());
        let follows: Vec<String> = self
            .follows
            .iter()
            .flatten()
            .map(|(signal, amount)| format!("{} = {}", signal.name(), tidy(*amount)))
            .collect();
        if follows.is_empty() {
            return value.to_string();
        }
        let mut text = format!("{{ value = {value}, follows = {{ {} }}", follows.join(", "));
        if let Some((min, max)) = self.within {
            text += &format!(", within = [{}, {}]", tidy(min.into()), tidy(max.into()));
        }
        text + " }"
    }
}

/// The line that says which patch it began as.
pub fn began_as(name: &str) -> String {
    format!("patch = {}\n\n", quoted(name))
}

fn is_plain(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.is_empty() && name.chars().all(plain)
}

fn quoted(name: &str) -> String {
    Value::from(name).to_string()
}

/// Without the digits that are only there because of rounding: 0.7 and not
/// 0.70000005.
pub fn tidy(n: f64) -> f64 {
    let whole = n.abs().max(1.0).log10().floor() as i32;
    let scale = 10f64.powi((6 - whole).max(0));
    // Adding 0 makes -0 an ordinary one.
    (n * scale).round() / scale + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"patch = "slow \"cube\""

[[component]]
name = "cube"
on = true
locked = true

[component.sliders]
amount = 1
size = { value = 0.7, follows = { wave = -0.57, beat = 0.38 }, within = [0.1, 1.2] }
glow = { value = 1.5, follows = { bass = 3 } }

[[component]]
name = "my twist"
on = false

[component.sliders]
"odd name" = -0.25

"#;

    #[test]
    fn what_is_read_is_written_the_same() {
        let patch = Patch::read(GOOD).unwrap();
        assert!(patch.mistakes.is_empty(), "{:?}", patch.mistakes);
        let name = patch.began_as.unwrap();
        assert_eq!(name, "slow \"cube\"");
        let size = patch.parts[0].sliders[1].1;
        assert_eq!(size.follows[0], Some((Signal::Wave, -0.57)));
        assert_eq!(size.within, Some((0.1, 1.2)));
        let parts: String = patch.parts.iter().map(Part::write).collect();
        // The name has quotes in it, which can be written in two ways.
        let (_, rest) = GOOD.split_once("\n\n").unwrap();
        assert_eq!(parts, rest);
        let again = Patch::read(&(began_as(&name) + &parts)).unwrap();
        assert!(again.began_as == Some(name) && again.parts == patch.parts);
    }

    #[test]
    fn a_mistake_only_costs_what_it_is_in() {
        for (from, to, line, want) in [
            ("locked = true", "locked = 1", 6, "true or false"),
            ("locked = true", "loked = true", 6, "no `loked` goes here"),
            ("amount = 1\n", "amount = \"1\"\n", 9, "`amount` has to be"),
            ("value = 0.7", "value = nan", 10, "a number"),
            ("beat = ", "beet = ", 10, "no signal called beet"),
            ("beat = ", "slow = ", 10, "not two"),
            (
                "beat = 0.38",
                "beat = \"x\"",
                10,
                "`beat` has to be a number",
            ),
            ("[0.1, 1.2]", "[1.2, 0.1]", 10, "low to high"),
            ("within", "range", 10, "no `range` goes here"),
            ("name = \"my twist\"", "", 13, "`name` is missing"),
            ("patch =", "pitch =", 1, "no `pitch` goes here"),
        ] {
            assert!(GOOD.contains(from), "{from}");
            let patch = Patch::read(&GOOD.replacen(from, to, 1)).unwrap();
            assert_eq!(patch.mistakes.len(), 1, "{to}: {:?}", patch.mistakes);
            let mistake = &patch.mistakes[0];
            let start = format!("line {line}: ");
            assert!(
                mistake.starts_with(&start) && mistake.contains(want),
                "{to}: {mistake}"
            );
            let glow = patch.parts[0].sliders.last().unwrap();
            assert!(glow.0 == "glow" && glow.1.value == 1.5, "{to}");
        }
        for bad in ["", "[[component]", "[component]\nname = \"cube\"", "a = 1"] {
            assert!(Patch::read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn numbers_lose_only_what_rounding_added() {
        for (n, want) in [
            (f64::from(0.7f32), "0.7"),
            (f64::from(0.1f32) * 3.0, "0.3"),
            (f64::from(0.005f32), "0.005"),
            (f64::from(-1.5f32 + 30.0 * 0.05), "0"),
            (-0.0, "0"),
            (f64::from(120.3f32), "120.3"),
            (30.0, "30"),
        ] {
            assert_eq!(tidy(n).to_string(), want);
        }
    }
}
