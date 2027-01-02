//! What is on the screen besides the picture, and what every key does about it.
//! Nothing here touches the terminal, so that all of it can be tested.

use crate::help::{self, Panel};
use crate::input::{KeyCode, KeyEvent};
use crate::rack::{Rack, WIDTH};
use crate::settings::Settings;
use crate::timeline::Look;

/// The least that is left for the picture beside the controls.
const LEAST: u16 = 20;
const NEEDS_KITTY: &str = "the timeline needs Kitty graphics";

/// The size of the terminal, without the status line.
#[derive(Clone, Copy)]
pub struct Room {
    pub cols: u16,
    pub rows: u16,
    /// Whether it shows real pixels.
    pub kitty: bool,
}

/// What a key asks for that isn't about the rack or the view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Nothing,
    Quit,
    /// You have just heard a drop.
    Mark,
    SwitchInput,
    Louder,
    Quieter,
}

#[derive(Default)]
pub struct View {
    /// Whether the controls are showing.
    open: bool,
    /// Whether they will again after the gallery, which hides them.
    reopen: bool,
    /// Whether the picture has the whole screen, and what was showing before.
    full: bool,
    open_before: bool,
    help: bool,
    help_before: bool,
    timeline: Option<Look>,
    timeline_before: Option<Look>,
}

impl View {
    /// What to begin with. Leaving full screen then brings the controls.
    pub fn new(config: &Settings, room: Room) -> Self {
        let mut view = Self::default();
        if config.start_open {
            view.switch_controls(room);
        }
        if config.full_screen {
            view.switch_full(room);
        }
        view
    }

    pub fn controls(&self) -> bool {
        self.open
    }

    pub fn full(&self) -> bool {
        self.full
    }

    /// Columns taken by the controls.
    pub fn sidebar(&self) -> u16 {
        if self.open { WIDTH } else { 0 }
    }

    /// What the timeline shows, if you can see it. The help goes before it, as both are at
    /// the top.
    pub fn timeline(&self, rack: &Rack, room: Room) -> Option<Look> {
        let free = room.kitty && !self.help && !rack.in_gallery();
        self.timeline.filter(|_| free)
    }

    /// Whether every key is part of a name.
    pub fn typing(&self, rack: &Rack) -> bool {
        self.open && rack.typing()
    }

    /// The list of keys, if it is showing. The gallery has keys of its own, in the
    /// status line.
    pub fn help(&self, rack: &Rack, room: Room) -> Option<Panel> {
        (self.help && !rack.in_gallery()).then(|| self.lay_out_help(room).0)
    }

    fn lay_out_help(&self, room: Room) -> (Panel, bool) {
        help::layout(room.rows, room.cols.saturating_sub(self.sidebar()).max(1))
    }

    /// `marking` is whether you are marking drops. The order matters: the first
    /// that wants a key gets it.
    pub fn key(&mut self, key: KeyEvent, rack: &mut Rack, room: Room, marking: bool) -> Action {
        let typing = self.typing(rack);
        match key.code {
            KeyCode::Char('c') if key.modifiers.control => {
                return Action::Quit;
            }
            // These two even in the gallery, but not while typing a name.
            KeyCode::F(11) if !typing => self.switch_full(room),
            KeyCode::Char('d') if marking && !typing => return Action::Mark,
            _ if rack.gallery_key(key) => {}
            // Before anything else, or typing a "q" would quit.
            _ if typing => {
                rack.key(key);
            }
            _ if rack.play(key) => {}
            KeyCode::Char('a' | 's' | 'l') if !self.open => {
                self.switch_controls(room);
                if self.open {
                    rack.key(key);
                }
            }
            KeyCode::Esc if self.open && rack.choosing() => {
                rack.key(key);
            }
            KeyCode::Char('?') => {
                self.help = !self.help;
                // If there isn't space for both, the last one asked for stays.
                if self.help && self.open && !self.lay_out_help(room).1 {
                    self.switch_controls(room);
                }
            }
            KeyCode::Esc if self.help => self.help = false,
            KeyCode::Char('e') => self.switch_controls(room),
            KeyCode::Char('t') if !room.kitty => rack.tell(NEEDS_KITTY),
            KeyCode::Char('t') => {
                // If the help is over it, this brings it out.
                let hidden = std::mem::take(&mut self.help);
                self.timeline = match self.timeline {
                    Some(look) if hidden => Some(look),
                    None => Some(Look::Waveform),
                    Some(Look::Waveform) => Some(Look::Spectrogram),
                    Some(Look::Spectrogram) => None,
                };
            }
            KeyCode::Esc if self.open => self.switch_controls(room),
            _ if self.open && rack.key(key) => {}
            KeyCode::Esc if self.timeline.is_some() => self.timeline = None,
            KeyCode::Esc if self.full => {
                self.full = false;
                self.help = self.help_before;
                self.timeline = self.timeline_before;
                if self.open_before {
                    self.switch_controls(room);
                }
            }
            KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,
            KeyCode::Char('i') => return Action::SwitchInput,
            KeyCode::Char('+' | '=') => return Action::Louder,
            KeyCode::Char('-') => return Action::Quieter,
            _ => {}
        }
        Action::Nothing
    }

