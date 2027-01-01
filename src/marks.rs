//! Notes of what the music did and where you heard it drop, to check the drop
//! detector against. They hold how loud each band of pitches was, not the sound.

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::hits::Hits;

/// Begins each part that has nothing to do with what came before it.
const START: &str = "start";
const MARK: &str = "drop";
/// Loudness is written as whole numbers of this size.
const UNIT: f32 = 1e-6;
/// You may press the key this many seconds before the drop, or after it.
const EARLY: f32 = 1.0;
const LATE: f32 = 3.0;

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
    /// got, how loud the bass is, and all the bands.
    pub fn step(&mut self, beat: bool, jump: f32, bass: f32, bands: &[f32]) {
        let mut line = String::from(if beat { "1" } else { "0" });
        for size in [jump, bass].iter().chain(bands) {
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

/// Plays the notes to the drop detector, and lists how it did.
pub fn check(path: &Path, step: f32) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut report = String::new();
    let mut totals = [0; 3];
    for part in parts(&text, step)? {
        if part.seconds < 1.0 {
            continue;
        }
        report += &format!("{} of music\n", clock(part.seconds));
        for (time, what) in part.compare() {
            totals[what as usize] += 1;
            let what = ["caught", "missed", "not marked"][what as usize];
            report += &format!("  {}  {what}\n", clock(time));
        }
    }
    let [caught, missed, extra] = totals;
    Ok(report + &format!("{caught} caught, {missed} missed, {extra} not marked"))
}

fn clock(seconds: f32) -> String {
    format!("{}:{:04.1}", seconds as u32 / 60, seconds % 60.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Found {
    Caught,
    Missed,
    Extra,
}

#[derive(Default)]
struct Part {
    seconds: f32,
    marks: Vec<f32>,
    drops: Vec<f32>,
}

impl Part {
    /// Each drop that was marked or detected, in order.
    fn compare(&self) -> Vec<(f32, Found)> {
        let mut drops = self.drops.clone();
        let mut all = Vec::new();
        for mark in &self.marks {
            let near = |d: &f32| (mark - LATE..=mark + EARLY).contains(d);
            // The closest, if there are several.
            let found = (0..drops.len())
                .filter(|i| near(&drops[*i]))
                .min_by(|a, b| {
                    (drops[*a] - mark)
                        .abs()
                        .total_cmp(&(drops[*b] - mark).abs())
                });
            all.push(match found {
                Some(i) => (drops.remove(i), Found::Caught),
                None => (*mark, Found::Missed),
            });
        }
        all.extend(drops.iter().map(|d| (*d, Found::Extra)));
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    }
}

fn parts(text: &str, step: f32) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let mut hits = Hits::new();
    let mut steps = 0;
    for (i, line) in text.lines().enumerate() {
        if line == START {
            parts.push(Part::default());
            (hits, steps) = (Hits::new(), 0);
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
        hits.step(beat == 1, jump as f32 * UNIT, bass as f32 * UNIT, step);
        steps += 1;
        part.seconds = steps as f32 * step;
        if hits.dropped {
            part.drops.push(now);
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
        for (part, (time, what)) in found
            .iter()
            .zip([(heard[0], Found::Caught), (heard[1], Found::Extra)])
        {
            let all = part.compare();
            assert_eq!((all.len(), all[0].1), (1, what));
            assert!((all[0].0 - time).abs() < 0.05, "{} for {time}", all[0].0);
        }
        let report = check(&path, STEP).unwrap();
        assert!(
            report.ends_with("1 caught, 0 missed, 1 not marked"),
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
            drops: vec![7.5, 9.6, 53.0],
        };
        let all = part.compare();
        use Found::*;
        assert_eq!(
            all,
            [(7.5, Extra), (9.6, Caught), (50.0, Missed), (53.0, Extra)]
        );
    }
}
