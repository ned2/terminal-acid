//! What was heard lately, and what came of it. The timeline shows it, and whatever
//! saves it one day can read the same log. All times are in samples, so that what
//! happened and the sound it belongs to can't drift apart.

use std::collections::VecDeque;

use crate::audio::{RATE, Source};
use crate::pitches::{Ear, Levels, WINDOW};
use crate::rack::ideas::Wish;

/// Samples that are kept as one slice: 5 ms.
const SLICE: usize = 240;
/// The same for the pitches: 10 ms.
const PITCH: usize = 2 * SLICE;
/// The pitches of a slice are heard in a window around its middle, which reaches this far
/// to both sides of the slice.
const AROUND: usize = (WINDOW - PITCH) / 2;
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

/// Slices of one length, the newest last.
struct Track<T> {
    /// Samples in a slice.
    each: usize,
    /// How many slices to keep.
    keep: usize,
    /// How many there have been, with those that are no longer kept.
    count: u64,
    /// `None` where the sound was lost, as the program was held up.
    slices: VecDeque<Option<T>>,
}

impl<T> Track<T> {
    fn new(seconds: f32, each: usize) -> Self {
        let keep = (seconds * RATE as f32) as usize / each + 1;
        Self {
            each,
            keep,
            count: 0,
            slices: VecDeque::with_capacity(keep + 1),
        }
    }

    /// Where the last slice ends, in samples.
    fn end(&self) -> f64 {
        (self.count * self.each as u64) as f64
    }

    fn push(&mut self, slice: Option<T>) {
        self.slices.push_back(slice);
        self.count += 1;
        if self.slices.len() > self.keep {
            self.slices.pop_front();
        }
    }

    /// What was heard between these two times, but not before `began`. However short the
    /// time is, it has a slice.
    fn range(&self, from: f64, to: f64, began: f64) -> impl Iterator<Item = &T> {
        let each = self.each as f64;
        let place = |at: f64| (at.max(0.0) / each) as u64;
        let (first, last) = (place(from), place(to).max(place(from) + 1));
        let oldest = self.count - self.slices.len() as u64;
        let first = first.max((began / each).ceil() as u64).max(oldest);
        let last = last.min(self.count);
        let places = if from < 0.0 || first >= last {
            0..0
        } else {
            (first - oldest) as usize..(last - oldest) as usize
        };
        self.slices.range(places).flatten()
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
    /// Samples since the start.
    now: f64,
    sound: Track<Slice>,
    pitches: Track<Levels>,
    ear: Ear,
    events: VecDeque<Event>,
    /// When the input that is on now came on, in samples.
    began: f64,
}

impl Log {
    /// Keeps this many seconds.
    pub fn new(seconds: f32, input: Source) -> Self {
        let mut log = Self {
            now: 0.0,
            sound: Track::new(seconds, SLICE),
            pitches: Track::new(seconds, PITCH),
            ear: Ear::new(),
            events: VecDeque::new(),
            began: 0.0,
        };
        log.input(input);
        log
    }

    /// The sound comes from somewhere else now.
    pub fn input(&mut self, source: Source) {
        self.began = self.end();
        self.note(What::Input(source));
    }

    /// Takes in the latest sound, of which so many samples are `fresh`.
    pub fn hear(&mut self, recent: &[f32], fresh: f32) {
        self.now += f64::from(fresh);
        // Cheap microphones are often off centre.
        let middle = recent.iter().sum::<f32>() / recent.len() as f32;
        // Where a time is in `recent`, if it is still there.
        let now = self.now;
        let place = |at: f64| recent.len().checked_sub((now - at).round() as usize);
        while now >= self.sound.end() + SLICE as f64 {
            let from = place(self.sound.end());
            let slice = from.map(|from| Slice::of(&recent[from..from + SLICE], middle));
            self.sound.push(slice);
        }
        while now >= self.pitches.end() + (PITCH + AROUND) as f64 {
            let from = place(self.pitches.end() - AROUND as f64);
            let levels = from.map(|from| self.ear.hear(&recent[from..from + WINDOW], middle));
            self.pitches.push(levels);
        }
        let oldest = now - (self.sound.keep * SLICE) as f64;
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
        self.sound.end()
    }

