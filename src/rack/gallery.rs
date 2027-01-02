//! Looking through the patches that a sweep found, one at a time on the whole
//! screen, and deciding which to keep.

use std::fs;
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent};

use super::patches::Answer;
use super::{Rack, Slot};
use crate::config::write;

/// The patches in the gallery's folder, by number.
pub fn files(folder: &Path) -> Vec<(usize, PathBuf)> {
    let found = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(usize, PathBuf)> = found
        .filter_map(|f| {
            let number = f
                .file_name()
                .to_str()?
                .strip_suffix(".toml")?
                .parse()
                .ok()?;
            Some((number, f.path()))
        })
        .collect();
    files.sort();
    files
}

#[derive(Clone)]
struct Picture {
    number: usize,
    file: PathBuf,
    text: String,
}

/// A decision, which can be taken back.
struct Decision {
    at: usize,
    picture: Picture,
    /// The patch it was saved as, if it was kept.
    saved_as: Option<String>,
    /// Where the answer is remembered.
    answer: PathBuf,
}

pub struct Gallery {
    pictures: Vec<Picture>,
    at: usize,
    pub slots: Vec<Slot>,
    decisions: Vec<Decision>,
    note: String,
}

impl Gallery {
    pub fn status(&self) -> String {
        if self.pictures.is_empty() {
            return format!(" that was all | u undo  esc leave | {}", self.note);
        }
        let note = if self.note.is_empty() {
            let mut names: Vec<&str> = self.slots.iter().map(|s| s.title.as_str()).collect();
            names.dedup();
            names.join(", ")
        } else {
            self.note.clone()
        };
        format!(
            " {}/{} | ←→ look  s keep  x no  z unpleasant  u undo  o open  esc leave | {note}",
            self.at + 1,
            self.pictures.len()
        )
    }
}

impl Rack {
    /// Starts showing the gallery. The rack itself stays as it is.
    pub fn open_gallery(&mut self) -> Result<(), String> {
        let folder = self.store.as_ref().ok_or("no home folder")?.gallery();
        let pictures: Vec<Picture> = files(&folder)
            .into_iter()
            .filter_map(|(number, file)| {
                let text = fs::read_to_string(&file).ok()?;
                Some(Picture { number, file, text })
            })
            .collect();
        if pictures.is_empty() {
            return Err("nothing in the gallery: run --sweep".into());
        }
        self.gallery = Some(Gallery {
            pictures,
            at: 0,
            slots: Vec::new(),
            decisions: Vec::new(),
            note: String::new(),
        });
        self.show_picture();
        Ok(())
    }

    /// Starts showing these components, as if a sweep had found them.
    #[cfg(test)]
    pub fn show_gallery(&mut self, components: &[&str]) {
        let pictures = components.iter().enumerate().map(|(number, name)| Picture {
            number,
            file: PathBuf::new(),
            text: super::patches::patch_of(name),
        });
        self.gallery = Some(Gallery {
            pictures: pictures.collect(),
            at: 0,
            slots: Vec::new(),
            decisions: Vec::new(),
            note: String::new(),
        });
        self.show_picture();
    }

    /// Whether there is nothing but the status line to look at.
    pub fn gallery_is_empty(&self) -> bool {
        self.gallery.as_ref().is_some_and(|g| g.pictures.is_empty())
    }

    /// Sets up the current one, if there are any left. If not, the last decision
    /// can still be taken back.
    fn show_picture(&mut self) {
        let Some(g) = &mut self.gallery else { return };
        if g.pictures.is_empty() {
            g.slots.clear();
            return;
        }
        g.at = g.at.min(g.pictures.len() - 1);
        let text = g.pictures[g.at].text.clone();
        let (slots, problem) = self.read_patch(&text).unwrap_or_else(|e| (Vec::new(), e));
        let slots = self.ready(slots);
        if let Some(g) = &mut self.gallery {
            g.slots = slots;
            if !problem.is_empty() {
                g.note = problem;
            }
        }
    }

    /// Only what plays, at full strength, and not confused with anything else.
    fn ready(&mut self, slots: Vec<Slot>) -> Vec<Slot> {
        let playing = slots.into_iter().filter(|s| s.on);
        playing
            .map(|s| {
                self.next_id += 1;
                Slot {
                    id: self.next_id - 1,
                    fade: 1.0,
                    ..s
                }
            })
            .collect()
    }

