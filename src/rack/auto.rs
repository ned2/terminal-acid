//! Auto mode: changes the patch by itself every so often, as if `g` or `v` had
//! been pressed.

use super::ideas::Wish;
use super::{AUTO, AUTO_EVERY, AUTO_TIMING, Rack};
use crate::audio::Levels;

/// The positions of the slider for the mode, and the one for the timing.
pub const MODES: [&str; 3] = ["off", "surprise", "vary"];
pub const TIMINGS: [&str; 2] = ["beat", "fixed"];
/// Seconds to wait for a beat, or quiet music would never change.
const PATIENCE: f32 = 10.0;

#[derive(Default)]
pub struct Auto {
    /// Seconds since the patch last changed in any way.
    passed: f32,
    mode: usize,
    beats: f32,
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

    /// Counts down, and asks for a change when it is time.
    pub(super) fn run_auto(&mut self, levels: &Levels, dt: f32) {
        let beat = levels.beats > self.auto.beats;
        self.auto.beats = levels.beats;
        let mode = self.setting(AUTO);
        if std::mem::replace(&mut self.auto.mode, mode) != mode {
            self.auto.restart();
        }
        let Some(wish) = self.auto_wish() else { return };
        if self.auto_paused() || self.wish.is_some() {
            return;
        }
        self.auto.passed += dt;
        let late = self.auto.passed - self.shared[AUTO_EVERY].param.value;
        let waits = TIMINGS[self.setting(AUTO_TIMING)] == "beat";
        // Without an idea at hand, the change would come after the beat.
        let on_beat = waits && beat && self.has_idea(wish);
        if late >= 0.0 && (on_beat || !waits || late >= PATIENCE) {
            self.auto.restart(); // even if nothing comes of it
            self.ask(wish);
            self.changes.on_beat = on_beat;
        }
    }

    /// For the status line.
    pub fn auto_status(&self) -> String {
        let left = self.shared[AUTO_EVERY].param.value - self.auto.passed;
        let when = match self.auto_wish() {
            None => String::new(),
            Some(_) if self.auto_paused() => " paused".into(),
            Some(_) if self.wish.is_some() => " now".into(),
            Some(_) if left <= 0.0 => " on beat".into(),
            Some(_) => format!(" {:.0}s", left.ceil()),
        };
        format!("auto {}{when}", MODES[self.setting(AUTO)])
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

    /// Runs until something is asked for, and says when that was.
    fn wait(r: &mut Rack, beats: impl Fn(f32) -> f32) -> Option<(f32, Wish)> {
        for i in 1..=400 {
            let time = i as f32 * DT;
            let levels = Levels {
                bass: 0.0,
                mid: 0.0,
                treble: 0.0,
                beat: 0.0,
                beats: beats(time),
            };
            r.run_auto(&levels, DT);
            if let Some(wish) = r.wish.take() {
                return Some((time, wish));
            }
        }
        None
    }

    fn near(found: Option<(f32, Wish)>, time: f32, wish: Wish) {
        let (at, what) = found.unwrap();
        assert!((at - time).abs() < 0.25 && what == wish, "{at}");
    }

    #[test]
    fn changes_on_the_first_beat_after_the_time() {
        let mut r = rack();
        assert_eq!(r.auto_status(), "auto off");
        assert!(wait(&mut r, |t| t).is_none());
        r.auto.beats = 0.0;
        press(&mut r, 'A');
        // A beat every three seconds.
        near(wait(&mut r, |t| (t / 3.0).floor()), 21.0, Wish::Surprise);
        assert!(r.changes.on_beat);
        // It doesn't wait for ever.
        r.auto.beats = 0.0;
        near(wait(&mut r, |_| 0.0), 30.0, Wish::Surprise);
        assert!(!r.changes.on_beat);
        press(&mut r, 'A');
        r.shared[AUTO_TIMING].param.set(1.0);
        r.shared[AUTO_EVERY].param.set(5.0);
        near(wait(&mut r, |_| 0.0), 5.0, Wish::Vary);
        press(&mut r, 'A');
        assert_eq!(r.auto_status(), "auto off");
    }

    #[test]
    fn leaves_you_time_to_work() {
        let mut r = rack();
        press(&mut r, 'A');
        r.shared[AUTO_TIMING].param.set(1.0);
        let quiet = Levels {
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            beat: 0.0,
            beats: 0.0,
        };
        let run = |r: &mut Rack, seconds: f32| {
            for _ in 0..(seconds / DT) as usize {
                r.run_auto(&quiet, DT);
            }
        };
        run(&mut r, 15.05);
        assert_eq!(r.auto_status(), "auto surprise 5s");
        r.slots[0].knobs[1].param.set(1.5); // starts again
        r.grant();
        assert_eq!(r.auto_status(), "auto surprise 20s");
        press(&mut r, 'a'); // the menu stops it
        run(&mut r, 100.0);
        assert!(r.wish.is_none() && r.auto_status().ends_with("paused"));
        r.close_menu();
        run(&mut r, 20.5);
        assert!(r.wish.is_some());
    }
}
