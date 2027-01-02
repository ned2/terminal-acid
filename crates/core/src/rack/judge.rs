//! Saying no to a patch while it plays, which also gets rid of it. The gallery
//! has its own way, as there is always another picture there.

use std::time::{Duration, Instant};

use super::evolve::Step;
use super::ideas::Wish;
use super::patches::{Answer, to_text};
use super::{Rack, Slot};

pub const SHOWN: Duration = Duration::from_secs(3);

/// A patch that you have said no to since the program started.
pub struct Disliked {
    patch: String,
    /// Where that is remembered, if it could be.
    file: Option<String>,
}

/// What can be seen of a patch, as text, the same as a sweep would write it.
pub fn playing(slots: &[Slot]) -> String {
    let on = slots.iter().filter(|s| s.on && !s.leaving).cloned();
    let on: Vec<Slot> = on.map(|s| Slot { locked: false, ..s }).collect();
    to_text(&on)
}

impl Rack {
    /// Remembers that you don't like this patch, and goes back to the last one
    /// that you have said nothing against. Undo takes both back.
    pub(super) fn dislike(&mut self, answer: Answer) {
        // If it has only just changed by itself, you mean the one before.
        let before = self.undo.iter().rev().find_map(Step::patch);
        let before = before.filter(|_| self.has_just_changed());
        let gone = before.is_some();
        let patch = playing(before.map_or(&self.slots, |m| &m.slots));
        if patch.is_empty() {
            self.message = "nothing is playing".into();
            return;
        }
        self.forgive(&patch); // or it would count twice
        let result = match &self.store {
            Some(store) => store.answer(answer, &patch).map_err(|e| e.to_string()),
            None => Err("no home folder".into()),
        };
        let said = match answer {
            Answer::Unpleasant => "unpleasant",
            _ => "no",
        };
        let message = match (&result, &self.patch) {
            (Err(e), _) => format!("could not remember that: {e}"),
            _ if gone => format!("{said}: the one before this"),
            (_, Some(name)) if self.patch_exists(name) && !self.is_changed() => {
                format!("{said}, but {name} stays saved")
            }
            _ => format!("{said}; u takes it back"),
        };
        self.disliked.push(Disliked {
            patch,
            file: result.ok(),
        });
        if !gone {
            self.get_away(answer == Answer::Unpleasant);
        }
        self.message = message;
        self.news_until = Some(Instant::now() + SHOWN);
    }

    /// Shows a message, also while the controls are closed.
    pub fn tell(&mut self, message: &str) {
        self.message = message.into();
        self.news_until = Some(Instant::now() + SHOWN);
    }

    /// What came of your answer, for a moment. While the controls are closed,
    /// nothing else would show that it was heard.
    pub fn news(&self) -> Option<&str> {
        let new = self.news_until.is_some_and(|t| Instant::now() < t);
        (new && !self.message.is_empty()).then_some(&self.message)
    }

    fn get_away(&mut self, quickly: bool) {
        let mut before = self.undo.iter().rev().filter_map(Step::patch);
        let fine = before.find(|m| {
            let patch = playing(&m.slots);
            !patch.is_empty() && self.disliked.iter().all(|d| d.patch != patch)
        });
        match fine.cloned() {
            Some(moment) => {
                self.changes.on_beat = quickly;
                self.change(moment, true);
            }
            None => {
                self.ask(Wish::Surprise);
                self.changes.on_beat = quickly;
            }
        }
    }

