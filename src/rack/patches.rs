//! Saving and loading the rack, in the format that `crate::patch` describes.

use std::collections::BTreeSet;
use std::io;

use super::evolve::Moment;
use super::judge::playing;
use super::{Knob, MAX_SLOTS, Menu, Rack, Slot};
use crate::patch::{Part, Patch, Setting, began_as};
use crate::slider::Param;
use crate::storage::Storage;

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
    pub const ALL: [Self; 3] = [Self::Yes, Self::No, Self::Unpleasant];
}

/// Where everything is kept.
pub struct Store {
    pub files: Box<dyn Storage>,
}

/// Something in the list of patches.
#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    Saved(String),
    /// The rack that the last load replaced, for as long as the program runs.
    Previous,
    /// The safety copy of the rack when the program last ran.
    Session,
    Starter,
}

impl Entry {
    pub fn title(&self) -> &str {
        match self {
            Self::Saved(name) => name,
            Self::Previous => "(the one before this)",
            Self::Session => "(last session)",
            Self::Starter => "(the starting rack)",
        }
    }
}

impl Store {
    pub fn new(files: impl Storage + 'static) -> Self {
        let files = Box::new(files);
        Self { files }
    }

    pub fn patch(&self, name: &str) -> String {
        format!("patches/{name}.toml")
    }

    /// A safety copy of the rack while the program runs...
    pub fn session(&self) -> &'static str {
        "state/session.toml"
    }

    /// ...and the one from before, once there is a new one.
    pub fn last_session(&self) -> &'static str {
        "state/last-session.toml"
    }

    fn settings(&self) -> &'static str {
        "params.txt"
    }

    /// Where a sweep leaves the patches it found.
    pub fn gallery(&self) -> &'static str {
        "gallery"
    }

    /// Where the patches that got this answer are remembered, whatever becomes of
    /// them.
    pub fn answers(&self, answer: Answer) -> String {
        let answer = match answer {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::Unpleasant => "unpleasant",
        };
        format!("answers/{answer}")
    }

    /// Remembers an answer, and returns its file.
    pub fn answer(&self, answer: Answer, patch: &str) -> io::Result<String> {
        let folder = self.answers(answer);
        let last = self.numbered(&folder).last().map_or(0, |(n, _)| *n);
        let file = numbered(&folder, last + 1);
        self.files.write(&file, patch)?;
        Ok(file)
    }

    /// The patches in a folder whose names are numbers, in order.
    pub fn numbered(&self, folder: &str) -> Vec<(usize, String)> {
        let names = self.files.list(folder).into_iter();
        let mut files: Vec<(usize, String)> = names
            .filter_map(|name| {
                let number = name.strip_suffix(".toml")?.parse().ok()?;
                Some((number, format!("{folder}/{name}")))
            })
            .collect();
        files.sort();
        files
    }

    /// Everything you have judged, and everything you saved, as text.
    pub fn judged(&self) -> BTreeSet<String> {
        let answers = Answer::ALL.map(|a| self.numbered(&self.answers(a)));
        let answers = answers.into_iter().flatten();
        answers
            .filter_map(|(_, file)| self.files.read(&file).ok())
            .chain(self.saved())
            .collect()
    }

    /// Everything you saved, as text.
    pub fn saved(&self) -> Vec<String> {
        let names = self.names().into_iter();
        names
            .filter_map(|n| self.files.read(&self.patch(&n)).ok())
            .collect()
    }

    /// This name, or one like it that isn't in use.
    pub fn free_name(&self, name: &str) -> String {
        std::iter::once(name.to_owned())
            .chain((2..).map(|i| format!("{name} ({i})")))
            .find(|n| !self.files.exists(&self.patch(n)))
            .expect("there is always another number")
    }

    fn names(&self) -> Vec<String> {
        let files = self.files.list("patches").into_iter();
        let mut names: Vec<String> = files
            .filter_map(|f| Some(f.strip_suffix(".toml")?.to_owned()))
            .filter(|n| check_name(n).is_ok())
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }
}

/// The name of a patch in a folder where they have numbers.
pub fn numbered(folder: &str, number: usize) -> String {
    format!("{folder}/{number:04}.toml")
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

/// These components as the text of a patch.
pub fn to_text<'a>(slots: impl IntoIterator<Item = &'a Slot>) -> String {
    let parts = slots.into_iter().map(|s| s.part().write());
    parts.collect()
}

