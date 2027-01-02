//! Your own defaults: reads your files again whenever they change, and the keys that
//! go back to a default or make a new one.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::time::{Duration, Instant};

use super::auto::MODES;
use super::evolve::Step;
use super::{Component, FADE_TIME, Knob, Rack, THRESHOLD};
use crate::patch::tidy;
use crate::settings::{DOES, SHIPPED, Settings};
use crate::slider::{Param, alike};
use crate::yours::{Mine, keep};

const SETTINGS: &str = "settings.toml";
/// A mistake in a file takes longer to read than other news.
const SHOWN: Duration = Duration::from_secs(10);

fn file_about(component: &str) -> String {
    format!("components/{component}.toml")
}

/// What is in your files.
pub struct Yours {
    /// Each as it was last read, or why it couldn't be. One that has gone is blank.
    files: BTreeMap<String, Result<String, String>>,
    /// Those that had gone, or were blank, only the last time.
    missed: BTreeSet<String>,
    /// The settings that ship, and the last of yours that made sense.
    shipped: String,
    good: String,
    /// What is wrong with the settings.
    mistakes: Vec<String>,
    /// The mistakes that you have been told about.
    told: Vec<String>,
}

impl Yours {
    pub fn new() -> Self {
        Self {
            files: BTreeMap::new(),
            missed: BTreeSet::new(),
            shipped: SHIPPED.into(),
            good: String::new(),
            mistakes: Vec::new(),
            told: Vec::new(),
        }
    }

    /// Your settings want to start with something that isn't there.
    pub fn miss(&mut self, patch: &str) {
        let mistake = format!("wants to start with {patch}, which isn't there");
        self.mistakes.push(mistake);
    }

    /// What your file about a component says.
    pub fn about(&self, component: &str) -> String {
        let file = self.files.get(&file_about(component));
        file.and_then(|f| f.clone().ok()).unwrap_or_default()
    }
}

/// Where a slider is, whatever happens to the rack.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    home: Home,
    slider: String,
}

#[derive(Clone, PartialEq, Debug)]
enum Home {
    /// Which one of those with this name, as there can be several.
    Component(String, usize),
    Trigger(usize),
    Shared,
}

/// What `0` did last.
pub struct Zero {
    spot: Spot,
    /// Whether it is as it ships now, or at your default.
    shipped: bool,
    /// Whether undo knows how it was before.
    undoable: bool,
}

impl Knob {
    fn is_at(&self, shipped: bool) -> bool {
        let p = &self.param;
        let (value, follows) = if shipped {
            p.shipped
        } else {
            (p.default, p.follows)
        };
        same(p, p.value, value) && alike(self.links, follows)
    }

    /// Whether your range has room for how it is set.
    fn is_in_range(&self) -> bool {
        let p = &self.param;
        let fits = |strength: f32| strength.abs() < 1.0 + 1e-4;
        (p.min..=p.max).contains(&p.value) && self.links.iter().flatten().all(|l| fits(l.depth))
    }

    /// Where its value is among those with a name, if it has any.
    fn named(&self, value: f32, names: &[&str]) -> String {
        match names.get(value as usize) {
            Some(name) => (*name).to_owned(),
            None => format!("{value:.*}", self.param.decimals),
        }
    }
}

/// Whether these are the same value for a slider, but for rounding.
fn same(p: &Param, a: f32, b: f32) -> bool {
    (a - b).abs() <= p.step * 0.01
}

