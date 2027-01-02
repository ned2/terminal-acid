//! Saving and loading the rack, as small text files:
//!
//! ```text
//! [cube] on
//! amount = 1.00
//! size = 0.70, beat +0.3
//! ```

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::PathBuf;

use super::evolve::Moment;
use super::judge::playing;
use super::{Knob, Link, MAX_SLOTS, Menu, Rack, Signal, Slot, gallery};
use crate::config::write;
use crate::slider::Param;

/// Auto mode always starts switched on, however it was left.
const NOT_KEPT: &str = "auto";

pub const MAX_NAME: usize = 30;

/// What you think of a patch.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    Yes,
    No,
    /// It makes you queasy or hurts to look at, which is worse than dull. Sweeps
    /// treat it as a no for now. It is kept apart to find out what causes it.
    Unpleasant,
}

impl Answer {
    const ALL: [Self; 3] = [Self::Yes, Self::No, Self::Unpleasant];
}

/// Where patches are kept.
pub struct Store {
    folder: PathBuf,
}

/// Something in the list of patches.
#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    Saved(String),
    /// The rack that the last load replaced.
    Previous,
    Starter,
}

impl Entry {
    pub fn title(&self) -> &str {
        match self {
            Self::Saved(name) => name,
            Self::Previous => "(the one before this)",
            Self::Starter => "(the starting rack)",
        }
    }
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn patch(&self, name: &str) -> PathBuf {
        self.folder.join("patches").join(format!("{name}.txt"))
    }

    /// The rack as it was when the program last ran.
    fn last(&self) -> PathBuf {
        self.folder.join("last-rack.txt")
    }

    fn settings(&self) -> PathBuf {
        self.folder.join("params.txt")
    }

    fn previous(&self) -> PathBuf {
        self.folder.join("previous-rack.txt")
    }

    /// Where a sweep leaves the patches it found.
    pub fn gallery(&self) -> PathBuf {
        self.folder.join("gallery")
    }

    /// Where the patches that got this answer are remembered, whatever becomes of
    /// them.
    pub fn answers(&self, answer: Answer) -> PathBuf {
        let answer = match answer {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::Unpleasant => "unpleasant",
        };
        self.folder.join("answers").join(answer)
    }

    /// Remembers an answer, and returns its file.
    pub fn answer(&self, answer: Answer, patch: &str) -> io::Result<PathBuf> {
        let folder = self.answers(answer);
        let last = gallery::files(&folder).last().map_or(0, |(n, _)| *n);
        let file = folder.join(format!("{:04}.txt", last + 1));
        write(&file, patch)?;
        Ok(file)
    }

    /// Everything you have judged, and everything you saved, as text.
    pub fn judged(&self) -> BTreeSet<String> {
        let answers = Answer::ALL.map(|a| gallery::files(&self.answers(a)));
        let answers = answers.into_iter().flatten();
        answers
            .filter_map(|(_, file)| fs::read_to_string(file).ok())
            .chain(self.saved())
            .collect()
    }

    /// Everything you saved, as text.
    pub fn saved(&self) -> Vec<String> {
        let names = self.names().into_iter();
        names
            .filter_map(|n| fs::read_to_string(self.patch(&n)).ok())
            .collect()
    }

    /// This name, or one like it that isn't in use.
    pub fn free_name(&self, name: &str) -> String {
        std::iter::once(name.to_owned())
            .chain((2..).map(|i| format!("{name} ({i})")))
            .find(|n| !self.patch(n).exists())
            .expect("there is always another number")
    }

    fn names(&self) -> Vec<String> {
        let files = fs::read_dir(self.folder.join("patches"))
            .into_iter()
            .flatten()
            .flatten();
        let mut names: Vec<String> = files
            .filter_map(|f| Some(f.file_name().to_str()?.strip_suffix(".txt")?.to_owned()))
            .filter(|n| check_name(n).is_ok())
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }
}

/// Names become file names, so some characters can't be used.
pub fn check_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        Err("it needs a name")
    } else if name.starts_with('.')
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        Err("no slashes, or dots at the start")
    } else {
        Ok(())
    }
}

impl Slot {
    pub fn to_text(&self) -> String {
        let (on, locked) = (
            if self.on { "on" } else { "off" },
            if self.locked { " locked" } else { "" },
        );
        let mut text = format!("[{}] {on}{locked}\n", self.component);
        for k in &self.knobs {
            text += &format!("{} = {:.*}", k.param.name, k.param.decimals, k.param.value);
            for l in k.links.iter().flatten() {
                text += &format!(", {} {:+.1}", l.signal.name(), l.depth);
            }
            text.push('\n');
        }
        for (name, value) in &self.unplaced {
            text += &format!("{name} = {value}\n");
        }
        text.push('\n');
        text
    }

