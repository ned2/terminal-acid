//! What was heard lately, and what came of it. The timeline shows it, and whatever
//! saves it one day can read the same log. All times are in samples, so that what
//! happened and the sound it belongs to can't drift apart.

use std::collections::VecDeque;

use crate::audio::{RATE, Source};
use crate::rack::ideas::Wish;

/// Samples that are kept as one slice: 5 ms.
const SLICE: usize = 240;
/// A beat is reported for a few frames in a row. Anything that the same trigger hears
/// within so many seconds is still that beat.
const SAME: f64 = 0.1;
/// You may take a while over a change, such as when you drag a slider.
const BUSY: f64 = 1.0;

/// What is left of the sound in a short time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Slice {
    pub low: f32,
    pub high: f32,
    /// The average of the squares.
    pub power: f32,
}

impl Slice {
    fn of(samples: &[f32], middle: f32) -> Self {
        let samples = || samples.iter().map(|s| s - middle);
        Self {
            low: samples().fold(f32::MAX, f32::min),
            high: samples().fold(f32::MIN, f32::max),
            power: samples().map(|s| s * s).sum::<f32>() / samples().len() as f32,
        }
    }
}

/// Why a trigger let something go by.
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code, reason = "how long is for when this is saved")]
pub enum Why {
    /// The trigger is off.
    Off,
    AutoOff,
    /// A menu is open, or you are dragging a slider.
    Paused,
    /// Another change was first.
    Late,
    /// You have just changed something. Triggers wait for so many seconds more.
    You(f32),
    /// The patch has just changed.
    Resting(f32),
    /// There was nothing ready to change to.
    NoIdea,
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code, reason = "the details are for when this is saved")]
pub enum What {
    /// From here on, the sound comes from this.
    Input(Source),
    /// You have changed the patch.
    You,
    /// A trigger has changed the patch.
    Fired(usize, Wish),
    /// A trigger has heard what it listens for, but did nothing.
    Passed(usize, Why),
}