impl Rack {
    /// Reads your files again, and takes over what is new.
    pub(super) fn read_yours(&mut self) {
        let Some(store) = &self.store else { return };
        let listed = store.files.list("components").into_iter();
        let listed = listed.filter(|f| f.ends_with(".toml") && !f.starts_with('.'));
        let mut files: BTreeSet<String> = listed.map(|f| format!("components/{f}")).collect();
        files.insert(SETTINGS.into());
        files.extend(self.yours.files.keys().cloned());
        let mut new = Vec::new();
        for file in files {
            let text = match store.files.read(&file) {
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
                read => read.map_err(|e| format!("can't be read: {e}")),
            };
            let old = self.yours.files.get(&file);
            if old.map_or(text == Ok(String::new()), |old| *old == text) {
                self.yours.missed.remove(&file);
                continue;
            }
            // Some editors take the old file away before the new one is there.
            let blank = text.as_ref().is_ok_and(|t| t.trim().is_empty());
            if blank && self.yours.missed.insert(file.clone()) {
                continue;
            }
            self.yours.missed.remove(&file);
            new.push((file, text));
        }
        for (file, text) in new {
            self.take_over(file, text);
        }
    }

    /// One of your files says something else now.
    fn take_over(&mut self, file: String, text: Result<String, String>) {
        self.yours.files.insert(file.clone(), text.clone());
        if file == SETTINGS {
            match text {
                Ok(_) => self.set_up(),
                Err(e) => self.yours.mistakes = vec![e],
            }
            return;
        }
        let about = |c: &Component| file_about(&c.name) == file;
        if let Some(i) = self.components.iter().position(about) {
            match text {
                Ok(text) => {
                    self.components[i].yours = text;
                    self.lay_out(i);
                }
                Err(e) => self.components[i].mistakes = vec![e],
            }
        }
    }

    /// The settings that ship, as they are now.
    pub(super) fn ship_settings(&mut self, text: String) {
        if text != self.yours.shipped {
            self.yours.shipped = text;
            self.set_up();
        }
    }

    /// Takes over the settings. If yours make no sense at all, the last ones that did
    /// still count.
    fn set_up(&mut self) {
        let yours = match self.yours.files.get(SETTINGS) {
            Some(Ok(text)) => text.clone(),
            _ => self.yours.good.clone(),
        };
        let shipped = &self.yours.shipped;
        if let Err(e) = Settings::read(shipped) {
            self.yours.mistakes = vec![format!("as it ships, {e}")];
            return;
        }
        let settings = match Settings::with_yours(shipped, &yours) {
            Ok((settings, mistakes)) => {
                self.yours.good = yours;
                self.yours.mistakes = mistakes;
                settings
            }
            Err(e) => {
                self.yours.mistakes = vec![e];
                match Settings::with_yours(shipped, &self.yours.good) {
                    Ok((settings, _)) => settings,
                    Err(_) => return,
                }
            }
        };
        let old = std::mem::replace(&mut self.config, settings);
        let now = &self.config;
        let renew = |knob: &mut Knob, param: &Param| {
            knob.renew(param.clone());
            let p = &mut knob.param;
            p.value = p.value.clamp(p.min, p.max);
        };
        let shared = [&now.beat_threshold, &now.patch_fade, &now.auto];
        for (knob, param) in self.shared.iter_mut().zip(shared) {
            renew(knob, param);
        }
        let triggers = self.triggers.iter_mut();
        for ((t, old), now) in triggers.zip(&old.triggers).zip(&now.triggers) {
            if t.on == old.on {
                t.on = now.on;
            }
            for (knob, param) in t.knobs.iter_mut().zip(&now.params) {
                renew(knob, param);
            }
        }
        if old.amount != self.config.amount {
            (0..self.components.len()).for_each(|i| self.lay_out(i));
        }
        self.ideas.start_over();
    }

    /// Works out the sliders of a component again, and everything that has it goes
    /// along.
    pub(super) fn lay_out(&mut self, i: usize) {
        let c = &mut self.components[i];
        let old = std::mem::take(&mut c.params);
        c.lay_out(&self.config.amount);
        let names = |params: &[Param]| params.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        if names(&old) != names(&c.params) {
            // Old states no longer fit.
            self.changes.outgoing.clear();
            self.undo.clear();
            self.redo.clear();
        }
        self.dragging = None;
        let steps = self.undo.iter_mut().chain(&mut self.redo);
        let before = steps.filter_map(|s| match s {
            Step::Patch(moment) => Some(&mut moment.slots),
            Step::Slider(..) => None,
        });
        for slots in before.chain([&mut self.slots]) {
            let same = slots.iter_mut().filter(|s| s.component == c.name);
            same.for_each(|s| s.adopt(c));
        }
        self.ideas.start_over();
    }

