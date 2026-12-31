//! Auto mode: changes the patch by itself, as if `g` or `v` had been pressed. The
//! music picks the moment: a drop, or a beat that is strong enough. The longer it
//! has been, the less strong that has to be.

use super::ideas::Wish;
use super::{AUTO, AUTO_PACE, Rack};
use crate::audio::Levels;

/// The positions of the slider for the mode, and the one for the pace.
pub const MODES: [&str; 3] = ["off", "surprise", "vary"];
pub const PACES: [&str; 4] = ["drops", "calm", "medium", "busy"];
/// For each pace, the seconds until an ordinary beat is enough.
const SETTLES: [f32; 4] = [f32::INFINITY, 110.0, 50.0, 14.0];
/// How strong a beat has to be right after a change, which none is, and in the
/// end. An ordinary one is 0.5.
const BAR: (f32, f32) = (1.15, 0.45);
/// A drop this soon after a change is the beat that caused it.
const SAME_BEAT: f32 = 0.3;

#[derive(Default)]
pub struct Auto {
    /// Seconds since the patch last changed in any way.
    passed: f32,
    mode: usize,
}

impl Auto {
    pub fn restart(&mut self) {
        self.passed = 0.0;
    }
}

impl Rack {
    fn setting(&self, shared: usize) -> usize {
        self.shared[shared].param.value.round() as usize
    }

    fn auto_wish(&self) -> Option<Wish> {
        [None, Some(Wish::Surprise), Some(Wish::Vary)][self.setting(AUTO)]
    }

    /// Goes to the next mode.
    pub(super) fn switch_auto(&mut self) {
        let next = (self.setting(AUTO) + 1) % MODES.len();
        self.shared[AUTO].param.set(next as f32);
        self.message = format!("auto {}", MODES[next]);
    }

    /// Nothing changes under your hands.
    fn auto_paused(&self) -> bool {
        self.choosing() || self.dragging.is_some()
    }

    /// How strong a beat has to be to change the patch now.
    fn bar(&self) -> f32 {
        let settled = self.auto.passed / SETTLES[self.setting(AUTO_PACE)];
        BAR.0 + (BAR.1 - BAR.0) * settled.min(1.0)
    }

    /// Asks for a change if this is the moment. Call it just before `grant`, so
    /// that the change comes on the beat and not after it.
    pub fn run_auto(&mut self, levels: &Levels, dt: f32) {
        let mode = self.setting(AUTO);
        if std::mem::replace(&mut self.auto.mode, mode) != mode {
            self.auto.restart();
        }
        let Some(wish) = self.auto_wish() else { return };
        if self.auto_paused() || self.in_gallery() || self.wish.is_some() {
            return;
        }
        self.auto.passed += dt;
        let dropped = levels.drop == 1.0 && self.auto.passed > SAME_BEAT;
        // Without an idea at hand, the change would come too late.
        if (dropped || levels.strike >= self.bar()) && self.has_idea(wish) {
            self.auto.restart(); // even if nothing comes of it
            self.ask(wish);
            self.changes.on_beat = true;
        }
    }

    /// For the status line.
    pub fn auto_status(&self) -> String {
        let paused = self.auto_wish().is_some() && self.auto_paused();
        let paused = if paused { " paused" } else { "" };
        format!("auto {}{paused}", MODES[self.setting(AUTO)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    const DT: f32 = 0.1;

    fn rack() -> Rack {
        let mut r = Rack::new();
        r.compile(&mut Renderer::new(16, 16).unwrap());
        r.fill("cube,twist").unwrap();
        r.grant();
        while !(r.has_idea(Wish::Surprise) && r.has_idea(Wish::Vary)) {
            std::thread::sleep(std::time::Duration::from_millis(1));
            r.grant();
        }
        r
    }

    fn press(r: &mut Rack, c: char) {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(r.play(key) || r.key(key));
    }

    fn beat(strike: f32) -> Levels {
        Levels {
            strike,
            ..Levels::default()
        }
    }

    /// Plays beats of one strength, two a second, until something is asked for.
    /// Returns when that was.
    fn wait(r: &mut Rack, strike: f32) -> Option<f32> {
        r.auto.restart();
        for i in 1..=1500 {
            let now = i % 5 == 0;
            r.run_auto(&beat(if now { strike } else { 0.0 }), DT);
            if let Some(wish) = r.wish.take() {
                assert!(now && r.changes.on_beat && Some(wish) == r.auto_wish());
                return Some(i as f32 * DT);
            }
        }
        None
    }

    fn drop_now(r: &mut Rack) -> bool {
        let mut levels = beat(1.0);
        levels.drop = 1.0;
        r.run_auto(&levels, DT);
        r.wish.take().is_some()
    }

    #[test]
    fn harder_hits_change_it_sooner() {
        let mut r = rack();
        assert_eq!(r.auto_status(), "auto surprise");
        for (pace, ordinary) in [(1, 90.0..110.0), (2, 40.0..50.0), (3, 11.0..14.5)] {
            r.shared[AUTO_PACE].param.set(pace as f32);
            let found = [1.0, 0.8, 0.5].map(|s| wait(&mut r, s).unwrap());
            assert!(found[0] < found[1] && found[1] < found[2], "{found:?}");
            assert!(found[0] > 1.5 && ordinary.contains(&found[2]), "{found:?}");
            // Weak ones never do, and nor does silence.
            assert_eq!((wait(&mut r, 0.3), wait(&mut r, 0.0)), (None, None));
        }
        r.shared[AUTO_PACE].param.set(0.0);
        assert_eq!(wait(&mut r, 1.0), None);
        assert!(drop_now(&mut r));
        press(&mut r, 'A');
        r.shared[AUTO_PACE].param.set(3.0);
        assert!(wait(&mut r, 0.5).is_some()); // vary
        press(&mut r, 'A');
        assert_eq!(
            (r.auto_status().as_str(), wait(&mut r, 1.0)),
            ("auto off", None)
        );
        assert!(!drop_now(&mut r));
    }

    #[test]
    fn a_drop_changes_it_once_and_at_once() {
        let mut r = rack();
        r.run_auto(&beat(0.0), DT);
        r.auto.passed = 1.0;
        let before = r.to_text();
        let mut levels = beat(1.0);
        levels.drop = 1.0;
        r.run_auto(&levels, DT);
        r.grant();
        assert_ne!(r.to_text(), before); // in the same frame
        // The same beat, a moment later.
        assert!(!drop_now(&mut r));
    }

    #[test]
    fn leaves_you_time_to_work() {
        let mut r = rack();
        r.run_auto(&beat(0.0), DT);
        r.auto.passed = 100.0;
        assert!(r.bar() < 0.5);
        r.slots[0].knobs[1].param.set(1.5); // starts again
        r.grant();
        assert!(r.bar() > 1.0);
        press(&mut r, 'a'); // the menu stops it
        assert!(!drop_now(&mut r) && wait(&mut r, 1.0).is_none());
        assert!(r.auto_status().ends_with("paused"));
        r.close_menu();
        assert!(wait(&mut r, 1.0).is_some());
    }
}
