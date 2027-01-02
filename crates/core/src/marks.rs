//! Notes of what the music did and where you heard it drop, to check the drop
//! detectors against. They hold how loud each band of pitches was, not the sound.

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::beat::{BANDS, above_bass};
use crate::drops::{Drops, Reasons};
use crate::hits::Hits;

/// Begins each part that has nothing to do with what came before it.
const START: &str = "start";
const MARK: &str = "drop";
const CUT: &str = "cut short";
/// Loudness is written as whole numbers of this size.
const UNIT: f32 = 1e-6;
/// You may press the key this many seconds before the drop, or after it.
const EARLY: f32 = 1.0;
const LATE: f32 = 3.0;
/// Both found the same one if it was within so many seconds.
const SAME: f32 = 1.0;

pub struct Notes {
    file: BufWriter<File>,
    marks: usize,
    error: Option<String>,
}

impl Notes {
    /// Adds to the file if it is there already.
    pub fn open(path: &str) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        let mut file = options.create(true).append(true).read(true).open(path)?;
        let mut begins = Vec::new();
        if file.metadata()?.is_file() {
            (&mut file).take(6).read_to_end(&mut begins)?;
        }
        if ![&b"start\n"[..], b"start\r"]
            .iter()
            .any(|s| s.starts_with(&begins))
        {
            let why = "there is something else in that file, so it was left alone";
            return Err(io::Error::other(why));
        }
        // The last line may have been cut short, and still look whole. Spoil it, so
        // that it isn't taken for a note.
        let mut end = *b"\n";
        if file.metadata()?.len() > 0 {
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut end)?;
        }
        if end != *b"\n" {
            writeln!(file, " {CUT}")?;
        }
        let mut notes = Self {
            file: BufWriter::new(file),
            marks: 0,
            error: None,
        };
        notes.start();
        Ok(notes)
    }

    fn write(&mut self, line: &str) {
        if self.error.is_none()
            && let Err(e) = writeln!(self.file, "{line}")
        {
            self.error = Some(e.to_string());
        }
    }

    pub fn start(&mut self) {
        self.write(START);
    }

    /// You have just heard a drop.
    pub fn mark(&mut self) {
        self.marks += 1;
        self.write(MARK);
        // So that little is lost, however this ends.
        if let Err(e) = self.file.flush() {
            self.error = Some(e.to_string());
        }
    }

    /// One step of the beat detector: whether a beat began, how much louder it
    /// got, how loud the bass is, all the bands, and how many seconds a beat has.
    pub fn step(&mut self, beat: bool, jump: f32, bass: f32, bands: &[f32], one: Option<f32>) {
        let mut line = String::from(if beat { "1" } else { "0" });
        for size in [jump, bass]
            .iter()
            .chain(bands)
            .chain([&one.unwrap_or(0.0)])
        {
            line += &format!(" {}", (size / UNIT).round() as u32);
        }
        self.write(&line);
    }

    /// How many drops you have marked.
    pub fn marks(&self) -> usize {
        self.marks
    }

    /// Why nothing more is written, if something went wrong.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Plays the notes to both drop detectors, and lists what they found.
