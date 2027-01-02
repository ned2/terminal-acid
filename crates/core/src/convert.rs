//! Turns the patches and settings of older versions, which were `.txt` files of
//! another kind, into TOML. Nothing is deleted: the old files move to a folder of their own.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::patch::{Part, Patch, Setting, began_as, tidy};
use crate::settings::DOES;
use crate::signals::Signal;
use crate::slider::Param;
use crate::spec::by_component;
use crate::storage::write;
use crate::yours::{Mine, keep};

/// The sliders as they were in the last version that wrote the old files, as the
/// strength of a connection was a share of their range.
const SLIDERS: &str = include_str!("fixtures/sliders.toml");

/// Converts whatever is left of the old kind in the folder with the settings, and
/// returns what there is to say about that.
pub fn run(folder: &Path) -> Vec<String> {
    if waiting(folder).is_empty() {
        return Vec::new();
    }
    // If two copies start together, the other waits here until this is done.
    let lock = fs::create_dir_all(folder.join("state"))
        .and_then(|()| File::create(folder.join("state/lock")));
    let _locked = lock.and_then(|f| f.lock().map(|()| f)); // goes on without one
    let attic = folder.join("before-toml").join(today());
    let sliders = by_component(SLIDERS).expect("a test reads it");
    let (mut done, mut news) = (0, Vec::new());
    for old in waiting(folder) {
        if matches!(old.kind, Kind::Settings) {
            match old.convert_settings(folder, &attic) {
                Ok(true) => news.push("your settings are in settings.toml now".into()),
                Ok(false) => {}
                Err(e) => news.push(format!("could not convert params.txt: {e}")),
            }
            continue;
        }
        match old.convert(folder, &attic, &sliders) {
            Ok(converted) => done += usize::from(converted),
            Err(e) => news.push(format!("could not convert {}: {e}", old.file.display())),
        }
    }
    if done > 0 {
        let what = if done == 1 { "patch is" } else { "patches are" };
        let attic = attic.display();
        news.push(format!(
            "{done} {what} TOML now; the old files are in {attic}"
        ));
    }
    news
}

/// An old file.
struct Old {
    file: PathBuf,
    kind: Kind,
}

enum Kind {
    Named(String),
    Numbered(usize),
    LastRack,
    /// What wasn't part of a patch.
    Settings,
    /// Nothing reads these any more.
    Useless,
}

fn waiting(folder: &Path) -> Vec<Old> {
    let mut all = Vec::new();
    for (name, _, file) in files(&folder.join("patches"), ".txt") {
        let kind = Kind::Named(name);
        all.push(Old { file, kind });
    }
    for place in ["gallery", "answers/yes", "answers/no", "answers/unpleasant"] {
        for (_, number, file) in files(&folder.join(place), ".txt") {
            let kind = number.map(Kind::Numbered);
            all.extend(kind.map(|kind| Old { file, kind }));
        }
    }
    // Only the first time. An older version may still be using it.
    let state = folder.join("state");
    let begun = ["session.toml", "last-session.toml"].map(|f| state.join(f).exists());
    let (last, previous) = ("last-rack.txt", "previous-rack.txt");
    if begun == [false; 2] {
        for (name, kind) in [(last, Kind::LastRack), (previous, Kind::Useless)] {
            let file = folder.join(name);
            all.extend(file.exists().then_some(Old { file, kind }));
        }
    }
    let (old, new) = (folder.join("params.txt"), folder.join("settings.toml"));
    if old.exists() && !new.exists() {
        let (file, kind) = (old, Kind::Settings);
        all.push(Old { file, kind });
    }
    all
}

/// The files that end like this, with their names and numbers, in order.
fn files(folder: &Path, end: &str) -> Vec<(String, Option<usize>, PathBuf)> {
    let found = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = found
        .filter_map(|f| {
            let name = f.file_name().to_str()?.strip_suffix(end)?.to_owned();
            let hidden = name.starts_with('.');
            (!hidden).then(|| (name.clone(), name.parse().ok(), f.path()))
        })
        .collect();
    files.sort();
    files
}