    /// Sets a slider. `text` is like "0.70, wave +0.2, beat +0.3".
    pub(super) fn apply(&mut self, name: &str, text: &str) {
        let Some(knob) = self.knobs.iter_mut().find(|k| k.param.name == name) else {
            self.unplaced.push((name.to_owned(), text.to_owned()));
            return;
        };
        let mut parts = text.split(',').map(str::trim);
        let value = parts.next().and_then(|v| v.parse().ok());
        if let Some(value) = value.filter(|v: &f32| v.is_finite()) {
            knob.param.set(value);
        }
        let link = |text: &str| {
            let (signal, depth) = text.split_once(' ')?;
            let signal = Signal::named(signal)?;
            let depth: f32 = depth.trim().parse().ok()?;
            let depth = depth.is_finite().then_some(depth.clamp(-1.0, 1.0))?;
            Some(Link { signal, depth })
        };
        (knob.links, knob.moved) = ([None; 2], None);
        for l in parts.filter_map(link) {
            knob.links[l.signal.kind() as usize] = Some(l);
        }
        knob.live = knob.param.value;
    }
}

impl Rack {
    /// The rack as text, leaving out anything on its way out.
    pub(super) fn to_text(&self) -> String {
        let staying = self.slots.iter().filter(|s| !s.leaving);
        staying.map(Slot::to_text).collect()
    }

    /// Puts the patch in `text` into the rack, without a fade. Components that it
    /// doesn't mention are listed too, switched off.
    pub(super) fn apply(&mut self, text: &str) -> Result<(), String> {
        if !text.lines().any(|l| l.starts_with('[')) {
            return Err("there is no patch in that file".into());
        }
        self.slots.clear();
        let mut missing = Vec::new();
        let mut known = false;
        for line in text.lines().map(str::trim) {
            if let Some((name, state)) = line.strip_prefix('[').and_then(|l| l.rsplit_once(']')) {
                known = self.slots.len() < MAX_SLOTS && self.push(name);
                match self.slots.last_mut() {
                    Some(slot) if known => {
                        slot.on = state.split_whitespace().any(|w| w == "on");
                        slot.locked = state.split_whitespace().any(|w| w == "locked");
                    }
                    _ => missing.push(name.to_owned()),
                }
            } else if let Some((name, value)) = line.split_once('=').filter(|_| known)
                && let Some(slot) = self.slots.last_mut()
            {
                slot.apply(name.trim(), value.trim());
            }
        }
        self.list_the_rest();
        self.sort();
        let first = self.slots.iter().position(|s| s.on).unwrap_or(0);
        self.select(first, true);
        self.message = if missing.is_empty() {
            String::new()
        } else {
            format!("missing: {}", missing.join(", "))
        };
        Ok(())
    }

    /// Reads a patch without touching the rack. Also says what was missing.
    pub(super) fn read_patch(&mut self, text: &str) -> Result<(Vec<Slot>, String), String> {
        self.aside(|r| {
            r.apply(text)?;
            Ok((std::mem::take(&mut r.slots), std::mem::take(&mut r.message)))
        })
    }

    /// Changes to the patch in `text`, which has this name if it was saved.
    pub(super) fn change_to_text(
        &mut self,
        text: &str,
        patch: Option<String>,
    ) -> Result<(), String> {
        let (slots, missing) = self.read_patch(text)?;
        let saved = patch
            .as_ref()
            .and_then(|p| fs::read_to_string(self.store.as_ref()?.patch(p)).ok());
        let to = Moment {
            selected: slots.iter().position(|s| s.on).unwrap_or(0),
            slots,
            patch,
            saved,
        };
        self.change(to, true);
        self.message = missing;
        Ok(())
    }

    /// Adds every component not in the rack yet, switched off.
    fn list_the_rest(&mut self) {
        for name in self.in_order() {
            if self.slots.len() < MAX_SLOTS
                && !self.slots.iter().any(|s| s.component == name)
                && self.push(&name)
            {
                self.slots.last_mut().expect("just added").on = false;
            }
        }
    }