pub fn check(path: &Path, step: f32) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut report = String::new();
    let (mut both, mut old, mut new) = (0, 0, 0);
    let (mut marks, mut old_right, mut new_right) = (0, 0, 0);
    for part in parts(&text, step)? {
        if part.seconds < 1.0 {
            continue;
        }
        report += &format!("{} of music\n", clock(part.seconds));
        let mut lines = Vec::new();
        for both_or_one in part.compare() {
            let (time, who, why) = match both_or_one {
                Found::Both(other, time, why) => {
                    both += 1;
                    let why = format!("{}; the old at {}", explain(why), clock(other));
                    (time, "both", why)
                }
                Found::Old(time) => {
                    old += 1;
                    (time, "old", String::new())
                }
                Found::New(time, why) => {
                    new += 1;
                    (time, "new", explain(why))
                }
            };
            lines.push((time, format!("{who:4}  {why}")));
        }
        // Each is judged on its own, whatever the other one found.
        let new_times: Vec<f32> = part.new.iter().map(|(time, _)| *time).collect();
        let by_old = caught(&part.marks, &part.old);
        let by_new = caught(&part.marks, &new_times);
        for (mark, found) in part.marks.iter().zip(by_old.into_iter().zip(by_new)) {
            marks += 1;
            old_right += usize::from(found.0);
            new_right += usize::from(found.1);
            let who = match found {
                (true, true) => "found by both",
                (true, false) => "found by the old",
                (false, true) => "found by the new",
                (false, false) => "missed by both",
            };
            lines.push((*mark, format!("you   {who}")));
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (time, line) in lines {
            let line = format!("  {:>7}  {line}", clock(time));
            report += &format!("{}\n", line.trim_end());
        }
    }
    report += &format!("{both} found by both, {old} only by the old, {new} only by the new");
    if marks > 0 {
        report +=
            &format!("\nof {marks} marked, the old found {old_right} and the new {new_right}");
    }
    Ok(report)
}

/// What spoke for a drop and against it.
fn explain(r: Reasons) -> String {
    let mut why = format!("{:.1} beats {:+.1}", r.beats, r.length);
    for (name, points) in [
        ("complete", r.complete),
        ("build-up", r.build),
        ("loudness so far", r.louder),
        ("common", -r.common),
        ("again", -r.again),
    ] {
        if points.abs() >= 0.05 {
            why += &format!(", {name} {points:+.1}");
        }
    }
    why + &format!(" = {:.1}", r.total())
}

fn clock(seconds: f32) -> String {
    format!("{}:{:04.1}", seconds as u32 / 60, seconds % 60.0)
}

/// A drop that was found, and when.
enum Found {
    Old(f32),
    New(f32, Reasons),
    /// When the old one found it, and the new one.
    Both(f32, f32, Reasons),
}

#[derive(Default)]
struct Part {
    seconds: f32,
    marks: Vec<f32>,
    old: Vec<f32>,
    new: Vec<(f32, Reasons)>,
}

impl Part {
    /// What they found, and which of it was the same.
    fn compare(&self) -> Vec<Found> {
        let mut old = self.old.clone();
        let mut all = Vec::new();
        for (time, why) in &self.new {
            let away = |i: &usize| (old[*i] - time).abs();
            let closest = (0..old.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
            all.push(match closest.filter(|i| away(i) < SAME) {
                Some(i) => Found::Both(old.remove(i), *time, *why),
                None => Found::New(*time, *why),
            });
        }
        all.extend(old.into_iter().map(Found::Old));
        all
    }
}

/// Which of the marks go with a drop that was found at one of these times. Each
/// time counts once. Both are in order, so taking the first that fits catches as
/// many as can be.
fn caught(marks: &[f32], found: &[f32]) -> Vec<bool> {
    let mut found = found.iter().peekable();
    marks
        .iter()
        .map(|mark| {
            while found.next_if(|f| **f < mark - LATE).is_some() {}
            found.next_if(|f| **f <= mark + EARLY).is_some()
        })
        .collect()
}

/// One step of the beat detector, as it was written down.
struct Step {
    beat: bool,
    jump: f32,
    bass: f32,
    bands: [f32; BANDS],
    /// Seconds in a beat. Older notes don't have it.
    one: Option<f32>,
}

fn read(line: &str) -> Option<Step> {
    let numbers: Option<Vec<u32>> = line.split(' ').map(|n| n.parse().ok()).collect();
    let numbers = numbers?;
    let [beat, sizes @ ..] = numbers.as_slice() else {
        return None;
    };
    let sizes: Vec<f32> = sizes.iter().map(|n| *n as f32 * UNIT).collect();
    let [jump, bass, bands @ ..] = sizes.as_slice() else {
        return None;
    };
    let (bands, rest) = bands.split_first_chunk::<BANDS>()?;
    let one = match rest {
        [] => None,
        [one] => Some(*one).filter(|one| *one > 0.0),
        _ => return None,
    };
    Some(Step {
        beat: *beat == 1,
        jump: *jump,
        bass: *bass,
        bands: *bands,
        one,
    })
}

fn parts(text: &str, step: f32) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let (mut hits, mut drops) = (Hits::new(), Drops::new());
    let mut steps = 0;
    // Without an end, the last line was cut short.
    let whole = text.rfind('\n').map_or("", |end| &text[..=end]);
    for (i, line) in whole.lines().enumerate() {
        if line == START {
            parts.push(Part::default());
            (hits, drops, steps) = (Hits::new(), Drops::new(), 0);
            continue;
        }
        let wrong = || format!("line {} isn't a note of the music", i + 1);
        if line.ends_with(CUT) {
            continue;
        }
        let part = parts.last_mut().ok_or_else(wrong)?;
        let now = steps as f32 * step;
        if line == MARK {
            part.marks.push(now);
            continue;
        }
        let note = read(line).ok_or_else(wrong)?;
        hits.begin();
        drops.begin();
        hits.step(note.beat, note.jump, note.bass, step);
        drops.step(note.bass, above_bass(&note.bands), note.one, step);
        steps += 1;
        part.seconds = steps as f32 * step;
        if hits.dropped {
            part.old.push(now);
        }
        if let Some(why) = drops.dropped {
            part.new.push((now, why));
        }
    }
    if parts.is_empty() {
        return Err("there are no notes of music in that file".into());
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Analyser, BUFFER, RATE};
    use crate::beat::STEP;
    use std::f32::consts::TAU;