impl Old {
    /// Returns whether there was a patch in it. If there wasn't, it stays where it
    /// is, unless it is of no use.
    fn convert(
        &self,
        folder: &Path,
        attic: &Path,
        sliders: &BTreeMap<String, Vec<Param>>,
    ) -> io::Result<bool> {
        if matches!(self.kind, Kind::Useless) {
            put_away(&self.file, folder, attic)?;
            return Ok(false);
        }
        let old = fs::read_to_string(&self.file)?;
        let parts = read(&old, sliders);
        if parts.is_empty() {
            return Ok(false);
        }
        let mut text: String = parts.iter().map(Part::write).collect();
        let name = old.lines().next().and_then(|l| l.strip_prefix("# "));
        if let (Kind::LastRack, Some(name)) = (&self.kind, name) {
            text = began_as(name) + &text;
        }
        // The old file is only put away once there is a good new one.
        match Patch::read(&text) {
            Ok(patch) if patch.mistakes.is_empty() => {}
            Ok(patch) => return Err(io::Error::other(patch.mistakes.join("; "))),
            Err(e) => return Err(io::Error::other(e)),
        }
        if let Some(file) = self.free(&text, folder) {
            write(&file, &text)?;
        }
        put_away(&self.file, folder, attic)?;
        Ok(true)
    }

    /// Returns whether there was anything in it that still means something.
    fn convert_settings(&self, folder: &Path, attic: &Path) -> io::Result<bool> {
        let text = keep("", &settings(&fs::read_to_string(&self.file)?));
        let text = text.map_err(io::Error::other)?;
        if !text.is_empty() {
            write(&folder.join("settings.toml"), &text)?;
        }
        put_away(&self.file, folder, attic)?;
        Ok(!text.is_empty())
    }

    /// Where the new one goes, or `None` if it is there already, because this was
    /// interrupted.
    fn free(&self, text: &str, folder: &Path) -> Option<PathBuf> {
        let same = |file: &Path| fs::read_to_string(file).is_ok_and(|t| t == text);
        let beside = self.file.parent().unwrap_or(folder);
        match &self.kind {
            Kind::Named(name) => {
                let more = (2..).map(|i| format!("{name} ({i})"));
                let names = std::iter::once(name.clone()).chain(more);
                let file = names
                    .map(|n| beside.join(format!("{n}.toml")))
                    .find(|f| !f.exists() || same(f))
                    .expect("there is always another number");
                (!file.exists()).then_some(file)
            }
            Kind::Numbered(number) => {
                let file = self.file.with_extension("toml");
                if !file.exists() {
                    return Some(file);
                }
                let taken = files(beside, ".toml");
                if taken.iter().any(|(_, _, f)| same(f)) {
                    return None;
                }
                let all = taken.into_iter().chain(files(beside, ".txt"));
                let last = all.filter_map(|(_, n, _)| n).max().unwrap_or(*number);
                Some(beside.join(format!("{:04}.toml", last + 1)))
            }
            Kind::LastRack | Kind::Settings | Kind::Useless => {
                Some(folder.join("state/session.toml"))
            }
        }
    }
}

/// Moves a file to the same place in another folder, without replacing anything.
fn put_away(file: &Path, folder: &Path, attic: &Path) -> io::Result<()> {
    let to = attic.join(file.strip_prefix(folder).unwrap_or(file));
    fs::create_dir_all(to.parent().unwrap_or(attic))?;
    let name = to.file_stem().unwrap_or_default().to_string_lossy();
    let more = (2..).map(|i| to.with_file_name(format!("{name} ({i}).txt")));
    let to = std::iter::once(to.clone())
        .chain(more)
        .find(|f| !f.exists())
        .expect("there is always another number");
    // One of the folders can be a link to another disk.
    fs::rename(file, &to).or_else(|_| {
        fs::copy(file, &to)?;
        fs::remove_file(file)
    })
}