    /// Forgets that you said no to this patch, if you did.
    pub(super) fn forgive(&mut self, patch: &str) -> bool {
        let Some(i) = self.disliked.iter().position(|d| d.patch == patch) else {
            return false;
        };
        let file = self.disliked.swap_remove(i).file;
        if let (Some(file), Some(store)) = (file, &self.store) {
            let _ = store.files.remove(&file);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::patches::{Store, patch_of};
    use super::*;
    use crate::audio::Levels;
    use crate::input::{KeyCode, KeyEvent};
    use crate::storage::Folder;
    use std::fs;
    use std::path::PathBuf;

    /// A rack with a folder, which is deleted afterwards.
    struct Test(Rack, PathBuf);

    impl Test {
        fn new(name: &str) -> Self {
            let id = std::process::id();
            let folder = std::env::temp_dir().join(format!("terminal-acid-judge-{name}-{id}"));
            let _ = fs::remove_dir_all(&folder);
            let mut r = Rack::fixed();
            r.compile(&mut crate::render::Renderer::new(16, 16).unwrap());
            r.store = Some(Store::new(Folder(folder.clone())));
            r.apply(&patch_of("orb")).unwrap();
            Self(r, folder)
        }

        fn to(&mut self, component: &str) {
            let patch = patch_of(&format!("{component} locked"));
            self.0.change_to_text(&patch, None).unwrap();
        }

        fn press(&mut self, keys: &str) -> &str {
            for c in keys.chars() {
                let code = match c {
                    '\n' => KeyCode::Enter,
                    c => KeyCode::Char(c),
                };
                let key = KeyEvent::from(code);
                assert!(self.0.play(key) || self.0.key(key), "{c:?}");
            }
            &self.0.message
        }

        fn shown(&self) -> String {
            let on = self.0.slots.iter().filter(|s| s.on);
            on.map(|s| s.component.as_str()).collect()
        }

        /// How many yeses, nos and unpleasant ones there are.
        fn answers(&self) -> [usize; 3] {
            let store = self.0.store.as_ref().unwrap();
            Answer::ALL.map(|a| store.numbered(&store.answers(a)).len())
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.1);
        }
    }

    #[test]
    fn a_no_goes_back_to_what_you_have_nothing_against() {
        let mut t = Test::new("back");
        t.to("cube");
        t.to("terrain");
        assert!(t.0.news().is_none());
        assert!(t.press("z").starts_with("unpleasant"));
        assert_eq!(t.0.news(), Some(t.0.message.as_str()));
        assert_eq!((t.shown(), t.answers()), ("cube".into(), [0, 0, 1]));
        let file = t.1.join("answers/unpleasant/0001.toml");
        let text = fs::read_to_string(file).unwrap();
        assert!(text.contains("\"terrain\"") && !text.contains("false"));
        // Not to the terrain, although that was the last one.
        assert!(t.press("x").starts_with("no;"));
        assert_eq!((t.shown(), t.answers()), ("orb".into(), [0, 1, 1]));
        // Each step back takes back an answer.
        assert!(t.press("u").contains("no longer"));
        assert_eq!((t.shown(), t.answers()), ("cube".into(), [0, 0, 1]));
        t.press("u");
        assert_eq!((t.shown(), t.answers()), ("terrain".into(), [0, 0, 0]));
        assert!(t.press("u").starts_with("undone"));
        // The same answer twice counts once, and the last one is what counts.
        t.to("matrix");
        t.press("x");
        t.to("matrix");
        t.press("z");
        assert_eq!(t.answers(), [0, 0, 1]);
    }

    #[test]
    fn with_nothing_to_go_back_to_there_is_a_surprise() {
        let mut t = Test::new("surprise");
        t.press("z");
        assert!(t.0.wish == Some(Wish::Surprise) && t.0.changes.on_beat);
        assert_eq!(t.answers(), [0, 0, 1]);
        t.0.wish = None;
        t.0.slots.iter_mut().for_each(|s| s.on = false);
        assert!(t.press("x").contains("nothing is playing") && t.0.wish.is_none());
        assert_eq!(t.answers(), [0, 0, 1]);
    }

    #[test]
    fn just_after_a_change_by_itself_it_is_about_the_one_before() {
        let mut t = Test::new("late");
        t.to("cube");
        t.0.auto_changes_to("terrain");
        assert!(t.press("z").contains("the one before"));
        assert_eq!(t.shown(), "terrain");
        let file = t.1.join("answers/unpleasant/0001.toml");
        assert!(fs::read_to_string(file).unwrap().contains("\"cube\""));
        // A while later it is about this one, and not back to the cube.
        t.0.run_auto(&Levels::default(), 1.0);
        t.press("x");
        assert_eq!((t.shown(), t.answers()), ("orb".into(), [0, 1, 1]));
    }

    #[test]
    fn saving_is_a_yes_and_a_no_leaves_saved_ones_alone() {
        let mut t = Test::new("saving");
        t.press("smine\n");
        assert_eq!(t.answers(), [1, 0, 0]);
        t.press("s\n"); // the same one again
        assert_eq!(t.answers(), [1, 0, 0]);
        assert!(t.press("z").contains("mine stays saved"));
        assert!(t.0.patch_exists("mine") && t.answers() == [1, 0, 1]);
        // If it can't be remembered, it still goes.
        t.to("cube");
        t.to("terrain");
        fs::remove_dir_all(t.1.join("answers")).unwrap();
        fs::write(t.1.join("answers"), "in the way").unwrap();
        assert!(t.press("x").contains("could not") && t.shown() == "cube");
    }
}
