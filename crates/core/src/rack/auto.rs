//! Auto mode: changes the patch by itself, as if `g` or `m` had been pressed.
//! Triggers pick the moment. They only ever change the patch: what the sliders
//! follow is the signals, which don't care how the triggers are set. Only the break
//! is for both, so that there is one answer to what a drop is.

use super::Rack;
use super::ideas::Wish;
use crate::audio::Levels;
use crate::log::{What, Why};
use crate::settings::{Name, SWITCH};

/// Each with its name and what it listens for. If several fire at once, the first one
/// wins.
pub const TRIGGERS: [(&str, &str); 3] = [
    ("Drop", "the bass comes back"),
    ("Hit", "one of the hardest beats lately"),
    ("Beat", "any beat, after a while"),
];
const DROP: usize = 0;
const HIT: usize = 1;

/// Beats softer than this don't count, such as hi-hats. 0.5 is ordinary.
const ORDINARY: f32 = 0.4;
/// A drop often shows a moment after the beat that it came with. If that beat
/// has changed the patch already, the drop takes over for this many seconds.
const TAKEOVER: f32 = 0.35;
/// Nobody can judge what they see sooner than this many seconds.
const GLANCE: f32 = 0.5;
/// Seconds that it shows which of them has fired.
const SHOWN: f32 = 1.5;

pub struct Auto {
    /// Seconds since the patch last changed in any way.
    passed: f32,
    /// Seconds left to wait after you have changed something.
    hold: f32,
    /// The last trigger to fire, if nothing else has changed the patch since.
    last: Option<usize>,
    /// Whether a change that is noticed now is its doing. Only until the end of the
    /// frame.
    pub(super) expected: bool,
    /// What has happened since somebody last asked.
    events: Vec<What>,
}

impl Auto {
    pub fn new() -> Self {
        Self {
            passed: 0.0,
            hold: 0.0,
            last: None,
            expected: false,
            events: Vec::new(),
        }
    }

    /// The patch has changed. If it was you, they all wait for `hold` seconds.
    pub fn changed(&mut self, hold: f32) {
        self.passed = 0.0;
        if !std::mem::take(&mut self.expected) {
            self.hold = hold;
            self.last = None;
            self.events.push(What::You);
        }
    }
}

impl Rack {
    fn auto_on(&self) -> bool {
        self.config.is_on(Name::Auto)
    }

    pub(super) fn switch_auto(&mut self) {
        self.switch(Name::Auto);
        self.message = format!("auto {}", SWITCH[usize::from(self.auto_on())]);
    }

    fn is_trigger_on(&self, i: usize) -> bool {
        self.config.is_on(Name::TRIGGERS[i][0])
    }

    /// What a trigger asks for.
    fn wants(&self, i: usize) -> Wish {
        Wish::ALL[self.config[Name::TRIGGERS[i][1]].value as usize]
    }

    /// How long the bass has to be away for a drop.
    pub fn drop_break(&self) -> f32 {
        self.config[Name::Break].value
    }

    /// Nothing changes under your hands.
    fn auto_paused(&self) -> bool {
        self.choosing() || self.dragging.is_some()
    }

    /// Whether anything could ask for this, so that it's worth having ready.
    pub(super) fn is_useful(&self, wish: Wish) -> bool {
        matches!(wish, Wish::Surprise | Wish::Mutate) || self.auto_on() && self.does_any(wish)
    }

    /// Whether there is a trigger for this that is on.
    fn does_any(&self, wish: Wish) -> bool {
        (0..TRIGGERS.len()).any(|i| self.is_trigger_on(i) && self.wants(i) == wish)
    }

    /// Whether a trigger hears what it listens for.
    fn hears(&self, i: usize, levels: &Levels) -> bool {
        match i {
            DROP => levels.drop == 1.0,
            HIT => levels.hard,
            _ => levels.strike >= ORDINARY,
        }
    }