/// What was in an old file. It looked like this:
///
/// ```text
/// [cube] on locked
/// amount = 1.00
/// size = 0.70, wave -0.1, beat +0.3
/// ```
fn read(text: &str, sliders: &BTreeMap<String, Vec<Param>>) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some((name, state)) = line.strip_prefix('[').and_then(|l| l.rsplit_once(']')) {
            let has = |word| state.split_whitespace().any(|w| w == word);
            parts.push(Part {
                name: name.to_owned(),
                on: has("on"),
                locked: has("locked"),
                sliders: Vec::new(),
            });
        } else if let (Some(part), Some((name, text))) = (parts.last_mut(), line.split_once('=')) {
            let name = name.trim();
            let known = sliders.get(&part.name).into_iter().flatten();
            let setting = match name {
                "amount" => setting(text, Some(amount())),
                _ => setting(text, known.into_iter().find(|p| p.name == name).cloned()),
            };
            part.sliders.extend(setting.map(|s| (name.to_owned(), s)));
        }
    }
    parts
}

/// The old settings. They were lines such as `hit_rest = 4`, and only there if they
/// weren't at their default.
fn settings(text: &str) -> Vec<Mine> {
    let all = text.lines().filter_map(|line| {
        let (name, value) = line.split_once('=')?;
        let value: f32 = value.trim().parse().ok()?;
        let name = name.trim();
        let path = match name {
            "beat_threshold" => vec!["sound", name],
            "patch_fade" => vec!["change", name],
            _ => {
                let (trigger, setting) = name.split_once('_')?;
                let known = match trigger {
                    "drop" => ["on", "does", "break"],
                    "hit" | "beat" => ["on", "does", "rest"],
                    _ => return None,
                };
                known.contains(&setting).then_some(())?;
                vec!["triggers", trigger, setting]
            }
        };
        let value = match path.last() {
            Some(&"on") => (value > 0.5).to_string(),
            Some(&"does") => format!("\"{}\"", DOES.get(value as usize)?),
            _ => value.is_finite().then(|| tidy(value.into()).to_string())?,
        };
        Some(Mine {
            path: path.into_iter().map(str::to_owned).collect(),
            value: Some(value),
            follows: None,
        })
    });
    all.collect()
}

/// What every component has, which isn't on the list.
fn amount() -> Param {
    Param {
        step: 0.05,
        ..Param::choice("amount", "", 2, 1)
    }
}

/// Without its slider, there is no telling how strong a connection was.
fn setting(text: &str, slider: Option<Param>) -> Option<Setting> {
    let mut words = text.split(',').map(str::trim);
    let value: f32 = words.next()?.parse().ok()?;
    let Some(mut slider) = slider.filter(|_| value.is_finite()) else {
        return value.is_finite().then(|| Setting::plain(value));
    };
    slider.set(value);
    let mut setting = Setting::plain(slider.value);
    let wide = f64::from(slider.max) - f64::from(slider.min);
    for word in words {
        let Some((name, share)) = word.split_once(' ') else {
            continue;
        };
        let share = share.trim().parse().ok().filter(|s: &f64| s.is_finite());
        if let (Some(signal), Some(share)) = (Signal::named(name), share) {
            let amount = share.clamp(-1.0, 1.0) * wide;
            setting.follows[signal.kind() as usize] = Some((signal, amount));
            setting.within = Some((slider.min, slider.max));
        }
    }
    Some(setting)
}

/// The date, as in 2027-01-31.
fn today() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    date(since.map_or(0, |s| s.as_secs() / 86_400))
}