    /// Everything that is wrong with your files, and what is odd about the others.
    pub fn mistakes(&self) -> Vec<String> {
        let yours = |name: &str, e: &String| format!("your {name}.toml {e}");
        let settings = self.yours.mistakes.iter().map(|e| yours("settings", e));
        let unknown = self.yours.files.iter().filter_map(|(file, text)| {
            let name = file.strip_prefix("components/")?.strip_suffix(".toml")?;
            let blank = text.as_ref().is_ok_and(|t| t.trim().is_empty());
            let known = self.components.iter().any(|c| c.name == name);
            (!known && !blank).then(|| yours(name, &"is about no component there is".into()))
        });
        let sliders = self.components.iter().flat_map(|c| {
            let mistakes = c.mistakes.iter().map(|e| yours(&c.name, e));
            mistakes.chain(c.useless.clone())
        });
        settings.chain(unknown).chain(sliders).collect()
    }

    /// Says so for a while when there is something new to say about that.
    pub(super) fn report_mistakes(&mut self) {
        let mistakes = self.mistakes();
        if mistakes == self.yours.told {
            return;
        }
        self.message = match mistakes.as_slice() {
            [] => "your files are fine again".into(),
            [one] => one.clone(),
            [first, ..] => format!("{} mistakes: {first}", mistakes.len()),
        };
        self.news_until = Some(Instant::now() + SHOWN);
        self.yours.told = mistakes;
    }

    pub(super) fn spot(&self, i: usize) -> Spot {
        let home = match (self.shared_at(i), self.trigger) {
            (Some(_), _) => Home::Shared,
            (_, Some(t)) => Home::Trigger(t),
            _ => {
                let name = &self.slots[self.selected].component;
                let before = self.slots[..self.selected].iter();
                let nth = before.filter(|s| s.component == *name).count();
                Home::Component(name.clone(), nth)
            }
        };
        let slider = self.knob_at(i).param.name.clone();
        Spot { home, slider }
    }

    /// Sets a slider as it was. Returns how it is now, and what it shows then.
    pub(super) fn swap_slider(&mut self, spot: &Spot, was: &Knob) -> Option<(Box<Knob>, String)> {
        let slot = match &spot.home {
            Home::Component(name, nth) => {
                let all = self.slots.iter().enumerate();
                let mut same = all.filter(|(_, s)| s.component == *name);
                Some(same.nth(*nth)?.0)
            }
            _ => None,
        };
        let knobs = match spot.home {
            Home::Component(..) => &mut self.slots[slot?].knobs,
            Home::Trigger(t) => &mut self.triggers[t].knobs,
            Home::Shared => &mut self.shared[..],
        };
        let knob = knobs.iter_mut().find(|k| k.param.name == spot.slider)?;
        let now = Box::new(knob.clone());
        knob.carry(was);
        let value = knob.named(knob.param.value, names(spot));
        let shown = format!("{}: {value}", knob.param.label);
        if let Some(slot) = slot {
            self.slots[slot].notice_tuning();
        }
        Some((now, shown))
    }

    /// Puts the selected slider at its default. Undo only brings that one back.
    /// Returns whether it can, now or from before.
    fn put_back(&mut self, shipped: bool, undoable: bool) -> bool {
        let spot = self.spot(self.knob);
        let before = self.knob_at(self.knob).clone();
        self.by_hand(self.knob, |k| match shipped {
            true => k.reset_to_shipped(),
            false => k.reset(),
        });
        if undoable || self.knob_at(self.knob).is_set_like(&before) {
            return undoable;
        }
        self.remember_step(Step::Slider(spot, Box::new(before)));
        true
    }

    /// To your default, whatever was pressed before.
    pub(super) fn reset(&mut self) {
        self.put_back(false, false);
    }