/// The text of a patch such as "cube size=0.3, orb locked, twist out".
#[cfg(test)]
pub fn patch_of(patch: &str) -> String {
    let part = |part: &str| {
        let mut words = part.split_whitespace();
        let mut part = Part {
            name: words.next().unwrap().to_owned(),
            on: true,
            locked: false,
            sliders: Vec::new(),
        };
        for word in words {
            match word.split_once('=') {
                Some((name, value)) => {
                    let setting = Setting::plain(value.parse().unwrap());
                    part.sliders.push((name.to_owned(), setting));
                }
                None if word == "out" => part.on = false,
                None => part.locked = word == "locked",
            }
        }
        part.write()
    };
    patch.split(',').map(part).collect()
}

impl Slot {
    fn part(&self) -> Part {
        let knobs = self.knobs.iter().map(|k| (&k.param.name, k.setting()));
        let unplaced = self.unplaced.iter().map(|(name, s)| (name, *s));
        Part {
            name: self.component.clone(),
            on: self.on,
            locked: self.locked,
            sliders: knobs
                .chain(unplaced)
                .map(|(name, s)| (name.clone(), s))
                .collect(),
        }
    }

    /// Sets a slider as it is in a patch.
    pub(super) fn put(&mut self, name: &str, setting: Setting) {
        match self.knobs.iter_mut().find(|k| k.param.name == name) {
            Some(knob) => knob.put(&setting),
            None => self.unplaced.push((name.to_owned(), setting)),
        }
    }
}

impl Rack {
    /// The rack as a patch. What is out is only in it if it was there already, or if
    /// you have tuned it since.
    pub(super) fn to_text(&self) -> String {
        let staying = self.slots.iter().filter(|s| !s.leaving);
        to_text(staying.filter(|s| s.on || s.is_kept()))
    }