/// The date this many days after the start of 1970.
fn date(mut day: u64) -> String {
    let is_leap = |y: u64| y.is_multiple_of(4) && !y.is_multiple_of(100) || y.is_multiple_of(400);
    let mut year = 1970;
    while day >= 365 + u64::from(is_leap(year)) {
        day -= 365 + u64::from(is_leap(year));
        year += 1;
    }
    let february = 28 + u64::from(is_leap(year));
    let mut month = 1;
    for days in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if day < days {
            break;
        }
        day -= days;
        month += 1;
    }
    format!("{year}-{month:02}-{:02}", day + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Name;
    use crate::settings::{SHIPPED, Settings};

    /// A folder that is deleted afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let id = std::process::id();
            let folder = std::env::temp_dir().join(format!("terminal-acid-convert-{name}-{id}"));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn put(&self, files: &[(&str, &str)]) {
            for (name, text) in files {
                write(&self.0.join(name), text).unwrap();
            }
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap_or_default()
        }

        /// How many files there are in a folder.
        fn count(&self, name: &str) -> usize {
            fs::read_dir(self.0.join(name)).map_or(0, |d| d.count())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const CUBE: &str = "[cube] on locked\namount = 0.50\nsize = 0.70, wave -0.1, beat +0.3\n\
                        glow = 99\nspeed = x\ngone = 2, beat +0.1\n\n[twist] off\namount = 1.00\n\n";

    #[test]
    fn strengths_become_amounts() {
        let sliders = by_component(SLIDERS).unwrap();
        let text: String = read(CUBE, &sliders).iter().map(Part::write).collect();
        // The size goes from 0.1 to 2, and the glow to 2 at most.
        let want = r#"[[component]]
name = "cube"
on = true
locked = true

[component.sliders]
amount = 0.5
size = { value = 0.7, follows = { wave = -0.19, beat = 0.57 }, within = [0.1, 2] }
glow = 2
gone = 2

[[component]]
name = "twist"
on = false

[component.sliders]
amount = 1

"#;
        assert_eq!(text, want);
    }

    #[test]
    fn old_files_are_converted_once_and_kept() {
        let folder = Folder::new("once");
        assert!(run(&folder.0).is_empty() && !folder.0.exists());
        let last = format!("# my cube\n{CUBE}");
        folder.put(&[
            ("patches/my cube.txt", CUBE),
            ("patches/notes.txt", "not a patch"),
            ("gallery/0007.txt", CUBE),
            ("answers/yes/0001.txt", CUBE),
            ("answers/unpleasant/0002.txt", CUBE),
            ("last-rack.txt", &last),
            ("previous-rack.txt", CUBE),
            ("params.txt", "patch_fade = 2\n"),
        ]);
        let news = run(&folder.0);
        assert!(
            news.len() == 2 && news[1].starts_with("5 patches are TOML now"),
            "{news:?}"
        );
        let new = folder.read("patches/my cube.toml");
        for file in [
            "gallery/0007",
            "answers/yes/0001",
            "answers/unpleasant/0002",
        ] {
            assert_eq!(folder.read(&format!("{file}.toml")), new);
        }
        let session = folder.read("state/session.toml");
        assert_eq!(session, format!("patch = \"my cube\"\n\n{new}"));
        let attic = format!("before-toml/{}", today());
        for (file, was) in [
            ("patches/my cube.txt", CUBE),
            ("gallery/0007.txt", CUBE),
            ("last-rack.txt", &last),
            ("previous-rack.txt", CUBE),
            ("params.txt", "patch_fade = 2\n"),
        ] {
            assert_eq!(folder.read(&format!("{attic}/{file}")), was);
            assert!(!folder.0.join(file).exists());
        }
        // What isn't a patch stays.
        assert_eq!(folder.read("patches/notes.txt"), "not a patch");
        assert_eq!(folder.read("settings.toml"), "[change]\npatch_fade = 2\n");
        assert!(run(&folder.0).is_empty());
    }

    #[test]
    fn settings_that_still_mean_something_are_kept() {
        let folder = Folder::new("settings");
        let old = "auto_every = 5\nmatrix.drift = 0.4\nbeat_does = 2\nbeat_rest = 20\n\
                   drop_on = 0\nhit_gone = 1\nbeat_threshold = 0.14\nhit_does = 99\n";
        folder.put(&[("params.txt", old)]);
        assert_eq!(run(&folder.0), ["your settings are in settings.toml now"]);
        let text = folder.read("settings.toml");
        let (s, mistakes) = Settings::with_yours(SHIPPED, &text).unwrap();
        assert!(mistakes.is_empty(), "{mistakes:?}");
        assert!(!s.is_on(Name::DropOn) && s.is_on(Name::HitOn));
        assert!(!s[Name::HitDoes].is_yours());
        let beat = [Name::BeatDoes, Name::BeatRest].map(|n| s[n].value);
        assert_eq!(beat, [2.0, 20.0]);
        assert_eq!(s[Name::BeatThreshold].value, 0.14);
        // Yours isn't replaced, and a file with nothing of use makes none.
        folder.put(&[("params.txt", "patch_fade = 1\n")]);
        assert!(run(&folder.0).is_empty() && folder.read("settings.toml") == text);
        fs::remove_file(folder.0.join("settings.toml")).unwrap();
        folder.put(&[("params.txt", "auto_every = 5\n")]);
        assert!(run(&folder.0).is_empty() && !folder.0.join("params.txt").exists());
        assert!(!folder.0.join("settings.toml").exists());
    }

    #[test]
    fn an_older_version_can_add_more_later() {
        let folder = Folder::new("later");
        let other = CUBE.replace("0.70", "0.90");
        folder.put(&[("patches/one.txt", CUBE), ("gallery/0001.txt", CUBE)]);
        folder.put(&[("last-rack.txt", CUBE)]);
        run(&folder.0);
        let first = folder.read("patches/one.toml");
        folder.put(&[("patches/one.txt", &other), ("gallery/0001.txt", &other)]);
        folder.put(&[("last-rack.txt", &other)]);
        run(&folder.0);
        // Nothing is replaced.
        for name in [
            "patches/one.toml",
            "gallery/0001.toml",
            "state/session.toml",
        ] {
            assert_eq!(folder.read(name), first);
        }
        for name in ["patches/one (2).toml", "gallery/0002.toml"] {
            assert!(folder.read(name).contains("value = 0.9"), "{name}");
        }
        let attic = format!("before-toml/{}/patches", today());
        assert_eq!(folder.count(&attic), 2);
        assert_eq!(folder.read("last-rack.txt"), other); // that version may need it
    }

    #[test]
    fn being_interrupted_makes_no_doubles() {
        let folder = Folder::new("interrupted");
        let other = CUBE.replace("0.70", "0.90");
        let old = [("patches/one.txt", CUBE), ("gallery/0001.txt", CUBE)];
        folder.put(&old);
        run(&folder.0);
        // As if the old ones had not been moved yet.
        folder.put(&old);
        run(&folder.0);
        assert_eq!((folder.count("patches"), folder.count("gallery")), (1, 1));
        // The same for one that had to get another number.
        for _ in 0..2 {
            folder.put(&[("gallery/0001.txt", &other)]);
            run(&folder.0);
        }
        assert_eq!(folder.count("gallery"), 2);
    }

    #[test]
    fn what_cannot_be_read_is_left_alone() {
        let folder = Folder::new("unreadable");
        folder.put(&[("patches/good.txt", CUBE), ("patches/bad.txt", "")]);
        let bad = folder.0.join("patches/bad.txt");
        fs::write(&bad, [b'[', 0xff, b']']).unwrap();
        let news = run(&folder.0);
        assert!(news.len() == 2 && news[0].contains("bad.txt"), "{news:?}");
        assert!(news[1].starts_with("1 patch is") && bad.exists());
    }

    #[test]
    fn dates_are_right() {
        for (day, want) in [
            (0, "1970-01-01"),
            (59, "1970-03-01"),
            (11_016, "2000-02-29"),
            (20_819, "2027-01-01"),
            (47_540, "2100-02-28"),
            (47_541, "2100-03-01"),
        ] {
            assert_eq!(date(day), want);
        }
    }
}