    /// To your default, and straight after that to the one that ships, in turn.
    pub(super) fn press_zero(&mut self) {
        let spot = self.spot(self.knob);
        let last = self.zero.take().filter(|z| z.spot == spot);
        // A trigger may have changed the patch in between.
        let last = last.filter(|z| self.knob_at(self.knob).is_at(z.shipped));
        let is_yours = self.knob_at(self.knob).param.is_yours();
        let shipped = is_yours && last.as_ref().is_some_and(|z| !z.shipped);
        let undoable = self.put_back(shipped, last.is_some_and(|z| z.undoable));
        let k = self.knob_at(self.knob);
        let value = k.named(k.param.value, names(&spot));
        let what = match (shipped, is_yours) {
            (true, _) => "as it ships. D keeps that",
            (_, true) => "your default. 0: as it ships",
            _ => "its default",
        };
        self.message = format!("{}: {value}, {what}", k.param.label);
        self.zero = Some(Zero {
            spot,
            shipped,
            undoable,
        });
    }

    /// Makes how the selected slider is set its default from now on, or the same for
    /// all sliders of the component or trigger.
    pub(super) fn keep_defaults(&mut self, all: bool) {
        let chosen = match all {
            true => 0..self.own().len(),
            false => self.knob..self.knob + 1,
        };
        if chosen.is_empty() {
            self.message = "nothing is selected".into();
            return;
        }
        let (mut mine, mut outside) = (Vec::new(), Vec::new());
        for i in chosen {
            let k = self.knob_at(i);
            if !k.is_in_range() {
                outside.push(k.param.label.clone());
            } else if !all || !k.is_at(false) {
                mine.push(self.mine(i));
            }
        }
        let (title, home) = match self.trigger {
            Some(t) => (self.triggers[t].name.to_owned(), None),
            None => match self.slots.get(self.selected) {
                Some(s) => (s.title.clone(), Some(file_about(&s.component))),
                None => (String::new(), None),
            },
        };
        let shared = !all && self.shared_at(self.knob).is_some();
        let file = home.filter(|_| !shared).unwrap_or(SETTINGS.into());
        if let Some(t) = self.trigger.filter(|_| all) {
            let (trigger, was) = (&self.triggers[t], &self.config.triggers[t]);
            if trigger.on != was.on {
                let value = (trigger.on != was.shipped_on).then(|| trigger.on.to_string());
                mine.push(Mine {
                    path: trigger.setting("on"),
                    value,
                    follows: None,
                });
            }
        }
        let (before, names) = (
            self.knob_at(self.knob).clone(),
            names(&self.spot(self.knob)),
        );
        if !mine.is_empty()
            && let Err(e) = self.write_yours(file, &mine)
        {
            self.message = e;
            return;
        }
        let left = outside.join(", ");
        self.message = match mine.len() {
            0 if !all => format!("{left} is outside your range, so not kept"),
            0 if outside.is_empty() => format!("{title} is at its defaults already"),
            0 => format!("not kept, outside your range: {left}"),
            1 if !all => {
                let now = self.knob_at(self.knob);
                let value = |p: &Param| now.named(p.default, names);
                let (new, old) = (value(&now.param), value(&before.param));
                let label = &now.param.label;
                if before.is_at(false) {
                    format!("{label}: {new} is its default already")
                } else if !now.param.is_yours() {
                    format!("{label}: default as it ships again, {new}")
                } else if new == old {
                    format!("{label}: default now follows this too")
                } else {
                    format!("{label}: default now {new}, was {old}")
                }
            }
            n => {
                let s = if n == 1 { "" } else { "s" };
                let but = if left.is_empty() {
                    String::new()
                } else {
                    format!("; outside: {left}")
                };
                format!("{title}: {n} new default{s}{but}")
            }
        };
    }