    /// What was heard between these two times, as one slice. It is at least one of
    /// those that are kept, however short the time is.
    pub fn between(&self, from: f64, to: f64) -> Option<Slice> {
        let mut all = self.sound.range(from, to, self.began);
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

    /// How loud each pitch was at its loudest between these two times.
    pub fn pitches_between(&self, from: f64, to: f64) -> Option<Levels> {
        // They come a moment after the sound. Until then, the last ones stand for them.
        let from = from.min(self.pitches.end() - PITCH as f64);
        let mut all = self.pitches.range(from, to, self.began);
        let mut loudest = *all.next()?;
        for levels in all {
            for (l, level) in loudest.iter_mut().zip(levels) {
                *l = (*l).max(*level);
            }
        }
        Some(loudest)
    }

    /// What has happened since this input came on, the oldest first.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(|e| e.at >= self.began)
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
        let clicks: Vec<u64> = (0..log.sound.count)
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

    /// Plays this, in frames of so many samples.
    fn play(frames: &[usize], sound: impl Fn(usize) -> f32) -> Log {
        let mut log = log();
        let mut heard = 0;
        for fresh in frames.iter().cycle() {
            heard += fresh;
            let recent: Vec<f32> = (0..8192)
                .map(|i| (heard + i).checked_sub(8192).map_or(0.0, &sound))
                .collect();
            log.hear(&recent, *fresh as f32);
            if heard > 3 * RATE as usize {
                break;
            }
        }
        log
    }

    /// A burst of 1 kHz every half second, 20 ms long.
    fn bursts(i: usize) -> f32 {
        let on = i % 24_000 < 960;
        if on { (i as f32 * 0.131).sin() } else { 0.0 }
    }

    #[test]
    fn pitches_line_up_with_the_sound() {
        let log = play(&[700, 801, 1600, 333], bursts);
        for burst in 1..6 {
            let middle = (burst * 24_000 + 480) as f64;
            // Slices of 10 ms around it.
            let loud = |i: &i32| {
                let from = middle + f64::from(*i) * 480.0;
                *log.pitches_between(from, from + 1.0)
                    .unwrap()
                    .iter()
                    .max()
                    .unwrap()
            };
            let loudest = (-10..=10).max_by_key(loud).unwrap();
            assert!((-1..=1).contains(&loudest), "{burst}: {loudest}");
            assert!(loud(&-5) < loud(&0) - 60 && loud(&5) < loud(&0) - 60);
        }
    }

    #[test]
    fn frames_of_any_length_hear_the_same() {
        let logs = [1600, 800, 333].map(|fresh| play(&[fresh], bursts));
        for slice in 0..290 {
            let at = f64::from(slice * 480);
            let [a, b, c] = [0, 1, 2].map(|i| logs[i].pitches_between(at, at + 1.0).unwrap());
            for (a, others) in a.iter().zip(b.iter().zip(&c)) {
                // Quieter than -50 dB hardly matters.
                let near = |b: &u8| (*a).max(130).abs_diff((*b).max(130)) <= 2;
                assert!(near(others.0) && near(others.1), "{slice}");
            }
        }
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
        let heard = |t: f64| {
            let t = t * f64::from(RATE);
            log.pitches_between(t, t + 480.0).is_some()
        };
        assert!(heard(0.05) && !heard(0.5) && heard(1.05));
        // A short stall loses nothing.
        let mut held_up = Log::new(10.0, Source::Demo);
        (0..20).for_each(|_| held_up.hear(&wave, 0.12 * SECOND));
        assert!(held_up.pitches.slices.iter().all(Option::is_some));
        // Neither before the start nor after the end.
        assert!(log.between(-10.0, 0.0).is_none() && at(1.2).is_none());
        // A night of it does no harm.
        log.hear(&wave, SECOND * 1e4);
        assert_eq!(log.sound.slices.len(), log.sound.keep);
        assert_eq!(log.pitches.slices.len(), log.pitches.keep);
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
        let end = log.end();
        assert!(log.between(end - 1000.0, end).is_none());
        assert!(log.pitches_between(end - 1000.0, end).is_none());
        // It is only hidden.
        assert_eq!(log.events.len(), 2);
    }
}
