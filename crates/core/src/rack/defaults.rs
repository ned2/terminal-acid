//! Your own defaults: reads your files again whenever they change, and the keys that
//! go back to a default or make a new one.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::mem::take;
use std::time::{Duration, Instant};

use super::evolve::Step;
use super::{Component, Knob, Rack};
use crate::audio::Source;
use crate::patch::tidy;
use crate::settings::{Name, SHIPPED, Settings};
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

/// Where a slider of a component is, whatever happens to the rack.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    component: String,
    /// Which one of those with this name, as there can be several.
    nth: usize,
    slider: String,
}

/// What a key was about.
#[derive(Clone, PartialEq, Debug)]
pub enum Target {
    Slider(Spot),
    Setting(Name),
}

/// What `0` did last.
pub struct Zero {
    pub target: Target,
    /// Whether it is as it ships now, or at your default.
    pub shipped: bool,
    /// Whether undo knows how it was before.
    pub undoable: bool,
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

    /// What your file has to say for it to be like this from the start.
    fn mine(&self) -> Mine {
        let (p, (value, follows)) = (&self.param, self.param.shipped);
        let value = (!same(p, p.value, value)).then(|| tidy(p.value.into()).to_string());
        let follows = (!alike(self.links, follows)).then(|| {
            let links = self.setting().follows.into_iter().flatten();
            let links = links.map(|(s, amount)| format!("{} = {}", s.name(), tidy(amount)));
            let links: Vec<String> = links.collect();
            match links.is_empty() {
                true => "{}".into(),
                false => format!("{{ {} }}", links.join(", ")),
            }
        });
        Mine {
            path: vec!["sliders".into(), p.name.clone()],
            value,
            follows,
        }
    }

    /// Whether your range has room for how it is set.
    fn is_in_range(&self) -> bool {
        let p = &self.param;
        let fits = |strength: f32| strength.abs() < 1.0 + 1e-4;
        (p.min..=p.max).contains(&p.value) && self.links.iter().flatten().all(|l| fits(l.depth))
    }
}

/// Whether these are the same value for a slider, but for rounding.
pub fn same(p: &Param, a: f32, b: f32) -> bool {
    (a - b).abs() <= p.step * 0.01
}

/// What has come of making something your default.
pub fn kept(label: &str, was_it: bool, is_yours: bool, new: &str, old: &str) -> String {
    if was_it {
        format!("{label}: {new} is its default already")
    } else if !is_yours {
        format!("{label}: default as it ships again, {new}")
    } else if new == old {
        format!("{label}: default now follows this too")
    } else {
        format!("{label}: default now {new}, was {old}")
    }
}

/// The same for several at once, without those that were outside your range.
pub fn kept_all(title: &str, count: usize, outside: &str) -> String {
    match (count, outside) {
        (0, "") => format!("{title}: at its defaults already"),
        (0, _) => format!("not kept, outside your range: {outside}"),
        (1, "") => format!("{title}: 1 new default"),
        (_, "") => format!("{title}: {count} new defaults"),
        _ => format!("{title}: {count} kept; outside: {outside}"),
    }
}