    /// The keys in the gallery. Quitting and sound still work.
    pub fn gallery_key(&mut self, key: KeyEvent) -> bool {
        let Some(g) = &mut self.gallery else {
            return false;
        };
        let (at, count) = (g.at, g.pictures.len());
        match key.code {
            KeyCode::Char('q' | 'i' | '+' | '-' | '=') => return false,
            KeyCode::Esc | KeyCode::Char('b') => {
                self.gallery = None;
                if count == 0 {
                    self.message = "that was all; --sweep finds more".into();
                }
            }
            KeyCode::Char('u') => self.take_back(),
            _ if count == 0 => {}
            KeyCode::Right | KeyCode::Char(' ' | 'n') => self.look_at((at + 1) % count),
            KeyCode::Left | KeyCode::Char('p') => self.look_at((at + count - 1) % count),
            KeyCode::Char('s') | KeyCode::Enter => self.decide(Answer::Yes),
            KeyCode::Char('x') | KeyCode::Delete => self.decide(Answer::No),
            KeyCode::Char('z') => self.decide(Answer::Unpleasant),
            KeyCode::Char('o') => {
                let text = g.pictures[g.at].text.clone();
                self.gallery = None;
                // Saving asks for a name, as after a surprise.
                match self.change_to_text(&text, None) {
                    Ok(()) => self.message = "from the gallery; u goes back".into(),
                    Err(e) => self.message = e,
                }
            }
            _ => {}
        }
        true
    }

    fn look_at(&mut self, at: usize) {
        if let Some(g) = &mut self.gallery {
            g.at = at;
            g.note.clear();
        }
        self.show_picture();
    }

    /// Keeps the current one as a patch, or throws it away. Either way it
    /// remembers the answer.
    fn decide(&mut self, answer: Answer) {
        let (Some(g), Some(store)) = (&mut self.gallery, &self.store) else {
            return;
        };
        let picture = g.pictures[g.at].clone();
        let file = match store.answer(answer, &picture.text) {
            Ok(file) => file,
            Err(e) => {
                g.note = format!("could not remember that: {e}");
                return;
            }
        };
        let mut saved_as = None;
        if answer == Answer::Yes {
            let name = store.free_name(&format!("gallery {:04}", picture.number));
            if let Err(e) = write(&store.patch(&name), &picture.text) {
                let _ = fs::remove_file(file);
                g.note = format!("could not save: {e}");
                return;
            }
            saved_as = Some(name);
        }
        let _ = fs::remove_file(&picture.file); // a sweep may have replaced it
        g.note = match &saved_as {
            Some(name) => format!("saved as \"{name}\""),
            None if answer == Answer::Unpleasant => "unpleasant, so gone; u brings it back".into(),
            None => "gone; u brings it back".into(),
        };
        g.pictures.remove(g.at);
        g.decisions.push(Decision {
            at: g.at,
            picture,
            saved_as,
            answer: file,
        });
        self.show_picture();
    }

    fn take_back(&mut self) {
        let (Some(g), Some(store)) = (&mut self.gallery, &self.store) else {
            return;
        };
        let Some(d) = g.decisions.pop() else {
            g.note = "nothing to undo".into();
            return;
        };
        if let Err(e) = write(&d.picture.file, &d.picture.text) {
            g.note = format!("could not bring it back: {e}");
            g.decisions.push(d);
            return;
        }
        let _ = fs::remove_file(&d.answer);
        if let Some(name) = &d.saved_as {
            let _ = fs::remove_file(store.patch(name));
        }
        g.at = d.at.min(g.pictures.len());
        g.pictures.insert(g.at, d.picture);
        g.note = "back again".into();
        self.show_picture();
    }
}

#[cfg(test)]
mod tests {
    use super::super::patches::Store;
    use super::super::patches::patch_of;
    use super::*;
    use crossterm::event::KeyModifiers;