    /// What your file has to say for a slider to be like this from the start.
    fn mine(&self, i: usize) -> Mine {
        let (k, spot) = (self.knob_at(i), self.spot(i));
        let (value, follows) = k.param.shipped;
        let names = names(&spot);
        let value = (!same(&k.param, k.param.value, value)).then(|| match names {
            _ if names == MODES => (k.param.value > 0.5).to_string(),
            [] => tidy(k.param.value.into()).to_string(),
            _ => format!("\"{}\"", k.named(k.param.value, names)),
        });
        let follows = (!alike(k.links, follows)).then(|| {
            let links = k.setting().follows.into_iter().flatten();
            let links = links.map(|(s, amount)| format!("{} = {}", s.name(), tidy(amount)));
            let links: Vec<String> = links.collect();
            match links.is_empty() {
                true => "{}".into(),
                false => format!("{{ {} }}", links.join(", ")),
            }
        });
        let path = |path: [&str; 2]| path.map(str::to_owned).into();
        let path = match (&spot.home, self.shared_at(i)) {
            (Home::Trigger(t), _) => self.triggers[*t].setting(&spot.slider),
            (_, Some(THRESHOLD)) => path(["sound", "beat_threshold"]),
            (_, Some(FADE_TIME)) => path(["change", "patch_fade"]),
            (_, Some(_)) => path(["change", "auto"]),
            _ => path(["sliders", &spot.slider]),
        };
        Mine {
            path,
            value,
            follows,
        }
    }

    /// Changes only this in one of your files, as that is now.
    fn write_yours(&mut self, file: String, mine: &[Mine]) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("no home folder to save in")?;
        let name = file.rsplit('/').next().unwrap_or_default();
        let old = match store.files.read(&file) {
            Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
            read => read.map_err(|e| format!("can't read your {name}: {e}"))?,
        };
        let new = keep(&old, mine).map_err(|e| format!("not kept: your {name} {e}"))?;
        if new != old {
            let failed = |e| format!("can't write your {name}: {e}");
            store.files.write(&file, &new).map_err(failed)?;
            if new.trim().is_empty() {
                let _ = store.files.remove(&file); // a blank one says the same
            }
        }
        self.take_over(file, Ok(new));
        Ok(())
    }
}