    /// Call it once a frame, after the keys.
    pub fn settle(&mut self, rack: &mut Rack, room: Room) {
        if !self.open {
            rack.controls_closed();
        }
        // The gallery hides the controls, as its patches aren't in them.
        if rack.in_gallery() && self.open {
            self.open = false;
            self.reopen = true;
        } else if !rack.in_gallery() && std::mem::take(&mut self.reopen) && !self.open {
            self.switch_controls(room);
        }
        self.help &= !self.open || self.lay_out_help(room).1;
        // The terminal turned out not to show any pictures.
        if self.timeline.is_some() && !room.kitty {
            self.timeline = None;
            rack.tell(NEEDS_KITTY);
        }
    }

    /// The terminal has another size.
    pub fn resized(&mut self, room: Room) {
        self.open &= has_room(room);
    }

    fn switch_controls(&mut self, room: Room) {
        self.open = !self.open && has_room(room);
    }

    fn switch_full(&mut self, room: Room) {
        self.full = !self.full;
        if self.full {
            self.help_before = std::mem::take(&mut self.help);
            self.timeline_before = std::mem::take(&mut self.timeline);
            self.open_before = std::mem::take(&mut self.open) || std::mem::take(&mut self.reopen);
        } else {
            self.help |= self.help_before;
            self.timeline = self.timeline.or(self.timeline_before);
            // In the gallery, `settle` hides them again until that is over.
            if self.open_before && !self.open {
                self.switch_controls(room);
            }
        }
    }
}

