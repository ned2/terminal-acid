//! The taste test: two random patches at a time, and you pick the better one.
//! The answers show how well any automatic score matches your taste.
//!
//! Everything is kept in `taste/` next to the saved patches: each patch as
//! `0001-a.txt`, and one line per answer in `answers.tsv`.

use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use crossterm::event::{KeyCode, KeyEvent};

use super::{Rack, Slot};
use crate::config::write;
use crate::render::Renderer;

/// Questions in a round.
pub const ROUND: usize = 40;
/// Some questions come back later with the sides swapped, to see how often you
/// agree with yourself: (when, which one). Both count from 0 within the round.
const REPEATS: [(usize, usize); 8] = [
    (12, 1),
    (16, 3),
    (20, 6),
    (24, 9),
    (28, 13),
    (32, 17),
    (36, 21),
    (39, 26),
];

const HEADER: &str = "# time\tleft\tright\tbetter\tseconds\n";
const SAME: &str = "same";

#[derive(Clone, PartialEq, Debug)]
struct Answer {
    time: u64,
    /// The names of the two patches, the one shown first on the left.
    names: [String; 2],
    /// One of the names, or `SAME`.
    better: String,
    seconds: f32,
}

impl Answer {
    fn parse(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.split('\t').collect();
        let [time, left, right, better, seconds] = parts[..] else {
            return None;
        };
        Some(Self {
            time: time.parse().ok()?,
            names: [left.into(), right.into()],
            better: better.into(),
            seconds: seconds.parse().ok()?,
        })
    }

    fn line(&self) -> String {
        let [left, right] = &self.names;
        format!(
            "{}\t{left}\t{right}\t{}\t{:.1}\n",
            self.time, self.better, self.seconds
        )
    }
}

struct Pair {
    names: [String; 2],
    slots: [Vec<Slot>; 2],
}

pub struct Taste {
    folder: PathBuf,
    answers: Vec<Answer>,
    pair: Option<Pair>,
    /// The left or right one.
    showing: usize,
    seen_both: bool,
    since: Instant,
    note: String,
    done: bool,
}

impl Taste {
    fn open(folder: PathBuf) -> Self {
        let text = fs::read_to_string(folder.join("answers.tsv")).unwrap_or_default();
        Self {
            folder,
            answers: text.lines().filter_map(Answer::parse).collect(),
            pair: None,
            showing: 0,
            seen_both: false,
            since: Instant::now(),
            note: String::new(),
            done: false,
        }
    }

    pub fn slots(&self) -> &[Slot] {
        self.pair.as_ref().map_or(&[], |p| &p.slots[self.showing])
    }

    pub fn both(&mut self) -> impl Iterator<Item = &mut Vec<Slot>> {
        self.pair.iter_mut().flat_map(|p| &mut p.slots)
    }

    pub fn status(&self) -> String {
        let side = ["A", "B"][self.showing];
        let question = self.answers.len() % ROUND + 1;
        let note = if self.note.is_empty() {
            String::new()
        } else {
            format!("{} | ", self.note)
        };
        format!(
            " {question}/{ROUND} | showing {side} | {note}space other one  enter this is better  s same  u back  esc stop"
        )
    }

    fn save(&self) -> Result<(), String> {
        let text = HEADER.to_owned() + &self.answers.iter().map(Answer::line).collect::<String>();
        write(&self.folder.join("answers.tsv"), &text).map_err(|e| format!("could not save: {e}"))
    }

    fn answer(&mut self, same: bool) {
        let Some(pair) = &self.pair else { return };
        if !self.seen_both {
            self.note = "look at both first".into();
            return;
        }
        self.answers.push(Answer {
            time: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            names: pair.names.clone(),
            better: if same {
                SAME.into()
            } else {
                pair.names[self.showing].clone()
            },
            seconds: self.since.elapsed().as_secs_f32(),
        });
        match self.save() {
            Ok(()) => {
                self.pair = None;
                self.done = self.answers.len().is_multiple_of(ROUND);
            }
            Err(e) => {
                self.answers.pop();
                self.note = e;
            }
        }
    }