/// What `0` has gone to.
pub fn went_to(shipped: bool, is_yours: bool) -> &'static str {
    match (shipped, is_yours) {
        (true, _) => "as it ships. D keeps that",
        (_, true) => "your default. 0: as it ships",
        _ => "its default",
    }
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
        self.config.keep_changes(&old);
        // While it runs, only you can switch the microphone on, and not a file.
        let input = &mut self.config[Name::Input];
        let is_mic = |p: &Param| Source::ALL[p.value as usize] == Source::Mic;
        if self.checked.is_some() && is_mic(input) && !is_mic(&old[Name::Input]) {
            input.value = old[Name::Input].value;
        }
        if old.listed != self.config.listed {
            self.follow_lists(&old);
        }
        if old[Name::Amount] != self.config[Name::Amount] {
            (0..self.components.len()).for_each(|i| self.lay_out(i));
        }
        self.ideas.start_over();
    }

    /// What is new on the lists joins the rack, also where undo goes back to. What is
    /// no longer on them stays while it plays.
    fn follow_lists(&mut self, old: &Settings) {
        let new = |name: &String| !old.listed.iter().flatten().any(|n| n == name);
        let new: Vec<String> = self.in_order().into_iter().filter(new).collect();
        // Before the start there is nothing to join yet.
        if !self.slots.is_empty() {
            let (mut undo, mut redo) = (take(&mut self.undo), take(&mut self.redo));
            for step in undo.iter_mut().chain(&mut redo) {
                if let Step::Patch(moment) = step {
                    let selected = moment.slots.get(moment.selected).map(|s| s.id);
                    self.list_in(&mut moment.slots, &new);
                    let at = moment.slots.iter().position(|s| Some(s.id) == selected);
                    moment.selected = at.unwrap_or(0);
                }
            }
            (self.undo, self.redo) = (undo, redo);
            let selected = self.slots.get(self.selected).map(|s| s.id);
            let mut slots = take(&mut self.slots);
            self.list_in(&mut slots, &new);
            self.slots = slots;
            self.slots.iter_mut().for_each(|s| s.guest = s.on);
            let at = self.slots.iter().position(|s| Some(s.id) == selected);
            self.selected = at.unwrap_or(0);
        }
        self.select_shown();
    }

    /// Works out the sliders of a component again, and everything that has it goes
    /// along.
    pub(super) fn lay_out(&mut self, i: usize) {
        let c = &mut self.components[i];
        let old = std::mem::take(&mut c.params);
        c.lay_out(&self.config[Name::Amount]);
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
            Step::Slider(..) | Step::Settings(_) => None,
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
        let lists = [("sources", true), ("operators", false)];
        let lists = lists.into_iter().flat_map(|(list, is_source)| {
            let names = self.config.listed[usize::from(!is_source)].iter();
            names.filter_map(move |name| {
                let c = self.components.iter().find(|c| c.name == *name);
                let what = match c {
                    None => format!("no component is called {name}"),
                    Some(c) if c.is_source && !is_source => format!("{name} is a source"),
                    Some(c) if !c.is_source && is_source => format!("{name} is an operator"),
                    Some(_) => return None,
                };
                Some(yours("settings", &format!("rack.{list}: {what}")))
            })
        });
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
        settings
            .chain(lists)
            .chain(unknown)
            .chain(sliders)
            .collect()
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

    /// Where the selected slider is.
    fn spot(&self) -> Option<Spot> {
        let component = &self.slots.get(self.selected)?.component;
        let before = self.slots[..self.selected].iter();
        Some(Spot {
            component: component.clone(),
            nth: before.filter(|s| s.component == *component).count(),
            slider: self.chosen()?.param.name.clone(),
        })
    }

    /// Sets a slider as it was. Returns how it is now, and what it shows then.
    pub(super) fn swap_slider(&mut self, spot: &Spot, was: &Knob) -> Option<(Box<Knob>, String)> {
        let slots = self.slots.iter_mut();
        let mut same = slots.filter(|s| s.component == spot.component);
        let slot = same.nth(spot.nth)?;
        let mut knobs = slot.knobs.iter_mut();
        let knob = knobs.find(|k| k.param.name == spot.slider)?;
        let now = Box::new(knob.clone());
        knob.carry(was);
        let shown = format!(
            "{}: {}",
            knob.param.label,
            knob.param.shows(was.param.value)
        );
        slot.notice_tuning();
        Some((now, shown))
    }

    /// Puts the selected slider at its default. Undo only brings that one back.
    /// Returns whether it can, now or from before.
    fn put_back(&mut self, shipped: bool, undoable: bool) -> bool {
        let (Some(spot), Some(before)) = (self.spot(), self.chosen().cloned()) else {
            return false;
        };
        let same = self.by_hand(self.knob, |k| {
            match shipped {
                true => k.reset_to_shipped(),
                false => k.reset(),
            }
            k.is_set_like(&before)
        });
        if undoable || same {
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
        let Some(target) = self.spot().map(Target::Slider) else {
            return;
        };
        let last = self.zero.take().filter(|z| z.target == target);
        // A trigger may have changed the patch in between.
        let is_at = |shipped| self.chosen().is_some_and(|k| k.is_at(shipped));
        let last = last.filter(|z| is_at(z.shipped));
        let is_yours = self.chosen().is_some_and(|k| k.param.is_yours());
        let shipped = is_yours && last.as_ref().is_some_and(|z| !z.shipped);
        let undoable = self.put_back(shipped, last.is_some_and(|z| z.undoable));
        if let Some(Param { label, .. }) = self.chosen().map(|k| &k.param) {
            let value = self.own()[self.knob].param.shows_now();
            self.message = format!("{label}: {value}, {}", went_to(shipped, is_yours));
        }
        self.zero = Some(Zero {
            target,
            shipped,
            undoable,
        });
    }

    /// Makes how the selected slider is set its default from now on, or the same for
    /// all sliders of the component.
    pub(super) fn keep_defaults(&mut self, all: bool) {
        let Some(slot) = self.slots.get(self.selected) else {
            return;
        };
        let (mut mine, mut outside) = (Vec::new(), Vec::new());
        for (i, k) in slot.knobs.iter().enumerate() {
            if !all && i != self.knob {
                continue;
            }
            if !k.is_in_range() {
                outside.push(k.param.label.clone());
            } else if !all || !k.is_at(false) {
                mine.push(k.mine());
            }
        }
        let (title, file) = (slot.title.clone(), file_about(&slot.component));
        let before = slot.knobs[self.knob].clone();
        if !mine.is_empty()
            && let Err(e) = self.write_yours(file, &mine)
        {
            self.message = e;
            return;
        }
        let outside = outside.join(", ");
        self.message = if all {
            kept_all(&title, mine.len(), &outside)
        } else if !outside.is_empty() {
            format!("{outside} is outside your range, so not kept")
        } else {
            let now = &self.own()[self.knob].param;
            let old = now.shows(before.param.default);
            let new = now.shows(now.default);
            kept(&now.label, before.is_at(false), now.is_yours(), &new, &old)
        };
    }

    /// The same for settings.
    pub(super) fn write_settings(&mut self, mine: &[Mine]) -> Result<(), String> {
        self.write_yours(SETTINGS.into(), mine)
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

#[cfg(test)]
pub mod tests {
    use super::super::patches::{Store, patch_of};
    use super::super::{Kind, Wish};
    use super::*;
    use crate::input::{KeyCode, KeyEvent, Mouse, MouseButton};
    use crate::render::Renderer;
    use crate::storage::Folder;
    use std::fs;
    use std::path::PathBuf;

    /// A rack with a cube and a folder, which is deleted afterwards.
    pub struct Test(pub Rack, pub PathBuf);

    impl Test {
        pub fn new(name: &str) -> Self {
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

        pub fn write(&mut self, file: &str, text: &str) {
            crate::storage::write(&self.1.join(file), text).unwrap();
            self.0.read_yours();
        }

        pub fn read(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.1.join(file)).ok()
        }

        pub fn cube(&self) -> &[Knob] {
            let mut slots = self.0.slots.iter();
            &slots.find(|s| s.component == "cube").unwrap().knobs
        }

        fn size(&self) -> f32 {
            self.cube()[1].param.value
        }

        /// What the bottom line says.
        pub fn says(&self) -> &str {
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