/// The controls need space for themselves and a picture worth looking at.
fn has_room(room: Room) -> bool {
    room.cols >= WIDTH + LEAST
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::KeyModifiers;

    const WIDE: Room = Room {
        cols: 200,
        rows: 60,
        kitty: true,
    };
    /// Enough for the controls or the help, but not for both.
    const EITHER: Room = Room {
        cols: 90,
        rows: 30,
        kitty: true,
    };
    const NARROW: Room = Room {
        cols: 40,
        rows: 30,
        kitty: true,
    };
    const ESC: KeyCode = KeyCode::Esc;
    const F11: KeyCode = KeyCode::F(11);

    struct Test {
        view: View,
        rack: Rack,
        room: Room,
        marking: bool,
    }

    impl Test {
        fn new(room: Room) -> Self {
            let mut rack = Rack::fixed();
            rack.start(Some("cube,twist")).unwrap();
            Self {
                view: View::default(),
                rack,
                room,
                marking: false,
            }
        }

        /// A key, and then a frame.
        fn event(&mut self, key: KeyEvent) -> Action {
            let action = self.view.key(key, &mut self.rack, self.room, self.marking);
            self.view.settle(&mut self.rack, self.room);
            action
        }

        fn press(&mut self, code: KeyCode) -> Action {
            self.event(code.into())
        }

        /// Keys that are all for the rack or the view.
        fn keys(&mut self, keys: &str) {
            for c in keys.chars() {
                assert_eq!(self.press(KeyCode::Char(c)), Action::Nothing, "{c}");
            }
        }

        /// Whether the controls, the help and the full screen are on.
        fn on(&self) -> (bool, bool, bool) {
            let help = self.view.help(&self.rack, self.room).is_some();
            (self.view.open, help, self.view.full)
        }
    }

    #[test]
    fn letters_go_into_a_name() {
        let mut t = Test::new(WIDE);
        t.marking = true;
        t.keys("s");
        assert!(t.view.typing(&t.rack));
        let before = t.rack.draw(60).concat();
        // All of these do something else at other times.
        t.keys("qdie?+-gmAbu");
        assert_eq!(t.press(F11), Action::Nothing);
        assert!(t.view.typing(&t.rack) && t.on() == (true, false, false));
        let after = t.rack.draw(60).concat();
        assert!(!before.contains("qdie?+-gmAbu") && after.contains("qdie?+-gmAbu"));
        let stop = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(t.event(stop), Action::Quit);
        // And then they do that again.
        t.press(ESC);
        assert!(!t.view.typing(&t.rack) && t.view.open);
        assert_eq!(t.press(KeyCode::Char('d')), Action::Mark);
        assert_eq!(t.press(KeyCode::Char('q')), Action::Quit);
    }

    #[test]
    fn escape_closes_one_thing_at_a_time() {
        let mut t = Test::new(WIDE);
        t.keys("e?");
        t.press(F11);
        t.keys("?l");
        assert!(t.rack.choosing() && t.on() == (true, true, true));
        t.press(ESC);
        assert!(!t.rack.choosing() && t.on() == (true, true, true));
        for left in [
            (true, false, true),
            (false, false, true),
            (true, true, false), // as it was before the full screen
            (true, false, false),
            (false, false, false),
        ] {
            assert_eq!(t.press(ESC), Action::Nothing);
            assert_eq!(t.on(), left);
        }
        assert_eq!(t.press(ESC), Action::Quit);
    }

    #[test]
    fn full_screen_comes_back_to_what_was_there() {
        for (keys, before) in [
            ("", (false, false, false)),
            ("e", (true, false, false)),
            ("?", (false, true, false)),
            ("e?", (true, true, false)),
        ] {
            for back in [F11, ESC] {
                let mut t = Test::new(WIDE);
                t.keys(keys);
                assert_eq!(t.on(), before);
                t.press(F11);
                assert_eq!(t.on(), (false, false, true));
                t.press(back);
                assert_eq!(t.on(), before, "{keys} {back:?}");
            }
        }
        // What was opened in the meantime stays.
        let mut t = Test::new(WIDE);
        t.press(F11);
        t.keys("e?");
        assert_eq!(t.on(), (true, true, true));
        t.press(F11);
        assert_eq!(t.on(), (true, true, false));
    }

    #[test]
    fn the_gallery_hides_the_rest() {
        let mut t = Test::new(WIDE);
        t.keys("e?");
        t.rack.show_gallery(&["cube", "orb"]);
        t.view.settle(&mut t.rack, t.room);
        assert_eq!(t.on(), (false, false, false));
        // It has keys of its own, but these still work.
        t.keys("e?ag ");
        for (key, action) in [
            ('q', Action::Quit),
            ('i', Action::SwitchInput),
            ('+', Action::Louder),
            ('-', Action::Quieter),
        ] {
            assert_eq!(t.press(KeyCode::Char(key)), action);
        }
        assert!(t.rack.in_gallery() && t.on() == (false, false, false));
        t.press(ESC);
        assert!(!t.rack.in_gallery() && t.on() == (true, true, false));
    }

    #[test]
    fn full_screen_and_the_gallery_go_together() {
        // Whichever began first, and whichever ends first.
        for (gallery_first, full_last) in
            [(true, true), (true, false), (false, true), (false, false)]
        {
            let mut t = Test::new(WIDE);
            t.keys("e");
            if !gallery_first {
                t.press(F11);
            }
            t.rack.show_gallery(&["cube", "orb"]);
            t.view.settle(&mut t.rack, t.room);
            if gallery_first {
                t.press(F11);
            }
            assert_eq!(t.on(), (false, false, true));
            let ends = if full_last { [ESC, F11] } else { [F11, ESC] };
            t.press(ends[0]);
            assert!(!t.view.open && t.view.full == full_last);
            t.press(ends[1]);
            assert!(!t.rack.in_gallery());
            assert_eq!(t.on(), (true, false, false), "{gallery_first} {full_last}");
        }
    }

    #[test]
    fn the_last_one_asked_for_stays() {
        let mut t = Test::new(EITHER);
        t.keys("e");
        assert_eq!(t.on(), (true, false, false));
        t.keys("?");
        assert_eq!(t.on(), (false, true, false));
        t.keys("e");
        assert_eq!(t.on(), (true, false, false));
    }

    #[test]
    fn the_controls_need_room() {
        let mut t = Test::new(NARROW);
        t.keys("eas");
        assert!(!t.rack.choosing() && t.on() == (false, false, false));
        t.room = WIDE;
        t.keys("s");
        assert!(t.view.typing(&t.rack));
        // Nobody can see the name any more, so keys are keys again.
        t.view.resized(NARROW);
        t.view.settle(&mut t.rack, NARROW);
        assert!(!t.rack.choosing() && t.view.sidebar() == 0);
        assert_eq!(t.press(KeyCode::Char('q')), Action::Quit);
    }

    #[test]
    fn keys_for_building_open_the_controls() {
        for key in ["a", "s", "l"] {
            let mut t = Test::new(WIDE);
            t.keys(key);
            assert!(t.view.open && t.rack.choosing(), "{key}");
            assert_eq!(t.view.sidebar(), WIDTH);
        }
        // The others for building do nothing while they are closed.
        let mut t = Test::new(WIDE);
        let before = t.rack.draw(60);
        t.keys("[]k.,<>cCvV0rd");
        t.press(KeyCode::Right);
        t.press(KeyCode::Delete);
        assert!(t.rack.draw(60) == before && t.on() == (false, false, false));
    }

    #[test]
    fn t_goes_through_the_looks_of_the_timeline() {
        let mut t = Test::new(WIDE);
        for look in [Some(Look::Waveform), Some(Look::Spectrogram), None] {
            t.keys("t");
            assert_eq!(t.view.timeline(&t.rack, t.room), look);
        }
        // With the help over nothing, it starts with the first.
        t.keys("?t");
        assert_eq!(t.view.timeline, Some(Look::Waveform));
        // What you open in full screen stays.
        t.press(F11);
        t.keys("tt");
        t.press(F11);
        assert_eq!(t.view.timeline, Some(Look::Spectrogram));
    }

    #[test]
    fn the_timeline_gives_way_to_the_rest() {
        for (keys, look) in [("t", Look::Waveform), ("tt", Look::Spectrogram)] {
            let mut t = Test::new(WIDE);
            let shows = |t: &Test| {
                let shown = t.view.timeline(&t.rack, t.room);
                assert!(shown.is_none_or(|l| l == look));
                shown.is_some()
            };
            t.keys(keys);
            assert!(shows(&t));
            t.keys("e");
            assert!(shows(&t) && t.view.open);
            // The help is in the same place. `t` brings back the timeline.
            t.keys("?");
            assert!(!shows(&t));
            t.keys("?");
            assert!(shows(&t));
            t.keys("?t");
            assert!(shows(&t) && t.on() == (true, false, false));
            t.rack.show_gallery(&["cube", "orb"]);
            t.keys("t");
            assert!(!shows(&t));
            t.press(ESC);
            assert!(shows(&t));
            for back in [F11, ESC] {
                t.press(F11);
                assert!(!shows(&t));
                t.press(back);
                assert!(shows(&t));
            }
            // Escape closes it last, and only then quits.
            t.press(ESC);
            assert!(shows(&t) && !t.view.open);
            assert_eq!(t.press(ESC), Action::Nothing);
            assert!(!shows(&t));
            assert_eq!(t.press(ESC), Action::Quit);
        }
    }

    #[test]
    fn the_timeline_needs_kitty_graphics() {
        for keys in ["t", "tt"] {
            let mut t = Test::new(WIDE);
            t.keys(keys);
            t.room.kitty = false; // nobody read the pictures
            t.view.settle(&mut t.rack, t.room);
            assert!(t.view.timeline.is_none() && t.rack.news() == Some(NEEDS_KITTY));
        }
        let mut t = Test::new(Room {
            kitty: false,
            ..WIDE
        });
        t.keys("t");
        assert!(t.view.timeline.is_none() && t.rack.news() == Some(NEEDS_KITTY));
    }

    #[test]
    fn d_marks_a_drop_only_when_marking() {
        for marking in [false, true] {
            let mut t = Test::new(WIDE);
            t.marking = marking;
            let action = if marking {
                Action::Mark
            } else {
                Action::Nothing
            };
            assert_eq!(t.press(KeyCode::Char('d')), action);
            t.keys("l"); // with a list open too
            assert_eq!(t.press(KeyCode::Char('d')), action);
            t.press(ESC);
            t.rack.show_gallery(&["cube", "orb"]);
            assert_eq!(t.press(KeyCode::Char('d')), action);
            assert!(t.rack.in_gallery());
        }
    }
}