    /// Puts the patch in `text` into the rack, without a fade. Components that it
    /// doesn't mention are listed too, switched off.
    pub(super) fn apply(&mut self, text: &str) -> Result<(), String> {
        let patch = Patch::read(text)?;
        self.slots.clear();
        let mut missing = Vec::new();
        for part in patch.parts {
            if self.slots.len() >= MAX_SLOTS || !self.push(&part.name) {
                missing.push(part.name);
                continue;
            }
            let slot = self.slots.last_mut().expect("just added");
            (slot.on, slot.locked, slot.listed) = (part.on, part.locked, true);
            for (name, setting) in part.sliders {
                slot.put(&name, setting);
            }
        }
        self.sort();
        self.list_the_rest();
        let first = self.slots.iter().position(|s| s.on).unwrap_or(0);
        self.select(first, true);
        self.message = match patch.mistakes.as_slice() {
            _ if !missing.is_empty() => format!("missing: {}", missing.join(", ")),
            [] => String::new(),
            [one] => one.clone(),
            [first, rest @ ..] => format!("{} mistakes: {first}", rest.len() + 1),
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

    /// How a patch is saved, written as the rack would be if it were the same.
    fn saved_text(&mut self, patch: &str) -> Option<String> {
        let store = self.store.as_ref()?;
        let text = store.files.read(&store.patch(patch)).ok()?;
        self.aside(|r| {
            r.apply(&text).ok()?;
            Some(r.to_text())
        })
    }

    /// Components that another patch doesn't mention stay as you have tuned them.
    fn keep_tuned(&self, slots: &mut [Slot]) {
        for slot in slots.iter_mut().filter(|s| !s.on && !s.listed) {
            let mut mine = self.slots.iter().filter(|s| s.component == slot.component);
            if let Some(mine) = mine.find_map(Slot::put_away) {
                *slot = mine;
            }
        }
    }

    /// Changes to the patch in `text`, which has this name if it was saved.
    pub(super) fn change_to_text(
        &mut self,
        text: &str,
        patch: Option<String>,
    ) -> Result<(), String> {
        let (mut slots, missing) = self.read_patch(text)?;
        self.keep_tuned(&mut slots);
        let saved = patch.as_ref().and_then(|p| self.saved_text(p));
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

    /// Adds every component not in the rack yet, switched off. Each goes before the
    /// first one that is usually drawn after it.
    fn list_the_rest(&mut self) {
        for name in self.in_order() {
            if self.slots.len() >= MAX_SLOTS || self.slots.iter().any(|s| s.component == name) {
                continue;
            }
            let Some(new) = self.make(&name).map(Slot::out) else {
                continue;
            };
            let place = (!new.is_source, self.place(&name));
            let later = |s: &Slot| (!s.is_source, self.place(&s.component)) > place;
            let at = self.slots.iter().position(later);
            self.slots.insert(at.unwrap_or(self.slots.len()), new);
        }
    }

    /// Sets up the rack when the program starts: a saved patch, a list of
    /// components, or by default the starting rack.
    pub fn start(&mut self, what: Option<&str>) -> Result<(), String> {
        self.load_settings();
        match what.filter(|w| !w.is_empty()) {
            None => self.starter(),
            Some(what) => {
                let store = self.store.as_ref().filter(|_| check_name(what).is_ok());
                let saved = store.and_then(|s| s.files.read(&s.patch(what)).ok());
                match saved {
                    Some(text) => {
                        self.apply(&text)?;
                        self.patch = Some(what.to_owned());
                        self.saved = Some(self.to_text());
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
            }
        }
        self.kept = self.with_name();
        self.changed = false;
        Ok(())
    }

    fn with_name(&self) -> String {
        let name = self.patch.as_deref().map(began_as);
        name.unwrap_or_default() + &self.to_text()
    }

    pub(super) fn is_changed(&self) -> bool {
        self.saved.as_ref().is_some_and(|s| *s != self.to_text())
    }

    /// Keeps a safety copy of the rack, and the settings for next time, if they
    /// have changed.
    pub fn keep(&mut self) {
        self.changed = self.is_changed();
        let text = self.with_name();
        let mut result = Ok(());
        if text != self.kept {
            result = self.keep_session(&text);
            if result.is_ok() {
                self.kept = text;
            }
        }
        let result = result.and(self.keep_settings());
        // It tries again each time, but says so once.
        if let Err(e) = &result
            && !self.keep_failed
        {
            self.message = format!("can't keep a copy of this: {e}");
        }
        self.keep_failed = result.is_err();
    }

    /// The first one makes way for the copy from the last session, so that starting
    /// the program and quitting at once doesn't lose that.
    fn keep_session(&mut self, text: &str) -> io::Result<()> {
        let Some(store) = &self.store else {
            return Ok(());
        };
        let session = store.session();
        if !self.has_session && store.files.exists(session) {
            store.files.rename(session, store.last_session())?;
        }
        store.files.write(session, text)?;
        self.has_session = true;
        Ok(())
    }

    /// The copy from the last session, if there is one.
    fn last_session(&self) -> Option<&'static str> {
        let store = self.store.as_ref()?;
        let exists = |f: &&str| store.files.exists(f);
        let session = Some(store.session()).filter(|f| !self.has_session && exists(f));
        session.or(Some(store.last_session()).filter(exists))
    }

    /// Leaves it to the next `poll`, so that what goes wrong isn't hidden behind
    /// what is said about a patch now.
    fn keep_soon(&mut self) {
        self.changed = self.is_changed();
        self.kept_at = None;
    }

    /// The sliders that aren't part of a patch.
    fn load_settings(&mut self) {
        let store = self.store.as_ref();
        let text = store.map(|s| s.files.read(s.settings()));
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
            if let Some(store) = &self.store {
                store.files.write(store.settings(), &text)?;
            }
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
        let saved = store.files.write(&store.patch(name), &text);
        saved.map_err(|e| format!("could not save: {e}"))?;
        let playing = playing(&self.slots);
        if new && !playing.is_empty() {
            // It is saved, so it is no disaster if this fails.
            let _ = store.answer(Answer::Yes, &playing);
        }
        self.forgive(&playing);
        for slot in &mut self.slots {
            slot.listed = slot.on || slot.is_kept();
        }
        self.patch = Some(name.to_owned());
        self.saved = Some(text);
        self.played.retain(|n| n != name);
        self.keep_soon();
        Ok(())
    }

    pub(super) fn patch_exists(&self, name: &str) -> bool {
        let store = self.store.as_ref();
        store.is_some_and(|s| s.files.exists(&s.patch(name)))
    }

    pub(super) fn load_entry(&mut self, entry: &Entry) -> Result<(), String> {
        let (text, patch) = self
            .open(entry)
            .map_err(|e| format!("could not load: {e}"))?;
        let before = (self.to_text(), self.patch.clone());
        if let Entry::Saved(name) = entry {
            self.played.retain(|n| n != name);
        }
        self.change_to_text(&text, patch)?;
        self.previous = Some(before);
        self.keep_soon();
        Ok(())
    }

    /// What is in an entry of the list, and the patch that it began as.
    fn open(&self, entry: &Entry) -> io::Result<(String, Option<String>)> {
        let gone = || io::Error::other("it is no longer there");
        Ok(match entry {
            Entry::Saved(name) => {
                let store = self.store.as_ref().ok_or_else(gone)?;
                (store.files.read(&store.patch(name))?, Some(name.clone()))
            }
            Entry::Previous => self.previous.clone().ok_or_else(gone)?,
            Entry::Session => {
                let store = self.store.as_ref().ok_or_else(gone)?;
                let text = store.files.read(self.last_session().ok_or_else(gone)?)?;
                let patch = Patch::read(&text).ok().and_then(|p| p.began_as);
                (text, patch)
            }
            Entry::Starter => (include_str!("../starter.toml").into(), None),
        })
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
        let store = self.store.as_ref()?;
        let text = store.files.read(&store.patch(name)).ok()?;
        let (mut slots, missing) = self.read_patch(&text).ok()?;
        if !slots.iter().any(|s| s.on) {
            return None;
        }
        let saved = to_text(slots.iter().filter(|s| s.on || s.is_kept()));
        self.keep_tuned(&mut slots);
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
            saved: Some(saved),
        };
        self.change(to, true);
        self.message = missing;
        Some(())
    }

    pub(super) fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder")?;
        let renamed = store.files.rename(&store.patch(from), &store.patch(to));
        renamed.map_err(|e| format!("could not rename: {e}"))?;
        if self.patch.as_deref() == Some(from) {
            self.patch = Some(to.to_owned());
        }
        Ok(())
    }

    pub(super) fn delete(&mut self, name: &str) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder")?;
        let deleted = store.files.remove(&store.patch(name));
        deleted.map_err(|e| format!("could not delete: {e}"))?;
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
        let patch = self.open(entry).ok();
        let patch = patch.and_then(|(text, _)| Patch::read(&text).ok());
        let parts = patch.map_or(Vec::new(), |p| p.parts).into_iter();
        let playing = parts.filter(|p| p.on).filter_map(|p| {
            let c = self.components.iter().find(|c| c.name == p.name)?;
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
        if self.previous.is_some() {
            self.entries.push(Entry::Previous);
        }
        if self.last_session().is_some() {
            self.entries.push(Entry::Session);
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
    use crate::input::{KeyCode, KeyEvent, KeyModifiers};
    use crate::storage;
    use std::fs;
    use std::path::PathBuf;

    /// A folder that is deleted afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("terminal-acid-{name}-{}", std::process::id())))
        }

        fn rack(&self, what: Option<&str>) -> Rack {
            let mut r = Rack::fixed();
            r.store = Some(Store::new(storage::Folder(self.0.clone())));
            r.start(what).unwrap();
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
        let amount =
            "amount = { value = 0.5, follows = { bar = 0.2, beat = 0.4 }, within = [0, 1] }";
        assert!(text.contains(amount), "{text}");
        let again = folder.rack(Some("q hex"));
        assert_eq!(again.to_text(), text);
        assert_eq!(playing(&again), ["cube", "cube"]);
        assert_eq!(again.slots.len(), super::super::BUILT_IN.len() + 1); // the rest are listed too
    }

    #[test]
    fn the_list_stays_open_and_shows_what_plays() {
        let folder = Folder::new("list");
        let mut r = folder.rack(Some("orb,twist"));
        press(&mut r, "sa\n");
        let other = &patch_of("matrix, cube out, trails locked");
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
    fn every_start_is_the_same_and_the_last_session_is_in_the_list() {
        let folder = Folder::new("last");
        let title = |r: &Rack, i: usize| r.entries.get(i).map(|e| e.title().to_owned());
        let mut r = folder.rack(None);
        r.keep();
        assert!(!folder.0.exists()); // nothing was touched, so nothing is written
        r.select(0, true);
        press(&mut r, " ");
        r.keep();
        // It is drawn where it usually is, behind the others.
        let stars = ["starfield", "hexagons", "cube", "trails"];
        assert_eq!(playing(&r), stars);
        press(&mut r, "l");
        assert_eq!(title(&r, 0).as_deref(), Some("(the starting rack)"));
        press(&mut r, "l");
        press(&mut r, "sstars\n ");
        r.keep();
        // Starting and quitting at once changes nothing.
        for _ in 0..2 {
            let mut r = folder.rack(None);
            r.keep();
            assert_eq!((playing(&r), r.patch.as_deref()), (stars[1..].into(), None));
        }
        let mut r = folder.rack(Some("orb"));
        press(&mut r, " ");
        r.keep(); // now there are two copies
        press(&mut r, "l");
        assert_eq!(title(&r, 1).as_deref(), Some("(last session)"));
        press(&mut r, "2");
        assert_eq!((r.patch.as_deref(), r.changed), (Some("stars"), true));
        assert_eq!(playing(&r), stars[1..]);
        assert_eq!(title(&r, 1).as_deref(), Some("(the one before this)"));
        r.keep();
        // The one from the session before that is gone, and this is the last one.
        let mut r = folder.rack(None);
        press(&mut r, "l2");
        assert_eq!((r.patch.as_deref(), r.changed), (Some("stars"), true));
    }

    #[test]
    fn what_you_tuned_stays_out_of_other_patches() {
        let folder = Folder::new("tuned");
        let mut r = folder.rack(Some("orb"));
        press(&mut r, "sround\n");
        let orb = r.to_text();
        r.change_to_text(&patch_of("cube, terrain out"), None)
            .unwrap();
        let find = |r: &Rack, name: &str| {
            let slot = r.slots.iter().find(|s| s.component == name);
            slot.unwrap().clone()
        };
        let select = |r: &mut Rack, name: &str| {
            let i = r.slots.iter().position(|s| s.component == name).unwrap();
            r.select(i, true);
            r.knob = 1;
        };
        // Out, but tuned by hand or in the patch, and so a part of it.
        select(&mut r, "twist");
        press(&mut r, ">");
        let twist = to_text([&find(&r, "twist")]);
        let text = r.to_text();
        assert!(text.contains(&twist) && text.contains("\"terrain\""));
        assert_eq!(text.matches("[[component]]").count(), 3);
        // It stays like that for another patch, without being a part of that one.
        press(&mut r, "l1l");
        assert_eq!((r.to_text(), r.is_changed()), (orb, false));
        assert_eq!(to_text([&find(&r, "twist")]), twist);
        assert!(find(&r, "cube").is_as_it_came());
        // Nor does switching it on and off make it one, but saving it does.
        select(&mut r, "twist");
        press(&mut r, " ");
        assert!(r.is_changed());
        press(&mut r, " ");
        assert!(!r.is_changed());
        press(&mut r, " s\n ");
        assert!(
            r.to_text()
                .contains(&twist.replace("on = true", "on = false"))
        );
        // As it came, there is nothing to keep.
        press(&mut r, "r");
        r.change_to_text(&patch_of("cube"), None).unwrap();
        assert!(find(&r, "twist").is_as_it_came() && find(&r, "orb").is_as_it_came());
    }

    #[test]
    fn a_patch_moves_as_it_did_whatever_the_range_is_now() {
        let text = patch_of("cube").replace(
            "sliders]\n",
            "sliders]\nsize = { value = 3, \
            follows = { beat = 2.85 }, within = [0.1, 3.5] }\nspeed = 9\n",
        );
        let mut r = Rack::fixed(); // where the size goes from 0.1 to 2
        r.apply(&text).unwrap();
        let quiet = crate::audio::Levels::default();
        let loud = crate::audio::Levels {
            beat: 1.0,
            ..Default::default()
        };
        let live = |r: &mut Rack, levels: &_| {
            r.update(levels, 0.0, 0.1);
            let cube = r.slots.iter().find(|s| s.component == "cube").unwrap();
            [cube.knobs[1].live, cube.knobs[2].live]
        };
        assert_eq!(live(&mut r, &quiet), [3.0, 9.0]);
        assert_eq!(live(&mut r, &loud), [3.5, 9.0]);
        assert!(
            r.to_text()
                .contains("follows = { beat = 2.85 }, within = [0.1, 3.5]")
        );
        // It can only get weaker, a tenth of the range at a time.
        r.knob = 1;
        press(&mut r, ".");
        assert!(r.to_text().contains("beat = 2.85 }, within = [0.1, 3.5]"));
        press(&mut r, ",");
        // Now it is about today's range, but the value stays.
        assert!(
            r.to_text()
                .contains("value = 3, follows = { beat = 2.66 }, within = [0.1, 2]")
        );
        assert_eq!(live(&mut r, &loud)[0], 3.0);
        press(&mut r, ">"); // with an arrow, it goes inside
        assert_eq!(live(&mut r, &loud)[0], 2.0);
    }

    #[test]
    fn the_starting_rack_can_be_read() {
        for mut r in [Rack::new(), Rack::fixed()] {
            r.start(None).unwrap();
            assert!(r.message.is_empty(), "{}", r.message);
            assert_eq!(playing(&r), ["hexagons", "cube", "trails"]);
            assert_eq!(r.slots.len(), super::super::BUILT_IN.len());
        }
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
        let file = folder.0.join("patches/mine.toml");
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
        assert!(r.message.contains("can't keep a copy"), "{}", r.message);
        r.message.clear();
        r.keep();
        assert_eq!(r.message, ""); // once is enough
        fs::remove_file(&folder.0).unwrap();
        r.keep();
        let mut again = folder.rack(None);
        press(&mut again, "l1"); // the last session
        assert_eq!(again.to_text(), r.to_text());
        assert_eq!(again.triggers[1].knobs[1].param.value, 33.0);
    }

    #[test]
    fn saving_a_patch_does_not_hide_a_failure() {
        let folder = Folder::new("half");
        let mut r = folder.rack(Some("cube"));
        let mut renderer = crate::render::Renderer::new(16, 16).unwrap();
        r.poll(&mut renderer);
        // Patches can be written, but not the copy of the rack.
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("state"), "in the way").unwrap();
        r.save("mine").unwrap();
        r.message = "saved mine".into();
        r.checked = None;
        r.poll(&mut renderer);
        assert!(r.patch_exists("mine") && r.message.contains("can't keep a copy"));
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
            r.store = Some(Store::new(storage::Folder(folder.0.clone())));
            r.start(what).unwrap();
            r
        };
        let mine = |r: &Rack| r.slots.iter().find(|s| s.component == "mine").cloned();
        let mut r = start(good, Some("mine"));
        for knob in &mut r.slots[0].knobs[1..] {
            knob.param.set(knob.param.max);
        }
        r.save("it").unwrap();
        let before = to_text(&mine(&r));

        let mut r = start(&bad, Some("it"));
        let mut renderer = crate::render::Renderer::new(16, 16).unwrap();
        r.compile(&mut renderer);
        assert!(r.error().is_some() && mine(&r).unwrap().knobs.len() == 1);
        // Something else changes, so it is all written again.
        r.slots.iter_mut().for_each(|s| s.on = true);
        r.save("it").unwrap();
        let mut r = start(&bad, Some("it"));
        let c = r.components.iter_mut().find(|c| c.name == "mine").unwrap();
        c.set_spec(good.into());
        r.compile(&mut renderer);
        let after = mine(&r).unwrap();
        assert!(to_text([&after]) == before && after.unplaced.is_empty());
    }

    #[test]
    fn every_patch_comes_back_as_it_was() {
        let mut r = Rack::fixed();
        let works = |c: &mut super::super::Component| c.working = Some(String::new());
        r.components.iter_mut().for_each(works); // or a surprise wouldn't use them
        for _ in 0..300 {
            r.slots = r.surprise();
            let text = r.to_text();
            r.apply(&text).unwrap();
            assert_eq!(r.to_text(), text);
        }
    }

    #[test]
    fn odd_files_do_no_harm() {
        let mut r = Rack::fixed();
        r.fill("orb").unwrap();
        assert!(r.apply("nonsense").is_err() && r.apply("").is_err());
        assert_eq!(playing(&r), ["orb"]);
        let sliders = "size = { value = 99, follows = { beet = 1 } }\nspeed = nan\nwhat = 1\n";
        r.apply(&(patch_of("gone") + &patch_of("cube") + sliders))
            .unwrap();
        assert!(r.message.contains("gone"));
        let cube = r.slots.iter().find(|s| s.on).unwrap();
        assert!(cube.component == "cube" && cube.knobs[1].param.value == 99.0);
        assert!(cube.knobs[1].links == [None; 2] && cube.knobs[2].is_as_it_came());
        assert!(r.to_text().contains("what = 1\n")); // perhaps it comes back
        r.apply(&(patch_of("cube") + sliders)).unwrap();
        assert!(
            r.message.starts_with("2 mistakes: line 7: "),
            "{}",
            r.message
        );
        r.apply(&patch_of("cube").repeat(200)).unwrap();
        settle(&mut r);
        assert_eq!(r.slots.len(), MAX_SLOTS);
    }
}