    /// Seconds until a trigger may fire again.
    fn resting(&self, i: usize) -> f32 {
        let rest = match self.auto.last {
            // It takes over from the others at once, but not from itself.
            Some(DROP) if i == DROP => TAKEOVER,
            _ if i == DROP => 0.0,
            _ => self.config[Name::TRIGGERS[i][2]].value,
        };
        self.auto.hold.max(rest - self.auto.passed)
    }

    /// Asks for a change if this is the moment. Call it just before `grant`, so
    /// that the change comes on the beat and not after it.
    pub fn run_auto(&mut self, levels: &Levels, dt: f32) {
        let paused = self.auto_paused() || self.in_gallery();
        if !paused {
            // What you have just done comes before any trigger.
            self.notice_changes();
            self.auto.passed += dt;
            self.auto.hold -= dt;
        }
        // Before any of them fires, as then the others have to rest.
        let held: Vec<_> = (0..TRIGGERS.len()).map(|i| self.held_back(i)).collect();
        let mut late = self.wish.is_some();
        for (i, held) in held.into_iter().enumerate() {
            if !self.hears(i, levels) {
                continue;
            }
            let wish = self.wants(i);
            let why = match held {
                _ if paused => Some(Why::Paused),
                None if late => Some(Why::Late),
                // Without an idea at hand, the change would come too late.
                None if !self.has_idea(wish) => Some(Why::NoIdea),
                why => why,
            };
            late |= matches!(why, None | Some(Why::NoIdea));
            self.auto.events.push(match why {
                Some(why) => What::Passed(i, why),
                None => What::Fired(i, wish),
            });
            if why.is_none() {
                self.fire(i, wish);
            }
        }
    }

    /// Why a trigger may not fire now, whatever the others do.
    fn held_back(&self, i: usize) -> Option<Why> {
        let left = self.resting(i);
        if !self.auto_on() {
            Some(Why::AutoOff)
        } else if !self.is_trigger_on(i) {
            Some(Why::Off)
        } else if left <= 0.0 {
            None
        } else if self.auto.hold >= left {
            Some(Why::You(left))
        } else {
            Some(Why::Resting(left))
        }
    }

    fn fire(&mut self, i: usize, wish: Wish) {
        let takes_over = i == DROP && self.auto.last.is_some() && self.auto.passed < TAKEOVER;
        self.ask(wish);
        self.changes.on_beat = true;
        self.changes.takes_over = takes_over;
        self.auto.passed = 0.0;
        self.auto.last = Some(i);
        self.auto.expected = true;
    }

    /// What the triggers heard and did, and when you changed the patch, since the last
    /// time.
    pub fn take_events(&mut self) -> Vec<What> {
        std::mem::take(&mut self.auto.events)
    }

    /// Whether a trigger changed the patch so recently that what you do now is
    /// about the one before.
    pub(super) fn has_just_changed(&self) -> bool {
        self.auto.last.is_some() && self.auto.passed < GLANCE
    }

    /// Changes the patch as a trigger would.
    #[cfg(test)]
    pub(super) fn auto_changes_to(&mut self, component: &str) {
        self.notice_changes();
        self.auto.expected = true;
        self.change_to_text(&super::patches::patch_of(component), None)
            .unwrap();
        self.notice_changes();
        self.auto.expected = false;
        self.auto.last = Some(HIT);
    }

    /// Whether a trigger has just changed the patch.
    pub(super) fn just_fired(&self, i: usize) -> bool {
        self.auto.last == Some(i) && self.auto.passed < SHOWN
    }

    /// What a trigger is waiting for.
    pub(super) fn trigger_status(&self, i: usize) -> String {
        let left = self.resting(i);
        if !self.is_trigger_on(i) {
            "off: space switches it on".into()
        } else if !self.auto_on() {
            "auto mode is off: A switches it on".into()
        } else if self.just_fired(i) {
            "changed the patch".into()
        } else if self.auto.hold > 0.0 && self.auto.hold >= left {
            format!("waits for you to finish: {:.0} s", left.ceil())
        } else if left > 0.0 {
            format!("resting: {:.0} s", left.ceil())
        } else if self.wants(i) == Wish::Preset && !self.has_idea(Wish::Preset) {
            "no other patch saved yet".into()
        } else {
            format!("ready for {}", ["a drop", "a hard beat", "any beat"][i])
        }
    }