impl What {
    fn trigger(self) -> Option<usize> {
        match self {
            What::Fired(i, _) | What::Passed(i, _) => Some(i),
            What::Input(_) | What::You => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Event {
    /// Samples since the start.
    pub at: f64,
    pub what: What,
}

pub struct Log {
    /// How many slices to keep.
    keep: usize,
    /// Samples since the start.
    now: f64,
    /// How many slices there have been, with those that are no longer kept.
    count: u64,
    /// `None` where the sound was lost, as the program was held up.
    slices: VecDeque<Option<Slice>>,
    events: VecDeque<Event>,
    /// The first slice from the input that is on now.
    began: u64,
}

impl Log {
    /// Keeps this many seconds.
    pub fn new(seconds: f32, input: Source) -> Self {
        let mut log = Self {
            keep: (seconds * RATE as f32) as usize / SLICE + 1,
            now: 0.0,
            count: 0,
            slices: VecDeque::new(),
            events: VecDeque::new(),
            began: 0,
        };
        log.input(input);
        log
    }

    /// The sound comes from somewhere else now.
    pub fn input(&mut self, source: Source) {
        self.began = self.count;
        self.note(What::Input(source));
    }

    /// Takes in the latest sound, of which so many samples are `fresh`.
    pub fn hear(&mut self, recent: &[f32], fresh: f32) {
        self.now += f64::from(fresh);
        // Cheap microphones are often off centre.
        let middle = recent.iter().sum::<f32>() / recent.len() as f32;
        while self.now >= ((self.count + 1) * SLICE as u64) as f64 {
            let back = (self.now - self.end()).round() as usize;
            let from = recent.len().checked_sub(back);
            let slice = from.map(|from| Slice::of(&recent[from..from + SLICE], middle));
            self.slices.push_back(slice);
            self.count += 1;
            if self.slices.len() > self.keep {
                self.slices.pop_front();
            }
        }
        let oldest = self.now - (self.keep * SLICE) as f64;
        while self.events.front().is_some_and(|e| e.at < oldest) {
            self.events.pop_front();
        }
    }

    /// Writes down what has just happened.
    pub fn note(&mut self, what: What) {
        let trigger = what.trigger();
        let gap = match what {
            What::Input(_) => 0.0,
            What::You => BUSY,
            What::Fired(..) | What::Passed(..) => SAME,
        };
        let after = self.now - gap * f64::from(RATE);
        let same = |e: &&mut Event| match trigger {
            Some(_) => e.what.trigger() == trigger,
            None => e.what == what,
        };
        let mut lately = self.events.iter_mut().rev().take_while(|e| e.at > after);
        match lately.find(same) {
            // It may fire a moment after it first heard the beat.
            Some(e) if matches!(what, What::Fired(..)) => e.what = what,
            Some(_) => {}
            None => self.events.push_back(Event { at: self.now, what }),
        }
    }

    /// Where the last slice ends, in samples.
    pub fn end(&self) -> f64 {
        (self.count * SLICE as u64) as f64
    }

    /// What was heard between these two times, as one slice. It is at least one of
    /// those that are kept, however short the time is.
    pub fn between(&self, from: f64, to: f64) -> Option<Slice> {
        let place = |at: f64| (at.max(0.0) / SLICE as f64) as u64;
        let (first, last) = (place(from), place(to).max(place(from) + 1));
        let oldest = self.count - self.slices.len() as u64;
        let first = first.max(self.began).max(oldest);
        let last = last.min(self.count);
        if from < 0.0 || first >= last {
            return None;
        }
        let places = (first - oldest) as usize..(last - oldest) as usize;
        let mut all = self.slices.range(places).flatten();
        let start = *all.next()?;
        let (sum, count) = all.fold((start, 1.0), |(sum, count), s| {
            let sum = Slice {
                low: sum.low.min(s.low),
                high: sum.high.max(s.high),
                power: sum.power + s.power,
            };
            (sum, count + 1.0)
        });
        Some(Slice {
            power: sum.power / count,
            ..sum
        })
    }

    /// What has happened since this input came on, the oldest first.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        let began = (self.began * SLICE as u64) as f64;
        self.events.iter().filter(move |e| e.at >= began)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: f32 = RATE as f32;

    fn log() -> Log {
        Log::new(10.0, Source::Demo)
    }

    #[test]
    fn slices_stay_where_they_were_heard() {
        // Uneven frames, and a click every half second.
        let click = |i: usize| if i.is_multiple_of(24_000) { 1.0 } else { 0.0 };
        let mut log = log();
        let mut heard = 0;
        for fresh in [700usize, 801, 1600, 333].iter().cycle().take(800) {
            heard += fresh;
            let recent: Vec<f32> = (0..8192)
                .map(|i| (heard + i).checked_sub(8192).map_or(0.0, click))
                .collect();
            log.hear(&recent, *fresh as f32);
        }
        assert!(log.end() <= heard as f64 && log.end() > (heard - SLICE) as f64);
        let clicks: Vec<u64> = (0..log.count)
            .filter(|i| {
                let from = (i * SLICE as u64) as f64;
                let slice = log.between(from, from + SLICE as f64);
                slice.is_some_and(|s| s.high > 0.9)
            })
            .collect();
        // Every 100 slices, and only the last ten seconds.
        assert!((20..=21).contains(&clicks.len()), "{clicks:?}");
        assert!(clicks.iter().all(|i| i % 100 == 0), "{clicks:?}");
    }

    #[test]
    fn what_was_lost_is_a_gap() {
        let mut log = log();
        let wave: Vec<f32> = (0..8192).map(|i| 0.3 + [0.5, -0.5][i % 2]).collect();
        log.hear(&wave, SECOND / 10.0);
        log.hear(&wave, SECOND);
        let at = |t: f64| log.between(t * f64::from(RATE), (t + 0.01) * f64::from(RATE));
        // Centred, as the 0.3 is the microphone's fault.
        let s = at(0.05).unwrap();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(s.low, -0.5) && near(s.high, 0.5) && near(s.power, 0.25));
        assert!(at(0.5).is_none() && at(1.05).is_some());
        // Neither before the start nor after the end.
        assert!(log.between(-10.0, 0.0).is_none() && at(1.2).is_none());
        // A night of it does no harm.
        log.hear(&wave, SECOND * 1e4);
        assert_eq!(log.slices.len(), log.keep);
    }

    #[test]
    fn a_beat_is_noted_once_for_each_trigger() {
        let mut log = log();
        let frame = |log: &mut Log, what: &[What]| {
            log.hear(&[0.0; 8192], SECOND / 60.0);
            what.iter().for_each(|w| log.note(*w));
        };
        let (hit, beat) = (What::Passed(1, Why::Off), What::Passed(2, Why::Off));
        frame(&mut log, &[hit, beat]);
        frame(&mut log, &[hit, beat]);
        // It fires late, and then it rests.
        frame(&mut log, &[What::Fired(1, Wish::Mutate), beat]);
        frame(&mut log, &[What::Passed(1, Why::Resting(10.0)), beat]);
        let what: Vec<What> = log.events().map(|e| e.what).collect();
        let start = What::Input(Source::Demo);
        assert_eq!(what, [start, What::Fired(1, Wish::Mutate), beat]);
        // The next beat.
        (0..12).for_each(|_| frame(&mut log, &[]));
        frame(&mut log, &[hit]);
        assert_eq!(log.events().count(), 4);
        // Dragging a slider is a change now and then, not sixty a second.
        (0..120).for_each(|_| frame(&mut log, &[What::You]));
        let yours = log.events().filter(|e| e.what == What::You).count();
        assert!((1..=3).contains(&yours), "{yours}");
    }

    #[test]
    fn forgets_what_is_old_and_what_another_input_heard() {
        let mut log = log();
        log.note(What::You);
        log.hear(&[0.0; 8192], SECOND * 5.0);
        log.note(What::You);
        log.hear(&[0.0; 8192], SECOND * 6.0);
        assert_eq!(log.events().count(), 1);
        log.input(Source::Mic);
        let what: Vec<What> = log.events().map(|e| e.what).collect();
        assert_eq!(what, [What::Input(Source::Mic)]);
        assert!(log.between(log.end() - 1000.0, log.end()).is_none());
        // It is only hidden.
        assert_eq!(log.events.len(), 2);
    }
}