/// The names for the positions of a slider, if it has those.
pub fn names(spot: &Spot) -> &'static [&'static str] {
    match (&spot.home, spot.slider.as_str()) {
        (Home::Shared, "auto") => &MODES,
        (Home::Trigger(_), "does") => &DOES,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::super::patches::{Store, patch_of};
    use super::super::{Kind, Wish};
    use super::*;
    use crate::input::{KeyCode, KeyEvent, Mouse, MouseButton};
    use crate::render::Renderer;
    use crate::storage::Folder;
    use std::fs;
    use std::path::PathBuf;

    /// A rack with a cube and a folder, which is deleted afterwards.
    struct Test(Rack, PathBuf);

    impl Test {
        fn new(name: &str) -> Self {
            let id = std::process::id();
            let folder = std::env::temp_dir().join(format!("terminal-acid-yours-{name}-{id}"));
            let _ = fs::remove_dir_all(&folder);
            let mut r = Rack::fixed();
            r.yours.shipped = include_str!("../fixtures/settings.toml").into();
            r.store = Some(Store::new(Folder(folder.clone())));
            r.apply(&patch_of("cube")).unwrap();
            Self(r, folder)
        }

        fn press(&mut self, keys: &str) {
            for key in keys.chars() {
                let key = KeyEvent::from(match key {
                    '↓' => KeyCode::Down,
                    '←' => KeyCode::Left,
                    '→' => KeyCode::Right,
                    '<' => KeyCode::Backspace,
                    c => KeyCode::Char(c),
                });
                assert!(self.0.play(key) || self.0.key(key), "{key:?}");
            }
        }

        fn write(&mut self, file: &str, text: &str) {
            crate::storage::write(&self.1.join(file), text).unwrap();
            self.0.read_yours();
        }

        fn read(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.1.join(file)).ok()
        }

        fn cube(&self) -> &[Knob] {
            let mut slots = self.0.slots.iter();
            &slots.find(|s| s.component == "cube").unwrap().knobs
        }

        fn size(&self) -> f32 {
            self.cube()[1].param.value
        }

        /// What the bottom line says.
        fn says(&self) -> &str {
            &self.0.message
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.1);
        }
    }

    const CUBE: &str = "components/cube.toml";

    #[test]
    fn what_you_keep_is_the_default_from_then_on() {
        let mut t = Test::new("keep");
        t.press("↓");
        let shipped = t.size();
        t.press("←←D");
        assert_eq!(t.says(), "Size: default now 0.60, was 0.70");
        assert_eq!(t.read(CUBE).unwrap(), "[sliders]\nsize = 0.6\n");
        assert!(t.cube()[1].is_as_it_came() && t.cube()[1].param.is_yours());
        t.press("D");
        assert_eq!(t.says(), "Size: 0.60 is its default already");
        // The next start has it too, and so does one that is added.
        let mut next = Test::new("keep-next");
        fs::remove_dir_all(&next.1).ok();
        next.1 = t.1.clone();
        next.0.store = Some(Store::new(Folder(t.1.clone())));
        next.0.read_yours();
        assert_eq!(next.size(), 0.6);
        assert_eq!(next.0.make("cube").unwrap().knobs[1].param.value, 0.6);
        next.1 = PathBuf::from("/nonexistent/terminal-acid"); // t deletes it
        // What it follows is kept as well, and only if that is different.
        t.press("VD");
        let text = t.read(CUBE).unwrap();
        assert_eq!(text, "[sliders]\nsize = { value = 0.6, follows = {} }\n");
        // Forgetting it again: back to the one that ships, and keep that.
        t.press("00D");
        assert_eq!(t.size(), shipped);
        assert_eq!(t.says(), "Size: default as it ships again, 0.70");
        assert!(t.read(CUBE).is_none() && !t.cube()[1].param.is_yours());
    }

    #[test]
    fn zero_takes_turns_and_can_be_undone_by_itself() {
        let mut t = Test::new("zero");
        t.write(CUBE, "sliders.size = 0.5");
        t.press("↓→→");
        let mine = t.size();
        t.press("0");
        assert_eq!(t.size(), 0.5);
        assert_eq!(t.says(), "Size: 0.50, your default. 0: as it ships");
        t.press("<");
        assert_eq!(t.size(), 0.7);
        assert!(t.says().starts_with("Size: 0.70, as it ships"));
        t.press("0");
        assert_eq!(t.size(), 0.5);
        // All of that is one step, and only about this slider.
        t.press("↓→");
        let other = t.cube()[2].param.value;
        t.press("u");
        assert_eq!((t.size(), t.cube()[2].param.value), (mine, other));
        assert_eq!(t.says(), "Size: 0.60 again; 0 more");
        t.press("U");
        assert_eq!(t.size(), 0.5);
        // With anything in between, it goes to your default first.
        t.press("u");
        t.0.select_knob(1);
        t.press("0→0");
        assert_eq!(t.size(), 0.5);
        // So it does if the patch has changed by itself.
        t.press("0");
        t.0.slots[0].knobs[1].param.value = 0.5;
        let cube = t.0.slots.iter().position(|s| s.component == "cube");
        t.0.slots[cube.unwrap()].knobs[1].param.value = 1.5;
        t.press("0");
        assert_eq!(t.size(), 0.5);
    }

    #[test]
    fn a_right_click_only_goes_to_your_default() {
        let mut t = Test::new("click");
        t.write(CUBE, "sliders.size = 0.5");
        t.press("↓→");
        let rows = t.0.draw(60);
        let row = rows.iter().position(|r| r.contains("Size •")).unwrap() as u16;
        for _ in 0..2 {
            t.0.mouse(Mouse::Down(MouseButton::Right), 20, row, 60);
            assert_eq!(t.size(), 0.5);
        }
        t.press("u");
        assert!((t.size() - 0.55).abs() < 1e-5);
    }

    #[test]
    fn undo_finds_a_slider_after_other_patches() {
        let mut t = Test::new("patches");
        t.press("↓→→");
        let mine = t.size();
        t.press("0");
        t.0.change_to_text(&patch_of("orb"), None).unwrap();
        t.press("u");
        assert_eq!(t.size(), 0.7);
        t.press("u");
        assert_eq!(t.size(), mine);
        t.press("UU");
        assert!(t.0.slots.iter().any(|s| s.on && s.component == "orb"));
        // Saying no goes back to another patch, and not to a slider.
        t.press("u");
        t.0.select_knob(1);
        t.press("→0x");
        assert!(t.0.undo.iter().any(|s| s.patch().is_none()));
        assert!(t.0.wish == Some(Wish::Surprise), "{:?}", t.0.wish);
    }

    #[test]
    fn edits_show_up_at_once_but_leave_what_you_moved() {
        let mut t = Test::new("edits");
        t.press("↓→");
        t.0.remember();
        let (size, undos) = (t.size(), t.0.undo.len());
        let text = "[sliders]\nsize = 0.3\nglow = { value = 0.2, range = [0, 1] }\n";
        t.write(CUBE, text);
        let glow = |t: &Test| {
            let p = &t
                .cube()
                .iter()
                .find(|k| k.param.name == "glow")
                .unwrap()
                .param;
            (p.value, p.max)
        };
        assert_eq!((t.size(), glow(&t)), (size, (0.2, 1.0)));
        assert_eq!(t.0.undo.len(), undos);
        // Something that isn't TOML changes nothing, and is mentioned.
        t.write(CUBE, "[sliders]\nsize = = 1");
        assert_eq!(glow(&t), (0.2, 1.0));
        t.0.report_mistakes();
        assert!(
            t.says().starts_with("your cube.toml line 2: "),
            "{}",
            t.says()
        );
        assert!(t.0.news().is_some());
        t.press("D");
        assert!(t.says().starts_with("not kept: your cube.toml line 2"));
        assert_eq!(t.read(CUBE).unwrap(), "[sliders]\nsize = = 1");
        t.write(CUBE, text);
        t.0.report_mistakes();
        assert_eq!(t.says(), "your files are fine again");
        // An editor may take the file away for a moment.
        fs::remove_file(t.1.join(CUBE)).unwrap();
        t.0.read_yours();
        assert_eq!(glow(&t).0, 0.2);
        t.0.read_yours();
        let usual = glow(&t);
        assert!(usual.0 != 0.2 && usual.1 == 2.0);
        t.write("components/cub.toml", "");
        assert!(t.0.mistakes().is_empty());
        t.write("components/cub.toml", "sliders.size = 1");
        assert_eq!(
            t.0.mistakes(),
            ["your cub.toml is about no component there is"]
        );
    }

    #[test]
    fn your_range_is_the_limit_for_what_you_keep() {
        let mut t = Test::new("range");
        t.write(CUBE, "sliders.size = { range = [0.1, 0.5] } # calm\n");
        assert_eq!(t.size(), 0.5);
        let patch = patch_of("cube size=1.5");
        t.0.apply(&patch).unwrap();
        t.press("↓D");
        assert_eq!(t.says(), "Size is outside your range, so not kept");
        t.press("R");
        assert_eq!(t.says(), "not kept, outside your range: Size");
        t.press("←D");
        assert!(t.read(CUBE).unwrap().contains("# calm"));
        t.press("↓→R");
        assert!(t.says().starts_with("Cube: 1 new default"), "{}", t.says());
        let text = t.read(CUBE).unwrap();
        assert!(text.contains("range = [0.1, 0.5]") && text.contains("# calm"));
    }

    #[test]
    fn settings_can_be_kept_and_edited_too() {
        let mut t = Test::new("settings");
        // The sliders under every component, and a trigger with its switch.
        let own = t.0.own().len();
        t.0.select_knob(own + FADE_TIME);
        t.press("→D");
        assert_eq!(t.says(), "Patch fade: default now 3.25, was 3.00");
        t.press("0");
        t.0.select_trigger(Some(1));
        t.press("→ R");
        assert_eq!(t.says(), "Hit: 2 new defaults");
        let text = t.read("settings.toml").unwrap();
        let want = "[change]\npatch_fade = 3.25\n\n[triggers.hit]\ndoes = \"swap\"\non = false\n";
        assert_eq!(text, want);
        t.press("00");
        assert_eq!(t.says(), "Does: mutate, as it ships. D keeps that");
        t.press("u");
        assert_eq!(t.0.triggers[1].knobs[0].param.value, 2.0);
        assert!(!t.0.triggers[1].on && t.0.mistakes().is_empty());
        // What you have moved stays, and the rest goes along.
        t.press("↓→");
        let text = "triggers.hit.rest = 30\nchange = { patch_fade = 1, auto = false }\n\
                    connect.first = 0.3\nevery_component.amount = 0.8\n";
        t.write("settings.toml", text);
        let hit = &t.0.triggers[1];
        assert!(hit.on && hit.knobs[1].param.value == 11.0);
        assert_eq!(t.0.patch_fade(), 1.0);
        assert!(t.0.auto_status() == "auto off" && t.0.config.connect.first == 0.3);
        assert_eq!(t.cube()[0].param.value, 0.8);
        // The file of a component goes before that.
        t.write(CUBE, "sliders.amount = 0.5");
        assert_eq!(t.cube()[0].param.value, 0.5);
        t.write("settings.toml", "[change\n");
        assert_eq!(t.0.patch_fade(), 1.0);
        assert!(t.0.mistakes()[0].starts_with("your settings.toml line 1: "));
    }

    #[test]
    fn a_strength_is_kept_as_an_amount() {
        let mut t = Test::new("strength");
        t.press("↓VC");
        t.press("v");
        let link = t.cube()[1].link(Kind::Heard).unwrap();
        t.press("D");
        let now = &t.cube()[1];
        assert!(now.is_as_it_came() && now.link(Kind::Heard).unwrap().signal == link.signal);
        let text = t.read(CUBE).unwrap();
        // A fifth of the way from 0.1 to 2, as strong as the one before.
        assert!(text.contains("follows = { bass = 0.38 }"), "{text}");
    }

    #[test]
    fn a_component_that_ships_can_have_its_own_amount() {
        let mut renderer = Renderer::new(16, 16).unwrap();
        let mut t = Test::new("amount");
        let cube =
            t.0.components
                .iter()
                .position(|c| c.name == "cube")
                .unwrap();
        let spec = t.0.components[cube].spec.clone();
        t.0.components[cube].set_spec(format!("{spec}\namount = 0.4\nfresh = {{ label = \"New\", range = [0, 1], step = 0.1, value = 0 }}\n"));
        t.0.compile(&mut renderer);
        assert_eq!(t.0.error(), None);
        assert_eq!(t.cube()[0].param.value, 0.4);
        assert_eq!(t.0.mistakes(), ["cube.toml: the shader never uses fresh"]);
        t.0.components[cube].set_spec(format!("{spec}\namount = 4\n"));
        t.0.compile(&mut renderer);
        assert!(t.0.error().unwrap().starts_with("cube.toml line "));
    }

    #[test]
    fn a_start_of_your_own() {
        let mut t = Test::new("start");
        t.write("settings.toml", "start.patch = \"orb\"");
        t.0.slots.clear();
        t.0.start(None).unwrap();
        let on = |t: &Test| {
            let on = t.0.slots.iter().filter(|s| s.on);
            on.map(|s| s.component.clone()).collect::<Vec<_>>()
        };
        assert_eq!(on(&t), ["orb"]);
        t.write("settings.toml", "start.patch = \"gone\"");
        t.0.start(None).unwrap();
        let missed = "your settings.toml wants to start with gone, which isn't there";
        assert!(on(&t).len() == 3 && t.0.mistakes() == [missed]);
        t.0.slots.clear();
        t.0.start(Some("cube")).unwrap();
        assert!(on(&t).contains(&"cube".to_owned()));
    }
}