    fn show(&mut self, pair: Pair) {
        self.pair = Some(pair);
        self.showing = 0;
        self.seen_both = false;
        self.since = Instant::now();
        self.note.clear();
    }

    /// How often you agreed with yourself in the last whole round.
    fn agreement(&self) -> String {
        let round = &self.answers[self.answers.len().saturating_sub(ROUND)..];
        let agreed = REPEATS.iter().filter(|(again, first)| {
            matches!((round.get(*again), round.get(*first)), (Some(a), Some(b)) if a.better == b.better)
        });
        format!(
            "done! same answer {} times out of {}",
            agreed.count(),
            REPEATS.len()
        )
    }
}

impl Rack {
    pub fn tasting(&self) -> bool {
        self.taste.is_some()
    }

    pub(super) fn start_tasting(&mut self) {
        match &self.store {
            Some(store) => self.taste = Some(Taste::open(store.taste())),
            None => self.message = "no home folder to keep answers in".into(),
        }
    }

    pub fn taste_status(&self) -> Option<String> {
        self.taste.as_ref().map(Taste::status)
    }

    /// The keys during a taste test. Quitting and the sound keys still work.
    pub fn taste_key(&mut self, key: KeyEvent) -> bool {
        let Some(t) = &mut self.taste else {
            return false;
        };
        match key.code {
            KeyCode::Char('q' | 'm' | '+' | '-' | '=') => return false,
            KeyCode::Esc => {
                let left = ROUND - t.answers.len() % ROUND;
                self.message = format!("{left} to go; t carries on");
                self.taste = None;
            }
            KeyCode::Char(' ') | KeyCode::Tab | KeyCode::Left | KeyCode::Right
                if t.pair.is_some() =>
            {
                t.showing = 1 - t.showing;
                t.seen_both = true;
                t.note.clear();
            }
            KeyCode::Enter => t.answer(false),
            KeyCode::Char('s') => t.answer(true),
            KeyCode::Char('u') => self.ask_again(),
            _ => {}
        }
        if let Some(t) = self.taste.as_ref().filter(|t| t.done) {
            self.message = t.agreement();
            self.taste = None;
        }
        true
    }

    /// Takes the last answer back.
    fn ask_again(&mut self) {
        let Some(t) = &mut self.taste else { return };
        let Some(last) = t.answers.pop() else {
            t.note = "this is the first one".into();
            return;
        };
        if let Err(e) = t.save() {
            t.answers.push(last);
            t.note = e;
            return;
        }
        t.pair = None; // if the files are gone, there will be a new pair
        self.show_again(last.names);
    }

    /// Shows a pair from its files.
    fn show_again(&mut self, names: [String; 2]) -> bool {
        let Some(folder) = self.taste.as_ref().map(|t| t.folder.clone()) else {
            return false;
        };
        let read = |name: &String| fs::read_to_string(folder.join(format!("{name}.txt"))).ok();
        let (Some(a), Some(b)) = (read(&names[0]), read(&names[1])) else {
            return false;
        };
        let slots = [a, b]
            .map(|text| self.aside(|r| r.apply(&text).map(|()| std::mem::take(&mut r.slots))));
        let [Ok(a), Ok(b)] = slots else { return false };
        let pair = Pair {
            names,
            slots: [self.ready(a), self.ready(b)],
        };
        if let Some(t) = &mut self.taste {
            t.show(pair);
        }
        true
    }

