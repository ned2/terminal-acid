//! Notes of what the music did and where you heard it drop, to check the drop
//! detectors against. They hold how loud each band of pitches was, not the sound.

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::beat::{BANDS, above_bass};
use crate::drops::{Drops, Reasons};
use crate::hits::Hits;

/// Begins each part that has nothing to do with what came before it.
const START: &str = "start";
const MARK: &str = "drop";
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
        let file = OpenOptions::new().create(true).append(true).open(path)?;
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

    /// For the status line.
    pub fn status(&self) -> String {
        match &self.error {
            Some(e) => format!("can't write the marks: {e}"),
            None => format!("d: mark a drop ({})", self.marks),
        }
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
        for row in part.compare() {
            let who = match (row.old, row.new) {
                (true, Some(_)) => "both",
                (true, None) => "old",
                (false, Some(_)) => "new",
                (false, None) => "missed",
            };
            both += usize::from(who == "both");
            old += usize::from(who == "old");
            new += usize::from(who == "new");
            if row.marked {
                marks += 1;
                old_right += usize::from(row.old);
                new_right += usize::from(row.new.is_some());
            }
            let marked = if row.marked { "marked" } else { "" };
            let why = row.new.map(explain).unwrap_or_default();
            let line = format!("  {:>7}  {who:6}  {marked:6}  {why}", clock(row.time));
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

/// A drop that was marked or found.
#[derive(Clone, Copy)]
struct Row {
    time: f32,
    old: bool,
    new: Option<Reasons>,
    marked: bool,
}

#[derive(Default)]
struct Part {
    seconds: f32,
    marks: Vec<f32>,
    old: Vec<f32>,
    new: Vec<(f32, Reasons)>,
}

impl Part {
    fn compare(&self) -> Vec<Row> {
        // The closest of those that fit, if there are several.
        fn closest(rows: &mut [Row], to: f32, fits: impl Fn(&Row) -> bool) -> Option<&mut Row> {
            let away = |r: &Row| (r.time - to).abs();
            let rows = rows.iter_mut().filter(|r| fits(r));
            rows.min_by(|a, b| away(a).total_cmp(&away(b)))
        }
        let row = |time| Row {
            time,
            old: false,
            new: None,
            marked: false,
        };
        let mut rows: Vec<Row> = Vec::new();
        for (time, why) in &self.new {
            rows.push(Row {
                new: Some(*why),
                ..row(*time)
            });
        }
        for time in &self.old {
            let same = |r: &Row| !r.old && (r.time - time).abs() < SAME;
            match closest(&mut rows, *time, same) {
                Some(found) => found.old = true,
                None => rows.push(Row {
                    old: true,
                    ..row(*time)
                }),
            }
        }
        for mark in &self.marks {
            let near = |r: &Row| !r.marked && (mark - LATE..=mark + EARLY).contains(&r.time);
            match closest(&mut rows, *mark, near) {
                Some(found) => found.marked = true,
                None => rows.push(Row {
                    marked: true,
                    ..row(*mark)
                }),
            }
        }
        rows.sort_by(|a, b| a.time.total_cmp(&b.time));
        rows
    }
}

fn parts(text: &str, step: f32) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let (mut hits, mut drops) = (Hits::new(), Drops::new());
    let mut steps = 0;
    for (i, line) in text.lines().enumerate() {
        if line == START {
            parts.push(Part::default());
            (hits, drops, steps) = (Hits::new(), Drops::new(), 0);
            continue;
        }
        let wrong = || format!("line {} isn't a note of the music", i + 1);
        let part = parts.last_mut().ok_or_else(wrong)?;
        let now = steps as f32 * step;
        if line == MARK {
            part.marks.push(now);
            continue;
        }
        let mut numbers = line.split(' ').map(|n| n.parse::<u32>().ok());
        let mut next = || numbers.next().flatten();
        let (Some(beat), Some(jump), Some(bass)) = (next(), next(), next()) else {
            // The last line may be cut short if it was killed.
            if i + 1 == text.lines().count() {
                break;
            }
            return Err(wrong());
        };
        hits.begin();
        drops.begin();
        hits.step(beat == 1, jump as f32 * UNIT, bass as f32 * UNIT, step);
        steps += 1;
        part.seconds = steps as f32 * step;
        if hits.dropped {
            part.old.push(now);
        }
        // Older notes don't have the tempo.
        let rest: Vec<f32> = numbers.map_while(|n| Some(n? as f32 * UNIT)).collect();
        let (bands, one) = rest.split_at(rest.len().min(BANDS));
        let one = one.first().copied().filter(|one| *one > 0.0);
        drops.step(bass as f32 * UNIT, above_bass(bands), one, step);
        if let Some(why) = drops.dropped {
            part.new.push((now, why));
        }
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
        for (part, time, marked) in [(&found[0], heard[0], true), (&found[1], heard[1], false)] {
            let all = part.compare();
            assert_eq!(all.len(), 1);
            assert!(all[0].old && all[0].new.is_some() && all[0].marked == marked);
            assert!(
                (all[0].time - time).abs() < 0.05,
                "{} for {time}",
                all[0].time
            );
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
    fn marks_go_with_the_closest_drop() {
        let part = Part {
            seconds: 99.0,
            marks: vec![10.0, 50.0],
            old: vec![7.5, 9.6, 53.0],
            new: vec![(9.7, Reasons::default()), (70.0, Reasons::default())],
        };
        let all = part.compare();
        let all: Vec<_> = all
            .iter()
            .map(|r| (r.time, r.old, r.new.is_some(), r.marked))
            .collect();
        assert_eq!(
            all,
            [
                (7.5, true, false, false),
                (9.7, true, true, true),
                (50.0, false, false, true),
                (53.0, true, false, false),
                (70.0, false, true, false),
            ]
        );
    }
}