    /// For the status line.
    pub fn auto_status(&self) -> String {
        let fired = (0..TRIGGERS.len()).find(|i| self.just_fired(*i));
        match fired {
            _ if !self.auto_on() => "auto off".into(),
            // Presets don't need any ideas.
            _ if self.ideas.stopped && !self.does_any(Wish::Preset) => "auto stopped".into(),
            _ if self.auto_paused() => "auto paused".into(),
            Some(i) => format!("auto {}!", TRIGGERS[i].0.to_lowercase()),
            None => "auto on".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{KeyCode, KeyEvent, KeyModifiers};
    use crate::rack::patches::Store;
    use crate::rack::patches::{patch_of, to_text};
    use crate::render::Renderer;

    const DT: f32 = 0.05;
    const BEAT: usize = 2;

    /// With ideas ready, and done waiting for you.
    fn rack() -> Rack {
        let mut r = Rack::fixed();
        r.compile(&mut Renderer::new(16, 16).unwrap());
        r.fill("cube,twist").unwrap();
        ready(&mut r);
        r.auto.hold = 0.0;
        r
    }

    fn ready(r: &mut Rack) {
        let begun = std::time::Instant::now();
        r.grant();
        while !(r.has_idea(Wish::Surprise) && r.has_idea(Wish::Mutate)) {
            assert!(begun.elapsed().as_secs() < 60, "{}", r.message);
            std::thread::sleep(std::time::Duration::from_millis(1));
            r.grant();
        }
    }

    fn press(r: &mut Rack, c: char) {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(r.play(key) || r.key(key));
    }

    fn beat(strike: f32) -> Levels {
        Levels {
            strike,
            hard: strike >= 0.8,
            ..Levels::default()
        }
    }

    fn a_drop() -> Levels {
        Levels {
            drop: 1.0,
            ..beat(1.0)
        }
    }

    /// Plays beats of one strength, two a second, until a trigger fires. Returns
    /// when that was, which one, and what it asked for.
    fn wait(r: &mut Rack, strike: f32) -> Option<(f32, usize, Wish)> {
        r.auto.passed = 0.0;
        for i in 1..=2600 {
            let now = i % 10 == 0;
            r.run_auto(&beat(if now { strike } else { 0.0 }), DT);
            if let Some(wish) = r.wish.take() {
                assert!(now && r.changes.on_beat);
                return Some((i as f32 * DT, r.auto.last.unwrap(), wish));
            }
        }
        None
    }

    fn near(found: Option<(f32, usize, Wish)>, time: f32, trigger: usize, wish: Wish) {
        let (at, which, what) = found.unwrap();
        assert!((at - time).abs() < 0.6, "{at} for {time}");
        assert_eq!((which, what), (trigger, wish));
    }

    #[test]
    fn each_trigger_fires_on_its_own() {
        let mut r = rack();
        assert_eq!(r.auto_status(), "auto on");
        near(wait(&mut r, 0.9), 10.0, HIT, Wish::Mutate);
        assert_eq!(r.auto_status(), "auto hit!");
        near(wait(&mut r, 0.5), 45.0, BEAT, Wish::Surprise);
        assert_eq!((wait(&mut r, 0.2), wait(&mut r, 0.0)), (None, None));
        // Their sliders.
        r.config[Name::HitDoes].set(0.0);
        r.config[Name::HitRest].set(3.0);
        near(wait(&mut r, 0.9), 3.0, HIT, Wish::Surprise);
        // Switched off, the others still work.
        r.switch(Name::HitOn);
        near(wait(&mut r, 1.0), 45.0, BEAT, Wish::Surprise);
        r.switch(Name::BeatOn);
        assert_eq!(wait(&mut r, 1.0), None);
        r.run_auto(&a_drop(), DT);
        assert!(r.wish.take().is_some() && r.auto.last == Some(DROP));
        press(&mut r, 'A');
        assert_eq!(r.auto_status(), "auto off");
        r.auto.passed = 100.0;
        r.run_auto(&a_drop(), DT);
        assert!(r.wish.is_none());
    }

    #[test]
    fn says_why_nothing_changed() {
        let mut r = rack();
        let hear = |r: &mut Rack, levels| {
            r.take_events();
            r.run_auto(&levels, DT);
            r.wish = None;
            r.auto.expected = false;
            r.take_events()
        };
        r.auto.passed = 20.0;
        assert_eq!(hear(&mut r, beat(0.0)), []);
        let events = hear(&mut r, a_drop());
        assert_eq!(events[0], What::Fired(DROP, Wish::Surprise));
        assert_eq!(events[1], What::Passed(HIT, Why::Late));
        assert!(matches!(events[2], What::Passed(BEAT, Why::Resting(_))));
        let why = |events: Vec<What>| match events[..] {
            [What::Passed(HIT, why), What::Passed(BEAT, _)] => why,
            _ => panic!("{events:?}"),
        };
        assert!(matches!(why(hear(&mut r, beat(1.0))), Why::Resting(left) if left > 9.0));
        r.auto.passed = 20.0;
        r.config[Name::HitDoes].set(4.0); // no patches are saved
        assert_eq!(why(hear(&mut r, beat(1.0))), Why::NoIdea);
        r.switch(Name::HitOn);
        assert_eq!(why(hear(&mut r, beat(1.0))), Why::Off);
        r.dragging = Some(1);
        assert_eq!(why(hear(&mut r, beat(1.0))), Why::Paused);
        r.dragging = None;
        r.switch_auto();
        assert_eq!(why(hear(&mut r, beat(1.0))), Why::AutoOff);
        r.switch_auto();
        r.switch(Name::HitOn);
        r.slots[0].knobs[1].param.set(1.5);
        let events = hear(&mut r, a_drop());
        assert_eq!(events[0], What::You);
        assert!(matches!(events[1], What::Passed(DROP, Why::You(_))));
    }

    #[test]
    fn a_drop_takes_over_from_the_beat_it_came_with() {
        let mut r = rack();
        let before = r.to_text();
        r.auto.passed = 20.0;
        r.run_auto(&beat(0.9), DT);
        r.grant();
        let mutated = r.to_text();
        assert_ne!(mutated, before); // in the same frame
        r.update(&Levels::default(), 0.0, DT);
        r.run_auto(&beat(1.0), DT);
        assert!(r.wish.is_none());
        r.grant();
        r.run_auto(&a_drop(), DT);
        r.grant();
        assert_ne!(r.to_text(), mutated);
        // It hits just as hard, and is undone together with the first.
        assert!(r.blend().last().unwrap().ghost);
        assert_eq!((r.undo.len(), r.auto.last), (1, Some(DROP)));
        // The same drop, a moment later.
        r.grant();
        r.run_auto(&a_drop(), DT);
        assert!(r.wish.is_none());
        r.go_back();
        assert_eq!(r.to_text(), before);
    }

    #[test]
    fn swaps_and_tweaks_are_ready_when_a_trigger_wants_them() {
        let mut r = rack();
        assert!(!r.has_idea(Wish::Swap) && !r.is_useful(Wish::Tweak));
        for (i, wish) in [(2.0, Wish::Swap), (3.0, Wish::Tweak)] {
            r.config[Name::HitDoes].set(i);
            let begun = std::time::Instant::now();
            while !r.has_idea(wish) {
                assert!(begun.elapsed().as_secs() < 30, "no {wish:?}");
                std::thread::sleep(std::time::Duration::from_millis(1));
                r.grant();
            }
            let before = r.to_text();
            r.auto.hold = 0.0;
            r.auto.passed = 20.0;
            r.run_auto(&beat(1.0), DT);
            assert_eq!(r.wish, Some(wish));
            r.grant();
            assert_ne!(r.to_text(), before);
        }
        r.switch(Name::HitOn);
        assert!(!r.is_useful(Wish::Tweak));
    }

    /// A folder with these patches, which is deleted afterwards.
    struct Saved(std::path::PathBuf);

    impl Saved {
        fn new(r: &mut Rack, test: &str, patches: &[(&str, &str)]) -> Self {
            let id = std::process::id();
            let folder = std::env::temp_dir().join(format!("terminal-acid-{test}-{id}"));
            let store = Store::new(crate::storage::Folder(folder.clone()));
            for (name, text) in patches {
                // With every slider, as they are when you save them.
                let (slots, _) = r.read_patch(&patch_of(text)).unwrap();
                let text = to_text(slots.iter().filter(|s| s.listed));
                store.files.write(&store.patch(name), &text).unwrap();
            }
            r.store = Some(store);
            r.config[Name::DropDoes].set(4.0);
            assert_eq!(r.wants(DROP), Wish::Preset);
            Self(folder)
        }
    }

    impl Drop for Saved {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn drops(r: &mut Rack) {
        r.auto.hold = 0.0;
        r.auto.passed = 100.0;
        r.run_auto(&a_drop(), DT);
        r.grant();
    }

    fn playing(r: &Rack) -> Vec<&str> {
        let on = r.slots.iter().filter(|s| s.on);
        on.map(|s| s.component.as_str()).collect()
    }

    #[test]
    fn a_drop_can_bring_in_what_you_saved() {
        let mut r = rack();
        let before = r.to_text();
        let _saved = Saved::new(
            &mut r,
            "presets",
            &[
                ("one", "orb size=0.3, tile"),
                ("two", "terrain"),
                ("three", "matrix"),
                ("dark", "cube out"),
            ],
        );
        let store = r.store.as_ref().unwrap();
        let broken = store.patch("broken");
        store.files.write(&broken, "what is this").unwrap();
        drops(&mut r);
        assert!(r.auto_status() == "auto drop!" && r.blend().last().unwrap().ghost);
        assert!(!r.changed && r.auto.hold <= 0.0);
        let mut seen = vec![r.patch.clone().unwrap()];
        r.go_back();
        assert_eq!(r.to_text(), before);
        r.go_forward();
        for _ in 0..30 {
            drops(&mut r);
            let want = match r.patch.as_deref().unwrap() {
                "one" => vec!["orb", "tile"],
                "two" => vec!["terrain"],
                _ => vec!["matrix"],
            };
            assert_eq!(playing(&r), want);
            seen.push(r.patch.clone().unwrap());
        }
        // Never the same again, and each comes round before the others do again.
        assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
        for name in ["one", "two", "three"] {
            let times = seen.iter().filter(|s| *s == name).count();
            assert!((8..=13).contains(&times), "{name} {times}");
        }
        // It doesn't need the thread that tries out ideas.
        r.ideas.stopped = true;
        let last = r.patch.clone();
        drops(&mut r);
        assert!(r.patch != last && r.auto_status() == "auto drop!");
    }

    #[test]
    fn presets_leave_alone_what_is_locked() {
        let mut r = rack();
        let _saved = Saved::new(&mut r, "locked", &[("one", "orb locked, cube size=0.5")]);
        r.slots[1].locked = true; // twist
        r.slots[1].knobs[1].param.set(0.3);
        let mine = to_text([&r.slots[1]]);
        ready(&mut r);
        drops(&mut r);
        assert_eq!(playing(&r), ["orb", "cube", "twist"]);
        let locked: Vec<_> = r.slots.iter().filter(|s| s.locked).collect();
        assert!(locked.len() == 1 && to_text([locked[0]]) == mine);
    }

    #[test]
    fn without_other_patches_there_is_nothing_to_bring_in() {
        let mut r = rack();
        let _saved = Saved::new(&mut r, "none", &[]);
        let before = r.to_text();
        drops(&mut r);
        assert!(r.to_text() == before && r.trigger_status(DROP).contains("no other patch"));
        // The only one there is, as it was saved.
        r.save("only").unwrap();
        drops(&mut r);
        assert!(r.to_text() == before && !r.just_fired(DROP));
        r.slots[0].knobs[1].param.set(2.3);
        r.grant();
        drops(&mut r);
        assert!(r.just_fired(DROP) && !r.changed);
        for slot in before.split("[[component]]") {
            assert!(r.to_text().contains(slot), "{slot}");
        }
    }

    #[test]
    fn a_preset_is_not_replaced_without_asking() {
        let mut r = rack();
        let _saved = Saved::new(&mut r, "asks", &[("one", "orb")]);
        let now = |r: &Rack| {
            let store = r.store.as_ref().unwrap();
            store.files.read(&store.patch("one")).unwrap()
        };
        let before = now(&r);
        drops(&mut r);
        let orb = r.slots.iter_mut().find(|s| s.on).unwrap();
        orb.knobs[1].param.set(0.3);
        press(&mut r, 's');
        let enter = KeyEvent::from(KeyCode::Enter);
        r.key(enter);
        assert!(r.message.contains("already exists") && now(&r) == before);
        r.key(enter);
        assert!(!r.choosing() && now(&r) != before);
        // From now on it is yours to change.
        press(&mut r, 's');
        r.key(enter);
        assert!(!r.choosing());
    }

    #[test]
    fn leaves_you_time_to_work() {
        let mut r = rack();
        r.auto.passed = 100.0;
        r.slots[0].knobs[1].param.set(1.5);
        ready(&mut r);
        for _ in 0..(4.8 / DT) as usize {
            r.run_auto(&a_drop(), DT);
            assert!(r.wish.is_none());
        }
        assert!(r.trigger_status(DROP).contains("you"));
        press(&mut r, 'a'); // the menu stops it
        (0..100).for_each(|_| r.run_auto(&a_drop(), DT));
        assert!(r.wish.is_none() && r.auto_status() == "auto paused");
        r.close_menu();
        (0..10).for_each(|_| r.run_auto(&a_drop(), DT));
        assert!(r.wish.is_some());
        // Its own changes don't count as yours.
        r.grant();
        r.grant();
        assert!(r.auto.hold <= 0.0);
    }

    #[test]
    fn your_change_wins_on_the_same_frame() {
        for levels in [a_drop(), beat(1.0)] {
            let mut r = rack();
            r.auto.passed = 100.0;
            r.slots[0].knobs[1].param.set(1.5);
            let mine = r.to_text();
            r.run_auto(&levels, DT);
            r.grant();
            assert!(r.wish.is_none() && r.to_text() == mine);
            assert!(r.auto.hold > 4.0);
        }
    }

    #[test]
    fn your_change_right_after_its_own_is_still_yours() {
        let mut r = rack();
        r.auto.passed = 100.0;
        r.run_auto(&beat(1.0), DT);
        r.grant();
        assert!(r.auto.last == Some(HIT) && r.auto.hold <= 0.0);
        r.slots[0].knobs[1].param.set(2.3);
        ready(&mut r);
        let mine = r.to_text();
        r.run_auto(&a_drop(), DT);
        r.grant();
        assert!(r.auto.hold > 4.0 && r.to_text() == mine);
    }

    #[test]
    fn your_change_is_yours_even_if_its_own_changed_nothing() {
        let mut r = rack();
        let same = r.slots.clone();
        r.replace_ideas(Wish::Mutate, &same);
        r.auto.passed = 100.0;
        let before = r.to_text();
        r.run_auto(&beat(1.0), DT);
        r.grant();
        assert!(r.auto.last == Some(HIT) && r.to_text() == before);
        r.slots[0].knobs[1].param.set(2.3);
        ready(&mut r);
        let mine = r.to_text();
        r.run_auto(&a_drop(), DT);
        r.grant();
        assert!(r.auto.hold > 4.0 && r.to_text() == mine);
    }

    #[test]
    fn closing_the_controls_lets_go_of_a_slider() {
        let mut r = rack();
        r.dragging = Some(1);
        assert_eq!(r.auto_status(), "auto paused");
        r.controls_closed();
        assert_eq!(r.auto_status(), "auto on");
        // So does a shader with other sliders.
        r.dragging = Some(1);
        r.components[0].source.push_str("// changed\n");
        r.compile(&mut Renderer::new(16, 16).unwrap());
        assert!(r.dragging.is_none());
    }
}