    #[test]
    fn keeping_passing_undoing_and_opening() {
        let folder =
            std::env::temp_dir().join(format!("terminal-acid-gallery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let mut r = Rack::fixed();
        r.fill("waveform,tile").unwrap();
        let mine = r.to_text();
        assert!(r.open_gallery().is_err()); // nowhere to look
        r.store = Some(Store::new(folder.clone()));
        assert!(r.open_gallery().is_err()); // nothing in it
        for (i, name) in ["cube", "orb", "terrain"].iter().enumerate() {
            let file = folder.join(format!("gallery/{:04}.toml", i + 7));
            write(&file, &patch_of(&format!("{name}, twist"))).unwrap();
        }
        write(&folder.join("gallery/notes.toml"), "not a patch").unwrap();
        r.open_gallery().unwrap();

        let press = |r: &mut Rack, code| r.gallery_key(KeyEvent::new(code, KeyModifiers::NONE));
        let shown = |r: &Rack| r.layers().first().map(|l| l.component.to_owned()).unwrap();
        let left = || files(&folder.join("gallery")).len();
        let patches = || fs::read_dir(folder.join("patches")).map_or(0, |d| d.count());
        let count = |answer| files(&folder.join("answers").join(answer)).len();
        let answers = || ["yes", "no", "unpleasant"].map(count);
        assert_eq!((shown(&r).as_str(), r.layers().len()), ("cube", 2));
        press(&mut r, KeyCode::Left);
        assert_eq!(shown(&r), "terrain");
        press(&mut r, KeyCode::Right);
        press(&mut r, KeyCode::Char('s'));
        assert_eq!((shown(&r).as_str(), left(), patches()), ("orb", 2, 1));
        assert!(
            r.gallery_status()
                .unwrap()
                .contains("saved as \"gallery 0007\"")
        );
        press(&mut r, KeyCode::Char('x'));
        assert_eq!((shown(&r).as_str(), left(), patches()), ("terrain", 1, 1));
        assert_eq!(answers(), [1, 1, 0]);
        let said = fs::read_to_string(folder.join("answers/no/0001.toml")).unwrap();
        assert!(said.contains("name = \"orb\"\non = true"));
        press(&mut r, KeyCode::Char('u'));
        press(&mut r, KeyCode::Char('u'));
        assert_eq!((shown(&r).as_str(), left(), patches()), ("cube", 3, 0));
        assert_eq!(answers(), [0, 0, 0]);
        assert!(!press(&mut r, KeyCode::Char('q'))); // still quits
        assert_eq!(r.to_text(), mine); // the rack is as it was

        press(&mut r, KeyCode::Char('o'));
        assert!(r.gallery.is_none() && r.to_text().contains("\"cube\""));
        r.go_back();
        assert_eq!(r.to_text(), mine);

        r.open_gallery().unwrap();
        for code in ['x', 'z', 'x'] {
            press(&mut r, KeyCode::Char(code));
            let said = r.gallery_status().unwrap().contains("unpleasant, so gone");
            assert_eq!(said, code == 'z');
        }
        // The last one can be brought back as well, whatever it was.
        for code in [KeyCode::Char('x'), KeyCode::Char('s')] {
            assert!(r.gallery_is_empty() && r.layers().is_empty() && left() == 0);
            for idle in [KeyCode::Right, KeyCode::Left, KeyCode::Char('o'), code] {
                assert!(press(&mut r, idle));
            }
            assert!(r.gallery_status().unwrap().contains("u undo"));
            press(&mut r, KeyCode::Char('u'));
            assert_eq!((r.layers().len(), left(), patches()), (2, 1, 0));
            assert!(!r.gallery_is_empty());
            press(&mut r, code);
        }
        press(&mut r, KeyCode::Esc);
        assert!(r.gallery.is_none() && left() == 0 && r.message.contains("all"));
        // Deleting a patch doesn't take back what you said.
        assert_eq!((answers(), patches()), ([1, 1, 1], 1));
        r.delete("gallery 0009").unwrap();
        assert_eq!((answers(), patches()), ([1, 1, 1], 0));
        assert_eq!(r.store.as_ref().unwrap().judged().len(), 3);

        // If it can't be remembered, nothing happens to the picture.
        write(&folder.join("gallery/0001.toml"), &patch_of("cube")).unwrap();
        fs::remove_dir_all(folder.join("answers")).unwrap();
        fs::write(folder.join("answers"), "in the way").unwrap();
        r.open_gallery().unwrap();
        press(&mut r, KeyCode::Char('x'));
        assert!(left() == 1 && r.gallery_status().unwrap().contains("could not"));
        fs::remove_dir_all(&folder).unwrap();
    }
}