    /// Finds the next two patches, if it is time for them.
    pub(super) fn next_pair(&mut self, renderer: &mut Renderer) {
        let Some(t) = self.taste.as_ref().filter(|t| t.pair.is_none()) else {
            return;
        };
        let count = t.answers.len();
        let folder = t.folder.clone();
        let round = count - count % ROUND;
        let repeat = REPEATS.iter().find(|(again, _)| round + again == count);
        if let Some(first) = repeat.and_then(|(_, first)| t.answers.get(round + first)) {
            let [left, right] = first.names.clone();
            if self.show_again([right, left]) {
                return;
            }
        }
        // Nothing of yours is used, so that every pair is a fair sample.
        let found = self.aside(|r| [(); 2].map(|()| r.good_surprise(renderer)));
        let [Some(a), Some(b)] = found else { return }; // tries again on the next frame
        let slots = [self.ready(a), self.ready(b)];
        let names = ["a", "b"].map(|side| format!("{:04}-{side}", count + 1));
        for (name, slots) in names.iter().zip(&slots) {
            let text = self.aside(|r| {
                r.slots = slots.clone();
                r.to_text()
            });
            if let Err(e) = write(&folder.join(format!("{name}.txt")), &text) {
                self.message = format!("could not save: {e}");
                self.taste = None;
                return;
            }
        }
        if let Some(t) = &mut self.taste {
            t.show(Pair { names, slots });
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

    /// Does something with the same components in an empty rack.
    fn aside<T>(&mut self, run: impl FnOnce(&mut Rack) -> T) -> T {
        let components = std::mem::take(&mut self.components);
        let mut other = Rack {
            components,
            next_id: self.next_id,
            rng: self.rng.split(),
            ..Rack::new()
        };
        let result = run(&mut other);
        self.components = other.components;
        self.next_id = other.next_id;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::super::patches::Store;
    use super::*;
    use crossterm::event::KeyModifiers;

    fn press(r: &mut Rack, renderer: &mut Renderer, code: KeyCode) {
        r.taste_key(KeyEvent::new(code, KeyModifiers::NONE));
        r.grant(renderer);
    }

    fn showing(r: &Rack) -> String {
        let t = r.taste.as_ref().unwrap();
        t.pair.as_ref().unwrap().names[t.showing].clone()
    }

    #[test]
    fn a_whole_round() {
        let folder =
            std::env::temp_dir().join(format!("terminal-acid-taste-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let mut renderer = Renderer::new(64, 36).unwrap();
        let mut r = Rack::new();
        r.compile(&mut renderer);
        r.fill("cube,twist").unwrap();
        r.store = Some(Store::new(folder.clone()));
        let mine = r.to_text();
        r.start_tasting();
        r.grant(&mut renderer);

        press(&mut r, &mut renderer, KeyCode::Enter); // not before seeing both
        assert_eq!(
            (
                showing(&r).as_str(),
                r.taste.as_ref().unwrap().answers.len()
            ),
            ("0001-a", 0)
        );
        let left: Vec<u64> = r.layers().iter().map(|l| l.id).collect();
        press(&mut r, &mut renderer, KeyCode::Char(' '));
        assert!(!left.is_empty() && r.layers().iter().all(|l| !left.contains(&l.id)));
        press(&mut r, &mut renderer, KeyCode::Enter);
        assert_eq!(showing(&r), "0002-a");
        press(&mut r, &mut renderer, KeyCode::Char('u'));
        assert_eq!(
            (
                showing(&r).as_str(),
                r.taste.as_ref().unwrap().answers.len()
            ),
            ("0001-a", 0)
        );
        assert!(!r.layers().is_empty());

        // Always prefers "a", and stops half way.
        for i in 0..ROUND {
            if i == 20 {
                press(&mut r, &mut renderer, KeyCode::Esc);
                assert!(!r.tasting() && r.message.contains("20 to go"));
                r.start_tasting();
                r.grant(&mut renderer);
            }
            let swapped = REPEATS.iter().any(|(again, _)| *again == i);
            assert_eq!(showing(&r).ends_with("-b"), swapped, "{i}");
            press(&mut r, &mut renderer, KeyCode::Char(' '));
            if !swapped {
                press(&mut r, &mut renderer, KeyCode::Char(' '));
            }
            press(&mut r, &mut renderer, KeyCode::Enter);
        }
        assert!(
            !r.tasting() && r.message.contains("8 times out of 8"),
            "{}",
            r.message
        );
        assert_eq!(r.to_text(), mine); // your own rack is as it was
        let text = fs::read_to_string(folder.join("taste/answers.tsv")).unwrap();
        assert_eq!(text.lines().count(), ROUND + 1);
        assert!(
            text.lines()
                .skip(1)
                .all(|l| l.split('\t').nth(3).unwrap().ends_with("-a"))
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}