    #[test]
    fn notes_replay_just_as_it_was_heard() {
        let path = std::env::temp_dir().join(format!("terminal-acid-marks-{}", std::process::id()));
        // Kicks that stop from 12 to 18 seconds.
        let sound = |t: f32| {
            let t = t.max(0.0);
            let kick = (TAU * 55.0 * t).sin() * (-(t % 0.5) * 12.0).exp();
            let pad = 0.05 * (TAU * 700.0 * t).sin();
            pad + if (12.0..18.0).contains(&t) {
                0.0
            } else {
                0.6 * kick
            }
        };
        let mut heard = Vec::new();
        for marked in [true, false] {
            let mut a = Analyser::new();
            a.beats.notes = Some(Notes::open(path.to_str().unwrap()).unwrap());
            let dt = 1.0 / 60.0;
            for frame in 0..25 * 60 {
                let now = frame as f32 * dt;
                let samples: Vec<f32> = (0..BUFFER)
                    .map(|i| sound(now - (BUFFER - i) as f32 / RATE as f32))
                    .collect();
                if a.update(&samples, dt).drop == 1.0 {
                    heard.push(now);
                }
                if marked && frame == (18.6 * 60.0) as usize {
                    a.beats.notes.as_mut().unwrap().mark();
                }
            }
        }
        assert_eq!(heard.len(), 2, "{heard:?}");
        let found = parts(&std::fs::read_to_string(&path).unwrap(), STEP).unwrap();
        for (part, time) in found.iter().zip(&heard) {
            let all = part.compare();
            assert_eq!(all.len(), 1);
            let Found::Both(old, new, _) = all[0] else {
                panic!("only one of them found it");
            };
            assert!((old - time).abs() < 0.05 && (new - time).abs() < 0.05);
        }
        let report = check(&path, STEP).unwrap();
        assert!(
            report.ends_with("of 1 marked, the old found 1 and the new 1"),
            "{report}"
        );
        std::fs::write(&path, "cube\n").unwrap();
        assert!(check(&path, STEP).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn each_detector_is_judged_on_its_own() {
        // It may be up to 3 seconds before the mark, or 1 after.
        for (old, new, expected) in [
            (6.9, 7.1, (false, true)),
            (7.1, 6.9, (true, false)),
            (8.0, 10.0, (true, true)),
            (11.0, 11.1, (true, false)),
        ] {
            let found = (caught(&[10.0], &[old]), caught(&[10.0], &[new]));
            assert_eq!(found, (vec![expected.0], vec![expected.1]), "{old} {new}");
        }
        // One drop is only good for one mark, but two near each other are for two.
        assert_eq!(caught(&[10.0, 11.0], &[9.5]), [true, false]);
        assert_eq!(caught(&[10.0, 11.0], &[9.5, 10.5]), [true, true]);
        assert_eq!(caught(&[10.0, 50.0], &[1.0, 9.5, 53.0]), [true, false]);
    }

    #[test]
    fn the_same_drop_is_listed_once() {
        let why = Reasons::default();
        let part = Part {
            old: vec![7.5, 9.6, 53.0],
            new: vec![(9.7, why), (70.0, why)],
            ..Part::default()
        };
        let all = part.compare();
        let all: Vec<_> = all
            .iter()
            .map(|f| match f {
                Found::Both(old, new, _) => (Some(*old), Some(*new)),
                Found::Old(old) => (Some(*old), None),
                Found::New(new, _) => (None, Some(*new)),
            })
            .collect();
        let expected = [
            (Some(9.6), Some(9.7)),
            (None, Some(70.0)),
            (Some(7.5), None),
            (Some(53.0), None),
        ];
        assert_eq!(all, expected);
    }

    #[test]
    fn notes_that_were_cut_short_still_count() {
        let row = |numbers: usize| vec!["0"; numbers].join(" ");
        let good = format!("start\n{}\n{}\n", row(23), row(24)); // older and newer
        let steps = |text: &str| {
            let found = parts(text, 1.0);
            found.map(|p| p.iter().map(|p| p.seconds).collect::<Vec<_>>())
        };
        assert_eq!(steps(&good), Ok(vec![2.0]));
        let last = row(24);
        for end in 0..=last.len() {
            let cut = format!("{good}{}", &last[..end]);
            assert_eq!(steps(&cut), Ok(vec![2.0]), "{end}");
        }
        // Nor do other line endings matter.
        let windows = format!("{good}drop\n").replace('\n', "\r\n");
        let found = parts(&windows, 1.0).unwrap();
        assert_eq!((found[0].seconds, &found[0].marks[..]), (2.0, &[2.0][..]));
        // Wrong ones are not passed over.
        for bad in [
            row(3),
            row(7),
            row(22),
            row(25),
            row(24).replacen("0 0", "0 x", 5),
        ] {
            let text = format!("{good}{bad}\n{}\n", row(24));
            assert!(steps(&text).is_err_and(|e| e.contains("line 4")), "{bad}");
        }
        assert!(steps("").is_err() && steps(&row(24)).is_err());

        // Going on after one that was cut short leaves it out, wherever that was.
        let path = std::env::temp_dir().join(format!("terminal-acid-cut-{}", std::process::id()));
        let whole = format!("0 {}", ["500000"; 23].join(" "));
        let after = |text: &str| {
            std::fs::write(&path, text).unwrap();
            let mut notes = Notes::open(path.to_str().unwrap()).unwrap();
            notes.step(false, 0.0, 0.0, &[0.0; BANDS], None);
            drop(notes);
            steps(&std::fs::read_to_string(&path).unwrap())
        };
        for end in 1..=whole.len() {
            let found = after(&format!("{good}{}", &whole[..end]));
            assert_eq!(found, Ok(vec![2.0, 1.0]), "{end}");
        }
        assert_eq!(after(&good), Ok(vec![2.0, 1.0]));
        assert_eq!(after("sta"), Ok(vec![1.0]));
        assert_eq!(after(&good.replace('\n', "\r\n")), Ok(vec![2.0, 1.0]));
        // Nothing is added to what isn't ours.
        for other in ["a shopping list\n", "start here\n", "x", "\n", "é"] {
            std::fs::write(&path, other).unwrap();
            assert!(Notes::open(path.to_str().unwrap()).is_err(), "{other}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