    /// Sets up the rack when the program starts: a saved patch, a list of
    /// components, or by default whatever was there last time. `stays` is whether it
    /// will take the place of that.
    pub fn start(&mut self, what: Option<&str>, stays: bool) -> Result<(), String> {
        let read = |path: PathBuf| fs::read_to_string(path).ok();
        let last = self.store.as_ref().and_then(|s| read(s.last()));
        self.load_settings();
        match what.filter(|w| !w.is_empty()) {
            None => {
                // The first line may say which patch it began as.
                let text = last.unwrap_or_default();
                if self.apply(&text).is_err() {
                    self.starter();
                }
                self.patch = text
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("# "))
                    .map(str::to_owned);
            }
            Some(what) => {
                let saved = self
                    .store
                    .as_ref()
                    .filter(|_| check_name(what).is_ok())
                    .and_then(|s| read(s.patch(what)));
                match saved {
                    Some(text) => {
                        self.apply(&text)?;
                        self.patch = Some(what.to_owned());
                    }
                    None => self.fill(what).map_err(|e| {
                        let names = self.store.as_ref().map(Store::names).unwrap_or_default();
                        if names.is_empty() {
                            e
                        } else {
                            format!("{e}\nand these patches: {}", names.join(", "))
                        }
                    })?,
                }
                if let (Some(store), Some(last)) = (&self.store, last.filter(|_| stays)) {
                    let _ = write(&store.previous(), &last);
                }
            }
        }
        self.kept = self.with_name();
        self.saved = self
            .patch
            .as_ref()
            .and_then(|p| read(self.store.as_ref()?.patch(p)));
        self.changed = self.is_changed();
        Ok(())
    }

    fn with_name(&self) -> String {
        let name = self
            .patch
            .as_ref()
            .map(|p| format!("# {p}\n"))
            .unwrap_or_default();
        name + &self.to_text()
    }

    pub(super) fn is_changed(&self) -> bool {
        // Components that were only listed after the patch was saved, and are
        // still off, don't count.
        let text = self.to_text();
        let blocks = |text: &str| {
            text.split("\n\n")
                .map(|b| b.trim().to_owned())
                .collect::<Vec<_>>()
        };
        let same = |saved: &String| {
            let saved = blocks(saved);
            let known = |b: &String| {
                saved.contains(b) || !b.lines().next().is_some_and(|l| l.contains("] off"))
            };
            let name = |b: &String| b.split(']').next().map(str::to_owned);
            // One that was saved and has since changed does count.
            let listed = |b: &String| saved.iter().any(|s| name(s) == name(b));
            blocks(&text)
                .into_iter()
                .filter(|b| known(b) || listed(b))
                .eq(saved.iter().cloned())
        };
        self.saved.as_ref().is_some_and(|s| !same(s))
    }

    /// Remembers the rack and the settings for next time, if they have changed.
    pub fn keep(&mut self) {
        self.changed = self.is_changed();
        let text = self.with_name();
        let mut result = Ok(());
        if text != self.kept {
            result = self.write_to(Store::last, &text);
            if result.is_ok() {
                self.kept = text;
            }
        }
        let result = result.and(self.keep_settings());
        // It tries again each time, but says so once.
        if let Err(e) = &result
            && !self.keep_failed
        {
            self.message = format!("can't remember this for next time: {e}");
        }
        self.keep_failed = result.is_err();
    }

    /// Leaves it to the next `poll`, so that what goes wrong isn't hidden behind
    /// what is said about a patch now.
    fn keep_soon(&mut self) {
        self.changed = self.is_changed();
        self.kept_at = None;
    }

    /// Does nothing if there is nowhere to keep things.
    fn write_to(&self, file: fn(&Store) -> PathBuf, text: &str) -> io::Result<()> {
        self.store
            .as_ref()
            .map_or(Ok(()), |s| write(&file(s), text))
    }

    /// The sliders that aren't part of a patch.
    fn load_settings(&mut self) {
        let text = self
            .store
            .as_ref()
            .map(|s| fs::read_to_string(s.settings()));
        let text = text.and_then(Result::ok).unwrap_or_default();
        let settings = text.lines().filter_map(|l| {
            let (name, value) = l.split_once('=')?;
            let value: f32 = value.trim().parse().ok()?;
            value.is_finite().then(|| (name.trim().to_owned(), value))
        });
        self.settings = settings.collect();
        for Knob { param, .. } in &mut self.shared {
            if param.name == NOT_KEPT {
                continue;
            }
            if let Some(value) = self.settings.get(&param.name) {
                param.set(*value);
            }
        }
        for t in &mut self.triggers {
            if let Some(on) = self.settings.get(&t.setting("on")) {
                t.on = *on > 0.5;
            }
            for i in 0..t.knobs.len() {
                let name = t.setting(&t.knobs[i].param.name);
                if let Some(value) = self.settings.get(&name) {
                    t.knobs[i].param.set(*value);
                }
            }
        }
    }

    fn keep_settings(&mut self) -> io::Result<()> {
        let mut settings = self.settings.clone();
        let mut keep = |name: String, value: Option<f32>| match value {
            Some(value) => settings.insert(name, value),
            None => settings.remove(&name),
        };
        let changed = |param: &Param| {
            let rounded = format!("{:.*}", param.decimals, param.value);
            let value = rounded.parse().unwrap_or(param.value);
            param.changed().then_some(value)
        };
        for Knob { param, .. } in &self.shared {
            let value = changed(param).filter(|_| param.name != NOT_KEPT);
            keep(param.name.clone(), value);
        }
        for (t, shipped) in self.triggers.iter().zip(&self.config.triggers) {
            let on = (t.on != shipped.on).then_some(f32::from(u8::from(t.on)));
            keep(t.setting("on"), on);
            for Knob { param, .. } in &t.knobs {
                keep(t.setting(&param.name), changed(param));
            }
        }
        if settings != self.settings {
            let lines = settings.iter().map(|(k, v)| format!("{k} = {v}\n"));
            let text: String = lines.collect();
            self.write_to(Store::settings, &text)?;
            self.settings = settings;
        }
        Ok(())
    }

    pub(super) fn save(&mut self, name: &str) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder to save in")?;
        let text = self.to_text();
        if text.is_empty() {
            return Err("nothing to save: it is empty".into());
        }
        let new = !self.patch_exists(name);
        write(&store.patch(name), &text).map_err(|e| format!("could not save: {e}"))?;
        let playing = playing(&self.slots);
        if new && !playing.is_empty() {
            // It is saved, so it is no disaster if this fails.
            let _ = store.answer(Answer::Yes, &playing);
        }
        self.forgive(&playing);
        self.patch = Some(name.to_owned());
        self.saved = Some(text);
        self.played.retain(|n| n != name);
        self.keep_soon();
        Ok(())
    }

    pub(super) fn patch_exists(&self, name: &str) -> bool {
        self.store.as_ref().is_some_and(|s| s.patch(name).exists())
    }

    pub(super) fn load_entry(&mut self, entry: &Entry) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder to load from")?;
        let path = match entry {
            Entry::Saved(name) => Some(store.patch(name)),
            Entry::Previous => Some(store.previous()),
            Entry::Starter => None,
        };
        let previous = store.previous();
        let text = path
            .map(fs::read_to_string)
            .transpose()
            .map_err(|e| format!("could not load: {e}"))?;
        let before = self.with_name();
        if let Entry::Saved(name) = entry {
            self.played.retain(|n| n != name);
        }
        let patch = match entry {
            Entry::Saved(name) => Some(name.clone()),
            Entry::Previous => text
                .as_ref()
                .and_then(|t| t.lines().next()?.strip_prefix("# "))
                .map(str::to_owned),
            Entry::Starter => None,
        };
        let text = text.unwrap_or_else(|| {
            self.aside(|r| {
                r.starter();
                r.to_text()
            })
        });
        self.change_to_text(&text, patch)?;
        if let Err(e) = write(&previous, &before) {
            self.message = format!("the old rack was not kept: {e}");
        }
        self.keep_soon();
        Ok(())
    }

    /// What a trigger could change to: everything you saved but the one that is
    /// playing. If that is the only one, it will do once it has changed.
    pub(super) fn presets(&self) -> Vec<String> {
        let mut names = self.store.as_ref().map(Store::names).unwrap_or_default();
        let current = |n: &String| self.patch.as_ref() == Some(n);
        if names.len() > 1 || !self.is_changed() {
            names.retain(|n| !current(n));
        }
        names
    }

    /// Changes to something you saved. Each has its turn before any comes again.
    pub(super) fn play_preset(&mut self) {
        let names = self.presets();
        for starts_over in [false, true] {
            let current = self.patch.clone();
            let current = |n: &String| current.as_ref() == Some(n);
            if starts_over {
                self.played.retain(current);
            }
            let mut left = names.clone();
            left.retain(|n| current(n) || !self.played.contains(n));
            while !left.is_empty() {
                let name = left.swap_remove(self.rng.below(left.len()));
                if self.bring_in(&name).is_some() {
                    self.played.retain(|n| *n != name);
                    self.played.push(name);
                    return;
                }
            }
        }
        // Whatever changes next has nothing to do with this.
        self.changes.on_beat = false;
        self.changes.takes_over = false;
    }

    /// Changes to this patch, but for what is locked now. Fails if there would be
    /// nothing to see.
    fn bring_in(&mut self, name: &str) -> Option<()> {
        let text = fs::read_to_string(self.store.as_ref()?.patch(name)).ok()?;
        let (mut slots, missing) = self.read_patch(&text).ok()?;
        if !slots.iter().any(|s| s.on) {
            return None;
        }
        // What was locked when it was saved would stay for good.
        slots.iter_mut().for_each(|s| s.locked = false);
        for mine in self.slots.iter().filter(|s| s.locked && !s.leaving) {
            let same = |s: &&mut Slot| !s.locked && s.component == mine.component;
            match slots.iter_mut().find(same) {
                Some(slot) => *slot = mine.clone(),
                None => {
                    slots.truncate(MAX_SLOTS - 1);
                    slots.push(mine.clone());
                }
            }
        }
        // Stay with the same component, as you may be looking at it.
        let selected = self.slots.get(self.selected).map(|s| &s.component);
        let stays = slots.iter().position(|s| Some(&s.component) == selected);
        let to = Moment {
            selected: stays.unwrap_or(0),
            slots,
            patch: Some(name.to_owned()),
            saved: Some(text),
        };
        self.change(to, true);
        self.message = missing;
        Some(())
    }

    pub(super) fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder")?;
        fs::rename(store.patch(from), store.patch(to))
            .map_err(|e| format!("could not rename: {e}"))?;
        if self.patch.as_deref() == Some(from) {
            self.patch = Some(to.to_owned());
        }
        Ok(())
    }

    pub(super) fn delete(&mut self, name: &str) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder")?;
        fs::remove_file(store.patch(name)).map_err(|e| format!("could not delete: {e}"))?;
        if self.patch.as_deref() == Some(name) {
            self.patch = None;
            self.saved = None;
            self.changed = false;
        }
        Ok(())
    }

    /// Opens the list of patches.
    /// Lists the patches with this one selected, if it is there.
    pub(super) fn list_from(&mut self, entry: Option<&Entry>) {
        self.list_patches(0);
        if let Some(at) = self.entries.iter().position(|e| Some(e) == entry) {
            self.menu = Menu::Patches {
                at,
                deleting: false,
            };
        }
    }

    /// The start of the name of each component that plays in it.
    fn inside(&self, entry: &Entry) -> String {
        let file = self.store.as_ref().and_then(|s| match entry {
            Entry::Saved(name) => Some(s.patch(name)),
            Entry::Previous => Some(s.previous()),
            Entry::Starter => None,
        });
        let text = file.and_then(|f| fs::read_to_string(f).ok());
        let playing = text.as_deref().unwrap_or_default().lines().filter_map(|l| {
            let (name, state) = l.strip_prefix('[')?.split_once("] ")?;
            let on = state.split_whitespace().any(|w| w == "on");
            let c = self.components.iter().find(|c| on && c.name == name)?;
            Some(c.title.chars().take(3).collect())
        });
        playing.collect::<Vec<String>>().join(" ")
    }

    pub(super) fn list_patches(&mut self, at: usize) {
        self.entries = self
            .store
            .as_ref()
            .map(Store::names)
            .unwrap_or_default()
            .into_iter()
            .map(Entry::Saved)
            .collect();
        if self.store.as_ref().is_some_and(|s| s.previous().exists()) {
            self.entries.push(Entry::Previous);
        }
        self.entries.push(Entry::Starter);
        self.inside = self.entries.iter().map(|e| self.inside(e)).collect();
        self.menu = Menu::Patches {
            at: at.min(self.entries.len() - 1),
            deleting: false,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    /// A folder that is deleted afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("terminal-acid-{name}-{}", std::process::id())))
        }

        fn rack(&self, what: Option<&str>) -> Rack {
            let mut r = Rack::fixed();
            r.store = Some(Store::new(self.0.clone()));
            r.start(what, true).unwrap();
            r
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn press(r: &mut Rack, keys: &str) {
        for c in keys.chars() {
            let code = match c {
                '\n' => KeyCode::Enter,
                '\x1b' => KeyCode::Esc,
                '<' => KeyCode::Backspace,
                '\x7f' => KeyCode::Delete,
                '\t' => KeyCode::Tab,
                '^' => KeyCode::Up,
                '>' => KeyCode::Right,
                c => KeyCode::Char(c),
            };
            let key = KeyEvent::new(code, KeyModifiers::NONE);
            assert!(r.play(key) || r.key(key), "{c:?} did nothing");
        }
    }

    fn playing(r: &Rack) -> Vec<&str> {
        r.slots
            .iter()
            .filter(|s| s.on)
            .map(|s| s.component.as_str())
            .collect()
    }

    fn settle(r: &mut Rack) {
        let quiet = crate::audio::Levels::default();
        (0..40).for_each(|_| r.update(&quiet, 0.0, 1.0 / 60.0));
    }

    #[test]
    fn patches_survive_a_round_trip() {
        let folder = Folder::new("round-trip");
        let mut r = folder.rack(Some("cube,twist,cube"));
        press(&mut r, "\t\t "); // the twist goes out
        press(&mut r, "\t\t\t\t\tvvvv,cc"); // past the triggers, round to the second cube
        press(&mut r, "sq hex/<\n"); // letters that are also commands
        assert_eq!((r.patch.as_deref(), r.changed), (Some("q hex"), false));
        let text = r.to_text();
        assert!(
            text.contains("amount = 0.50, bar +0.2, beat +0.4"),
            "{text}"
        );
        let again = folder.rack(Some("q hex"));
        // The rest are listed too, each at the end of its section.
        let all = again.to_text();
        let mut blocks = all.split("\n\n").map(str::trim);
        assert!(
            text.split("\n\n")
                .map(str::trim)
                .all(|b| blocks.any(|x| x == b)),
            "{all}"
        );
        assert_eq!(playing(&again), ["cube", "cube"]);
        assert_eq!(again.slots.len(), super::super::BUILT_IN.len() + 1); // the rest are listed too
    }

    #[test]
    fn the_list_stays_open_and_shows_what_plays() {
        let folder = Folder::new("list");
        let mut r = folder.rack(Some("orb,twist"));
        press(&mut r, "sa\n");
        let other = "[matrix] on\n[cube] off\n[trails] on locked\n";
        r.change_to_text(other, None).unwrap();
        press(&mut r, "sb\n");
        let at = |r: &Rack| match r.menu {
            Menu::Patches { at, .. } => r.entries[at].title().to_owned(),
            _ => "closed".into(),
        };
        press(&mut r, "l");
        assert_eq!(at(&r), "b"); // the one that is playing
        assert_eq!(r.inside[..2], ["Orb Twi", "Mat Zoo"]);
        press(&mut r, "^\n");
        assert_eq!((at(&r).as_str(), playing(&r)), ("a", vec!["orb", "twist"]));
        // Undo works in the list, which then shows that b plays again.
        press(&mut r, "u");
        assert_eq!((at(&r).as_str(), r.patch.as_deref()), ("a", Some("b")));
        let rows = r.draw(40);
        let of = |name: &str| rows.iter().find(|l| l.contains(&format!(" {name}  ")));
        assert!(of("2 b").unwrap().contains('●') && !of("1 a").unwrap().contains('●'));
        press(&mut r, "U");
        assert_eq!(r.patch.as_deref(), Some("a"));
        press(&mut r, "l");
        assert_eq!(at(&r), "closed");
    }

    #[test]
    fn components_listed_later_are_not_changes() {
        let folder = Folder::new("listed-later");
        let mut r = folder.rack(Some("cube,twist"));
        press(&mut r, "sshort\n");
        let mut again = folder.rack(Some("short"));
        assert_eq!(
            (again.slots.len(), again.changed),
            (super::super::BUILT_IN.len(), false)
        );
        for changed in [true, false] {
            press(&mut again, " "); // the cube goes out, and comes back
            again.keep();
            assert_eq!(again.changed, changed);
        }
        press(&mut again, "\t "); // something else comes in
        again.keep();
        assert!(again.changed);
    }

    #[test]
    fn loading_crossfades_and_keeps_the_old_one() {
        let folder = Folder::new("crossfade");
        let mut r = folder.rack(Some("orb"));
        press(&mut r, "sround\n");
        press(&mut r, "l^\n"); // the last in the list is the starter
        r.update(&crate::audio::Levels::default(), 0.0, 0.1);
        let mid: Vec<_> = r.layers().iter().map(|l| l.component.to_owned()).collect();
        settle(&mut r);
        assert_eq!(playing(&r), ["hexagons", "cube", "trails"]);
        assert!(r.slots.iter().all(|s| !s.leaving));
        assert!(r.choosing()); // the list stays
        press(&mut r, "1");
        assert_eq!(
            (playing(&r), r.patch.as_deref()),
            (vec!["orb"], Some("round"))
        );
        press(&mut r, "2"); // back to the one before, which swaps them
        assert_eq!(playing(&r), ["hexagons", "cube", "trails"]);
        press(&mut r, "2");
        assert_eq!(
            (playing(&r), r.patch.as_deref()),
            (vec!["orb"], Some("round"))
        );
        assert!(mid.len() <= 4 && mid.contains(&"cube".to_owned()));
    }

    #[test]
    fn settings_come_back_whatever_the_patch() {
        let folder = Folder::new("settings");
        let mut r = folder.rack(Some("orb"));
        let first = r.beat_threshold();
        r.set_patch_fade(1.25);
        r.shared[super::super::AUTO].param.set(0.0); // not kept
        r.keep();
        let mut r = folder.rack(Some("cube"));
        assert_eq!((r.beat_threshold(), r.patch_fade()), (first, 1.25));
        let path = folder.0.join("params.txt");
        assert_eq!(fs::read_to_string(&path).unwrap(), "patch_fade = 1.25\n");
        // Defaults aren't written down, and what it doesn't know is left alone.
        fs::write(&path, "patch_fade = 2\nold.thing = 4\n").unwrap();
        r.load_settings();
        let default = r.shared[1].param.default;
        r.switch_trigger(0);
        r.triggers[1].knobs[1].param.set(4.0);
        r.keep();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("drop_on = 0\nhit_rest = 4\n"), "{text}");
        let again = folder.rack(None);
        assert!(!again.triggers[0].on && again.triggers[1].knobs[1].param.value == 4.0);
        r.switch_trigger(0);
        r.triggers[1].knobs[1].param.set(10.0);
        r.set_patch_fade(default);
        r.keep();
        assert_eq!(fs::read_to_string(&path).unwrap(), "old.thing = 4\n");
    }

    #[test]
    fn the_last_rack_comes_back() {
        let folder = Folder::new("last");
        let mut r = folder.rack(None);
        r.keep();
        assert!(!folder.0.exists()); // nothing was touched, so nothing is written
        r.select(0, true);
        press(&mut r, " ");
        r.keep();
        let mut r = folder.rack(None);
        r.select(0, true);
        assert_eq!(playing(&r), ["starfield", "hexagons", "cube", "trails"]);
        press(&mut r, "sstars\n ");
        r.keep();
        assert!(r.changed);
        let r = folder.rack(None);
        assert_eq!((r.patch.as_deref(), r.changed), (Some("stars"), true));
        // Starting with something else doesn't lose it.
        let mut r = folder.rack(Some("orb"));
        press(&mut r, "l2");
        assert_eq!(playing(&r), ["hexagons", "cube", "trails"]);
    }

    #[test]
    fn replacing_renaming_and_deleting_take_care() {
        let folder = Folder::new("care");
        let mut r = folder.rack(Some("orb"));
        press(&mut r, "sone\n");
        press(&mut r, "s<<<two\n");
        press(&mut r, "s<<<one\n");
        assert!(r.typing() && r.message.contains("again"), "{}", r.message);
        press(&mut r, "\x1b");
        assert_eq!(r.patch.as_deref(), Some("two"));
        press(&mut r, "l^n<<<two\n"); // that name is taken
        assert!(r.typing() && r.patch_exists("one"));
        press(&mut r, "<<<three\n");
        assert!(r.patch_exists("three") && !r.patch_exists("one"));
        press(&mut r, "n\x1b"); // stays with the same one
        press(&mut r, "x");
        assert!(r.patch_exists("three"));
        press(&mut r, "x");
        assert!(!r.patch_exists("three") && r.patch_exists("two"));
        press(&mut r, "\x1bs<<<../oops\n");
        assert!(r.typing());
    }

    #[test]
    fn an_empty_rack_does_not_replace_a_patch() {
        let folder = Folder::new("empty");
        let mut r = folder.rack(Some("cube"));
        r.save("mine").unwrap();
        let file = r.store.as_ref().unwrap().patch("mine");
        let before = fs::read(&file).unwrap();
        press(&mut r, "\x7f"); // still fading out
        assert!(r.save("mine").is_err() && r.save("other").is_err());
        settle(&mut r);
        assert!(r.slots.is_empty() && r.save("mine").is_err());
        assert_eq!(fs::read(&file).unwrap(), before);
        assert!(!r.patch_exists("other"));
    }

    #[test]
    fn what_could_not_be_kept_is_tried_again() {
        let folder = Folder::new("blocked");
        let mut r = folder.rack(Some("cube"));
        r.slots[0].knobs[1].param.set(1.5);
        r.triggers[1].knobs[1].param.set(33.0);
        fs::write(&folder.0, "in the way").unwrap();
        r.keep();
        assert!(r.message.contains("can't remember"), "{}", r.message);
        r.message.clear();
        r.keep();
        assert_eq!(r.message, ""); // once is enough
        fs::remove_file(&folder.0).unwrap();
        r.keep();
        let again = folder.rack(None);
        // The others are listed after it, switched off.
        assert!(again.to_text().starts_with(&r.to_text()));
        assert_eq!(again.triggers[1].knobs[1].param.value, 33.0);
    }

    #[test]
    fn saving_a_patch_does_not_hide_a_failure() {
        let folder = Folder::new("half");
        let mut r = folder.rack(Some("cube"));
        let mut renderer = crate::render::Renderer::new(16, 16).unwrap();
        r.poll(&mut renderer);
        // Patches can be written, but not the last rack.
        let last = r.store.as_ref().unwrap().last();
        fs::create_dir_all(&last).unwrap();
        r.save("mine").unwrap();
        r.message = "saved mine".into();
        r.checked = None;
        r.poll(&mut renderer);
        assert!(r.patch_exists("mine") && r.message.contains("can't remember"));
    }

    #[test]
    fn a_mistake_in_a_shader_does_not_lose_its_settings() {
        let folder = Folder::new("typo");
        let cube = super::super::BUILT_IN.iter().find(|c| c.0 == "cube");
        let (_, source, good) = *cube.unwrap();
        let bad = good.replacen(", value", " value", 1);
        let start = |spec: &str, what| {
            let mut r = Rack::fixed();
            let mine = super::super::Component::new("mine".into(), source.into(), spec.into());
            r.components.push(mine);
            r.store = Some(Store::new(folder.0.clone()));
            r.start(what, true).unwrap();
            r
        };
        let mine = |r: &Rack| r.slots.iter().find(|s| s.component == "mine").cloned();
        let mut r = start(good, Some("mine"));
        for knob in &mut r.slots[0].knobs[1..] {
            knob.param.set(knob.param.max);
        }
        r.keep();
        let before = mine(&r).unwrap().to_text();

        let mut r = start(&bad, None);
        let mut renderer = crate::render::Renderer::new(16, 16).unwrap();
        r.compile(&mut renderer);
        assert!(r.error().is_some() && mine(&r).unwrap().knobs.len() == 1);
        // Something else changes, so it is all written again.
        r.slots.iter_mut().for_each(|s| s.on = true);
        r.keep();
        let mut r = start(&bad, None);
        let c = r.components.iter_mut().find(|c| c.name == "mine").unwrap();
        c.set_spec(good.into());
        r.compile(&mut renderer);
        let after = mine(&r).unwrap();
        assert!(after.to_text() == before && after.unplaced.is_empty());
    }

    #[test]
    fn only_a_rack_that_stays_replaces_the_last_one() {
        let folder = Folder::new("stays");
        let mut r = folder.rack(Some("orb"));
        r.slots[0].locked = true;
        r.keep();
        let previous = r.store.as_ref().unwrap().previous();
        for stays in [false, true] {
            let mut r = Rack::fixed();
            r.store = Some(Store::new(folder.0.clone()));
            r.start(Some("cube"), stays).unwrap();
            assert_eq!(previous.exists(), stays);
        }
    }

    #[test]
    fn every_patch_comes_back_as_it_was() {
        let mut r = Rack::fixed();
        for _ in 0..300 {
            r.slots = r.surprise();
            let text = r.to_text();
            r.apply(&text).unwrap();
            assert_eq!(r.to_text(), text);
        }
    }

    #[test]
    fn both_connections_are_saved_the_clock_first() {
        let mut r = Rack::fixed();
        for text in [
            "wave +0.3, bass -0.2",
            "bass -0.2, wave +0.3",
            "bass -0.2,wave 0.3",
        ] {
            r.fill("").unwrap();
            r.apply(&format!("[orb] on\nsize = 0.40, {text}\n"))
                .unwrap();
            let saved = r.to_text();
            assert!(
                saved.contains("size = 0.40, wave +0.3, bass -0.2\n"),
                "{saved}"
            );
        }
    }

    #[test]
    fn odd_files_do_no_harm() {
        let mut r = Rack::fixed();
        r.fill("orb").unwrap();
        assert!(r.apply("nonsense").is_err());
        assert_eq!(playing(&r), ["orb"]);
        r.apply("size = 2\n[gone] on\nsize = 1\n[cube] on\nsize = 99, beat x\nspeed = NaN, bass 7\nwhat = 1\n[").unwrap();
        settle(&mut r);
        assert!(r.message.contains("gone"));
        let cube = &r.slots[0];
        assert_eq!(
            (cube.component.as_str(), cube.knobs[1].param.value),
            ("cube", 2.0)
        );
        assert!(
            cube.knobs[1].links == [None; 2]
                && cube.knobs[2].param.value == cube.knobs[2].param.default
        );
        assert_eq!(
            cube.knobs[2].link(super::super::Kind::Heard).unwrap().depth,
            1.0
        );
        r.apply(&"[cube] on\n".repeat(200)).unwrap();
        settle(&mut r);
        assert_eq!(r.slots.len(), MAX_SLOTS);
    }
}
