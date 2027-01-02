//! The tempo, and where in the beat the music is. It looks for the spacing at
//! which the sound keeps rising, and keeps its own count in time with that, so
//! it knows when the next beat is due and can go on through a short gap.

use crate::beat::STEP;

/// Seconds of sound that the tempo is worked out from, and the least it needs.
const MEMORY: f32 = 8.0;
const LEAST: f32 = 3.0;
/// Seconds that the place in the beat is worked out from, which is sooner known.
const RECENT: f32 = 6.0;
const SOON: f32 = 1.2;
/// Steps between one look and the next, about an eighth of a second.
const LOOK: usize = 12;
/// The tempos to choose from, each a hundredth faster than the last.
const SLOWEST: f32 = 60.0;
const FINER: f32 = 1.01;
const TEMPOS: usize = 122;
/// Music is mostly around this tempo, give or take so many doublings. This
/// settles whether to count every beat or every other one.
const MIDDLE: f32 = 125.0;
const SPREAD: f32 = 0.8;
/// How likely the music is to go over to any other tempo from one look to the next.
const JUMP: f32 = 0.002;
/// What a tempo is given for nothing, so that one bad look doesn't rule it out.
const CHANCE: f32 = 0.01;
/// Parts of a beat to tell apart.
const PARTS: usize = 48;
/// The beat stays where it is unless another place fits this much better.
const BETTER: f32 = 1.6;
/// How much of an error is put right at each look.
const STEER: f32 = 0.25;
/// Seconds in which most of an error in what is shown is put right.
const EASE: f32 = 0.25;
/// Seconds after a beat that its rise shows.
const LAG: f32 = 0.022;
/// Seconds without anything like the usual rises, for it to be a gap.
const GAP: f32 = 1.5;
/// It has to be this sure for there to be a tempo at all.
const SHOWN: f32 = 0.3;
/// Beats to go on for in a gap, and to fade over after that.
const HOLD: f32 = 8.0;
const FADE: f32 = 4.0;
/// Beats after which the clock for the shaders starts again. Most whole numbers of
/// beats up to 16 fit into it.
const LAP: f64 = 960.0;
/// Rises smaller than this are only the wavering of a held note.
const FAINT: f32 = 0.15;

pub struct Tempo {
    /// How much the sound rose at each step, the newest last.
    rises: Vec<f32>,
    /// The average lately, which is taken off them.
    average: f32,
    /// How big they usually get.
    usual: f32,
    /// Seconds since there was one like that, and since the last gap.
    quiet: f32,
    going: f32,
    /// Seconds of gaps since there last was a steady beat. A lone sound doesn't
    /// start this again.
    lapse: f32,
    /// How likely each tempo is, adding up to 1.
    odds: Vec<f32>,
    /// Steps in a beat.
    period: f32,
    /// Beats so far, with the part of the one that is going on.
    count: f64,
    /// The same, but going on evenly from frame to frame.
    shown: f64,
    /// What is still to be added to that, to be in time.
    owed: f32,
    /// The same as `shown`, but it never jumps, and starts again after `LAP`.
    clock: f64,
    /// How many beats make a bar, and how many of them a bar begins early.
    bar_beats: f64,
    early: f64,
    /// Whether it is in time yet.
    locked: bool,
    sure: f32,
    until_look: usize,
}

impl Tempo {
    pub fn new() -> Self {
        Self {
            rises: Vec::new(),
            average: 0.0,
            usual: 0.0,
            quiet: 0.0,
            going: 0.0,
            lapse: 0.0,
            odds: vec![1.0 / TEMPOS as f32; TEMPOS],
            period: 60.0 / 120.0 / STEP,
            count: 0.0,
            shown: 0.0,
            owed: 0.0,
            clock: 0.0,
            bar_beats: 4.0,
            early: 0.0,
            locked: false,
            sure: 0.0,
            until_look: LOOK,
        }
    }

    /// From 0 to 1, how sure it is that there is a steady beat.
    pub fn sure(&self) -> f32 {
        let over = self.lapse / (self.period * STEP) - HOLD;
        self.sure * (1.0 - over / FADE).clamp(0.0, 1.0)
    }

    /// Seconds in a beat, if there is a steady one.
    pub fn beat(&self) -> Option<f32> {
        (self.sure() > SHOWN).then_some(self.period * STEP)
    }

    /// Beats a minute.
    pub fn bpm(&self) -> Option<f32> {
        self.beat().map(|seconds| 60.0 / seconds)
    }

    /// Swells into each beat and out of it again, from 0 to 1. Still if there is
    /// no steady beat.
    pub fn pulse(&self) -> f32 {
        self.swell(self.shown)
    }

    /// The same, but once in a bar.
    pub fn bar(&self) -> f32 {
        self.swell(self.in_bar())
    }

    /// How many bars there have been.
    fn in_bar(&self) -> f64 {
        (self.shown + self.early) / self.bar_beats
    }

    /// Makes bars so many beats long. The one that is going on stays about as far as it
    /// is, but bars always begin on a beat.
    pub fn set_bar(&mut self, beats: f32) {
        let beats = f64::from(beats);
        if beats != self.bar_beats {
            let part = self.in_bar().fract();
            self.bar_beats = beats;
            self.early = (part * beats - self.shown).round();
        }
    }

    /// Beats so far, with the part of the one that is going on. It goes on at the
    /// last tempo if there is no beat, and only ever a little faster or slower.
    pub fn clock(&self) -> f32 {
        self.clock as f32
    }

    fn swell(&self, turns: f64) -> f32 {
        let part = turns.fract() as f32;
        let strength = ((self.sure() - SHOWN) / (1.0 - SHOWN)).max(0.0);
        strength * (0.5 + 0.5 * (std::f32::consts::TAU * part).cos())
    }

    /// Goes on to the next frame, after so many seconds. The count is ahead at times
    /// and behind at others, as it goes up a step at a time and the sound comes in
    /// chunks. `more` is how many steps of sound have not been counted yet.
    pub fn follow(&mut self, dt: f32, more: f32) {
        let on = dt / (self.period * STEP);
        self.show(dt, on, more);
        // A new beat may start anywhere, so this has to get there. How many bars it
        // was doesn't matter.
        let on = f64::from(on);
        let gap = self.shown - self.clock - on;
        let gap = gap - 4.0 * (gap / 4.0).round();
        self.clock = (self.clock + on + gap.clamp(-0.8 * on, 2.0 * on)).rem_euclid(LAP);
    }

    fn show(&mut self, dt: f32, on: f32, more: f32) {
        self.shown += f64::from(on);
        let heard = self.count + f64::from(more / self.period);
        let error = (heard - self.shown) as f32;
        if error.abs() > 1.0 {
            self.shown = heard;
            return;
        }
        let part = 1.0 - (-dt / EASE).exp();
        self.shown += f64::from((part * error).clamp(-0.8 * on, on));
    }

    /// `rise` is how much louder it just got, on average over the pitches.
    pub fn step(&mut self, rise: f32) {
        self.average += (rise - self.average) * (STEP / 0.5);
        let rise = (rise - self.average).max(0.0);
        let most = (MEMORY / STEP) as usize;
        if self.rises.len() >= 2 * most {
            self.rises.drain(..most);
        }
        self.rises.push(rise);

        self.usual = (self.usual * (-STEP / 6.0).exp()).max(rise);
        self.going += STEP;
        let before = self.quiet;
        self.quiet += STEP;
        if self.quiet > GAP {
            // All of it, once it turns out to be a gap.
            self.lapse += if before > GAP { STEP } else { self.quiet };
        }
        if rise > 0.35 * self.usual && rise > 0.5 * FAINT {
            if self.quiet > GAP {
                self.going = 0.0;
            }
            self.quiet = 0.0;
        }

        if self.sure > 0.0 && self.sure() == 0.0 {
            self.forget();
        }

        // Put it right a little at a time, and never by going back.
        let one = 1.0 / self.period;
        let more = (self.owed / LOOK as f32).clamp(-0.8 * one, one);
        self.owed -= more;
        self.count += f64::from(one + more);

        self.until_look -= 1;
        if self.until_look == 0 {
            self.until_look = LOOK;
            if self.quiet <= GAP {
                self.look();
            }
        }
    }

    /// The music has stopped, so what comes next may be something else.
    fn forget(&mut self) {
        self.sure = 0.0;
        self.lapse = 0.0;
        self.locked = false;
        self.owed = 0.0;
        self.odds.fill(1.0 / TEMPOS as f32);
    }

    /// The rises of the last so many seconds, but none from before a gap.
    fn last(&self, seconds: f32) -> &[f32] {
        let steps = (seconds.min(self.going) / STEP) as usize;
        &self.rises[self.rises.len().saturating_sub(steps)..]
    }

    fn look(&mut self) {
        let mut fit = None;
        if self.going >= LEAST {
            let fits = fits(self.last(MEMORY));
            let best = self.choose(&fits);
            fit = Some(fits[best]);
        }
        if self.going < SOON {
            return;
        }
        let (part, catch) = self.place();
        let now = self.count.fract() as f32;
        let error = (part - now + 0.5).rem_euclid(1.0) - 0.5;
        if self.locked {
            self.owed = STEER * error;
        } else if fit.is_some() {
            self.count += f64::from(error.rem_euclid(1.0));
            self.shown = self.count;
            self.owed = 0.0;
            self.locked = true;
        }
        let Some(fit) = fit else { return };
        let mut loud: Vec<f32> = self.last(MEMORY).to_vec();
        loud.sort_by(|a, b| b.total_cmp(a));
        loud.truncate((loud.len() / 50).max(1));
        let loud = loud.iter().sum::<f32>() / loud.len() as f32;
        let sure = ((fit - 0.1) / 0.2).clamp(0.0, 1.0)
            * ((catch - 1.3) / 0.9).clamp(0.0, 1.0)
            * ((loud / FAINT - 1.0) * 2.0).clamp(0.0, 1.0);
        if sure > SHOWN {
            // The beat is back, so go on from what is left.
            self.sure = self.sure();
            self.lapse = 0.0;
        }
        self.sure += (sure - self.sure) * (1.0 - (-(LOOK as f32) * STEP / 1.0).exp());
        if self.sure < 0.05 {
            self.locked = false; // it may as well start anywhere
        }
    }

    /// Takes in how well each tempo fits, and returns which is the likeliest.
    fn choose(&mut self, fits: &[f32]) -> usize {
        let old = &self.odds;
        let at = |i: isize| {
            usize::try_from(i)
                .ok()
                .and_then(|i| old.get(i))
                .unwrap_or(&0.0)
        };
        let mut odds: Vec<f32> = (0..TEMPOS as isize)
            .map(|i| {
                let near =
                    0.4 * at(i) + 0.2 * (at(i - 1) + at(i + 1)) + 0.1 * (at(i - 2) + at(i + 2));
                let away = (bpm(i as usize) / MIDDLE).log2() / SPREAD;
                let prior = (-0.5 * away * away).exp();
                (near + JUMP / TEMPOS as f32) * (fits[i as usize] * prior + CHANCE)
            })
            .collect();
        let total: f32 = odds.iter().sum();
        odds.iter_mut().for_each(|o| *o /= total);
        let best = (0..TEMPOS)
            .max_by(|a, b| odds[*a].total_cmp(&odds[*b]))
            .unwrap_or(0);
        // Between two of them, by how well those around it fit.
        let mut exact = best as f32;
        if best > 0 && best + 1 < TEMPOS {
            let (a, b, c) = (odds[best - 1].ln(), odds[best].ln(), odds[best + 1].ln());
            let bend = a - 2.0 * b + c;
            if bend < -1e-6 {
                exact += (0.5 * (a - c) / bend).clamp(-0.5, 0.5);
            }
        }
        self.odds = odds;
        let period = 60.0 / (SLOWEST * FINER.powf(exact)) / STEP;
        if (period / self.period - 1.0).abs() > 0.04 {
            self.period = period;
            self.locked = false;
        } else {
            self.period += (period - self.period) * 0.3;
        }
        best
    }

    /// How far into a beat it is now, from 0 to 1, and how much more the sound
    /// rises on the beat than on average.
    fn place(&self) -> (f32, f32) {
        let folded = fold(self.last(RECENT), self.period, |ago| (-ago / 3.0).exp());
        let average = folded.iter().sum::<f32>() / PARTS as f32;
        let late = LAG / STEP / self.period;
        let due = ((self.count.fract() as f32 - late) * PARTS as f32).rem_euclid(PARTS as f32);
        let best = (0..PARTS)
            .max_by(|a, b| folded[*a].total_cmp(&folded[*b]))
            .unwrap_or(0);
        let away = |i: usize| {
            let d = (i as f32 - due).abs();
            d.min(PARTS as f32 - d)
        };
        let near = (0..PARTS)
            .filter(|i| away(*i) <= 0.15 * PARTS as f32)
            .max_by(|a, b| folded[*a].total_cmp(&folded[*b]))
            .unwrap_or(best);
        let stay = self.locked && folded[near] * BETTER >= folded[best];
        let i = if stay { near } else { best };
        // Between parts.
        let (a, b, c) = (
            folded[(i + PARTS - 1) % PARTS],
            folded[i],
            folded[(i + 1) % PARTS],
        );
        let bend = a - 2.0 * b + c;
        let off = if bend < -1e-9 {
            (0.5 * (a - c) / bend).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let part = ((i as f32 + off) / PARTS as f32 + late).rem_euclid(1.0);
        (part, folded[i] / average.max(1e-9))
    }
}

fn bpm(i: usize) -> f32 {
    SLOWEST * FINER.powf(i as f32)
}

/// Lays the rises over each other, a beat at a time. Part 0 is for those that
/// were a whole number of beats ago. `weight` is how much one counts that was so
/// many seconds ago.
fn fold(rises: &[f32], period: f32, weight: impl Fn(f32) -> f32) -> [f32; PARTS] {
    let mut parts = [0.0; PARTS];
    for (ago, rise) in rises.iter().rev().enumerate() {
        let at = (ago as f32 / period).fract() * PARTS as f32;
        let share = at.fract();
        let rise = rise * weight(ago as f32 * STEP);
        parts[at as usize % PARTS] += rise * (1.0 - share);
        parts[(at as usize + 1) % PARTS] += rise * share;
    }
    // A step is longer than a part, so there are gaps.
    let old = parts;
    let at = |i: usize, by: usize| old[(i + PARTS + by - 2) % PARTS];
    std::array::from_fn(|i| {
        (at(i, 0) + 2.0 * at(i, 1) + 3.0 * at(i, 2) + 2.0 * at(i, 3) + at(i, 4)) / 9.0
    })
}

/// How well each tempo fits, from 0 to about 1.
fn fits(rises: &[f32]) -> Vec<f32> {
    let n = rises.len();
    // Two hits a step apart are as good as together.
    let at = |i: usize| rises[i.min(n - 1)];
    let soft: Vec<f32> = (0..n)
        .map(|i| 0.25 * at(i.saturating_sub(1)) + 0.5 * at(i) + 0.25 * at(i + 1))
        .collect();
    let mean = soft.iter().sum::<f32>() / n as f32;
    let soft: Vec<f32> = soft.iter().map(|s| s - mean).collect();
    let all = soft.iter().map(|s| s * s).sum::<f32>() / n as f32;
    if all < 1e-9 {
        return vec![0.0; TEMPOS];
    }
    // How alike it is to itself so many steps ago.
    let least = (1.0 / STEP) as usize;
    let alike: Vec<f32> = (0..n.saturating_sub(least))
        .map(|lag| {
            let same: f32 = soft[lag..].iter().zip(&soft).map(|(a, b)| a * b).sum();
            (same / (n - lag) as f32 / all).clamp(0.0, 1.0)
        })
        .collect();
    (0..TEMPOS)
        .map(|i| {
            let period = 60.0 / bpm(i) / STEP;
            let (mut total, mut count) = (0.0, 0);
            for beats in 1..=4 {
                let lag = beats as f32 * period;
                let Some(pair) = alike.get(lag as usize..lag as usize + 2) else {
                    break;
                };
                let same = pair[0] + (pair[1] - pair[0]) * lag.fract();
                total += same.max(1e-3).ln();
                count += 1;
            }
            if count < 2 {
                return 0.0;
            }
            // Three beats in the time of four also repeat, but then the hits
            // are all over the place.
            let folded = fold(rises, period, |_| 1.0);
            let most = folded.iter().fold(0f32, |m, p| m.max(*p));
            let catch = most * PARTS as f32 / folded.iter().sum::<f32>().max(1e-9);
            (total / count as f32).exp() * (catch / 6.0).min(1.0).powi(2)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::audio::{Analyser, BUFFER, Levels, RATE};
    use std::f32::consts::TAU;

    fn noise(i: usize) -> f32 {
        let n = (i as u32).wrapping_mul(2_654_435_761);
        let n = (n ^ (n >> 15)).wrapping_mul(2_246_822_519);
        ((n ^ (n >> 13)) as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Adds a drum to the sound, starting at so many seconds.
    fn drum(out: &mut [f32], at: f32, kind: char, volume: f32) {
        let start = (at * RATE as f32) as usize;
        for (i, o) in out
            .iter_mut()
            .skip(start)
            .take(RATE as usize / 3)
            .enumerate()
        {
            let t = i as f32 / RATE as f32;
            *o += volume
                * match kind {
                    'k' => {
                        0.7 * (TAU * (50.0 * t + 1.5 * (1.0 - (-t * 40.0).exp()))).sin()
                            * (-t * 10.0).exp()
                    }
                    's' => (0.3 * noise(i) + 0.2 * (TAU * 190.0 * t).sin()) * (-t * 18.0).exp(),
                    _ => 0.12 * (noise(i) - noise(i + 1)) * (-t * 60.0).exp(),
                };
        }
    }

    /// One bar of each, in sixteenths.
    const HOUSE: [&str; 3] = ["k...k...k...k...", "....s.......s...", "..h...h...h...h."];
    const ROCK: [&str; 3] = ["k.......k.k.....", "....s.......s...", "h.h.h.h.h.h.h.h."];
    const BROKEN: [&str; 3] = ["k..k..k...k.....", "....s.......s...", "hhhhhhhhhhhhhhhh"];
    const JUNGLE: [&str; 3] = ["k.........k.....", "....s.......s...", "h.h.h.h.h.h.h.h."];

    /// Plays drums from one time to another. `bpm` may depend on the beat.
    fn groove(
        out: &mut [f32],
        from: f32,
        to: f32,
        bar: [&str; 3],
        bpm: impl Fn(f32) -> f32,
    ) -> Vec<f32> {
        let (mut t, mut beats) = (from, Vec::new());
        for i in 0.. {
            if t >= to {
                break;
            }
            if i % 4 == 0 {
                beats.push(t);
            }
            for (line, kind) in bar.iter().zip("ksh".chars()) {
                if line.as_bytes()[i % 16] != b'.' {
                    drum(out, t, kind, 1.0);
                }
            }
            t += 15.0 / bpm(t);
        }
        beats
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * RATE as f32) as usize]
    }

    fn listen(sound: &[f32], fps: f32) -> Vec<(f32, Levels)> {
        let mut played = vec![0.0; BUFFER];
        played.extend(sound);
        let mut a = Analyser::new();
        let mut film = Vec::new();
        let mut at = 0;
        for frame in 1.. {
            let now = (frame as f32 / fps * RATE as f32) as usize;
            if now + BUFFER > played.len() {
                break;
            }
            let heard = &played[now..now + BUFFER];
            film.push((
                now as f32 / RATE as f32,
                a.listen(heard, (now - at) as f32, 1.0 / fps),
            ));
            at = now;
        }
        film
    }

    /// The tempo that was shown at some time, or 0.
    fn bpm_at(film: &[(f32, Levels)], t: f32) -> f32 {
        let at = film.partition_point(|f| f.0 < t);
        film[at].1.bpm.unwrap_or(0.0)
    }

    fn close(a: f32, b: f32) -> bool {
        (a / b - 1.0).abs() < 0.015
    }

    /// How far the peaks of the pulse are from the nearest beats, in seconds.
    fn errors(film: &[(f32, Levels)], beats: &[f32], from: f32, to: f32) -> Vec<f32> {
        film.windows(3)
            .filter(|w| (from..to).contains(&w[1].0) && w[1].1.pulse > 0.2)
            .filter(|w| w[1].1.pulse > w[0].1.pulse && w[1].1.pulse >= w[2].1.pulse)
            .map(|w| {
                let away = beats.iter().map(|b| (w[1].0 - b).abs());
                away.fold(f32::MAX, f32::min)
            })
            .collect()
    }

    #[test]
    fn finds_the_tempo_and_the_beat() {
        for (bar, bpm) in [
            (HOUSE, 72.0),
            (HOUSE, 120.0),
            (HOUSE, 128.0),
            (ROCK, 95.0),
            (ROCK, 140.0),
            (BROKEN, 105.0),
            (BROKEN, 174.0),
            (JUNGLE, 160.0),
        ] {
            for (fps, volume) in [(30.0, 1.0), (60.0, 0.05)] {
                let mut sound = silence(14.0);
                let beats = groove(&mut sound, 0.37, 14.0, bar, |_| bpm);
                sound.iter_mut().for_each(|s| *s *= volume);
                let film = listen(&sound, fps);
                for t in [6.0, 10.0, 13.5] {
                    let found = bpm_at(&film, t);
                    assert!(close(found, bpm), "{bar:?} {bpm} at {t}: {found}");
                }
                let errors = errors(&film, &beats, 6.0, 13.5);
                assert!(errors.len() as f32 >= 7.5 * bpm / 60.0 - 2.0);
                assert!(
                    errors.iter().all(|e| *e < 0.04),
                    "{bar:?} {bpm}: {errors:.3?}"
                );
            }
        }
    }

    #[test]
    fn without_a_steady_beat_it_stays_still() {
        let mut hiss = silence(20.0);
        for (i, s) in hiss.iter_mut().enumerate() {
            *s = 0.3 * noise(i);
        }
        let mut chord = silence(20.0);
        for (i, s) in chord.iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            let swell = 0.6 + 0.4 * (TAU * t / 7.3).sin();
            let notes = [110.0, 164.8, 220.0, 277.2].map(|hz| (TAU * hz * t).sin());
            *s = 0.15 * swell * notes.iter().sum::<f32>();
        }
        // Drums at any old time.
        let mut loose = silence(20.0);
        let (mut t, mut i) = (0.2, 0);
        while t < 19.5 {
            drum(&mut loose, t, ['k', 's', 'h'][i % 3], 1.0);
            i += 1;
            t += 0.15 + 0.7 * (0.5 + 0.5 * noise(i * 7919));
        }
        let quiet = silence(20.0);
        for (name, sound) in [
            ("nothing", quiet),
            ("hiss", hiss),
            ("chord", chord),
            ("loose", loose),
        ] {
            let film = listen(&sound, 60.0);
            let shown = film.iter().filter(|(_, l)| l.bpm.is_some()).count();
            let most = film.iter().fold(0f32, |m, (_, l)| m.max(l.pulse));
            println!("  {name}: shown in {shown}, pulse {most:.2}");
            assert!(shown < film.len() / 10, "{name}: {shown}");
        }
    }

    #[test]
    fn keeps_count_through_a_short_gap_only() {
        let mut sound = silence(40.0);
        groove(&mut sound, 0.5, 12.5, HOUSE, |_| 120.0);
        // A bar without drums, and then the same beat again.
        groove(&mut sound, 14.5, 24.5, HOUSE, |_| 120.0);
        let film = listen(&sound, 60.0);
        let on: Vec<f32> = (0..48).map(|i| 0.5 + i as f32 * 0.5).collect();
        let errors = errors(&film, &on, 8.0, 24.0);
        assert!(errors.len() >= 31, "{}", errors.len());
        assert!(errors.iter().all(|e| *e < 0.04), "{errors:.3?}");
        // When the music stops, so does this.
        let mut after = film.iter().filter(|f| f.0 > 32.0);
        assert!(after.all(|f| f.1.pulse == 0.0 && f.1.bpm.is_none()));
    }

    #[test]
    fn a_lone_sound_does_not_bring_it_back() {
        let mut sound = silence(60.0);
        groove(&mut sound, 0.5, 12.0, HOUSE, |_| 128.0);
        for at in [28.0, 31.1, 33.0, 37.7, 40.2] {
            drum(&mut sound, at, 'k', 1.0);
        }
        // Another track, which isn't taken for the first one.
        groove(&mut sound, 48.0, 60.0, HOUSE, |_| 100.0);
        let film = listen(&sound, 60.0);
        assert!(close(bpm_at(&film, 11.0), 128.0));
        for (t, l) in film.iter().filter(|f| f.0 > 20.0) {
            assert!(l.bpm.is_none_or(|b| *t > 48.0 && close(b, 100.0)), "{t}");
            assert!(l.pulse == 0.0 || l.bpm.is_some(), "{t}");
        }
        assert!(close(bpm_at(&film, 54.0), 100.0));
    }

    #[test]
    fn sounds_now_and_then_do_not_keep_it_going() {
        for apart in [1.7, 2.0, 2.9, 4.0, 5.5] {
            let mut sound = silence(40.0);
            groove(&mut sound, 0.5, 12.0, HOUSE, |_| 128.0);
            let mut at = 12.0 + apart;
            while at < 39.0 {
                drum(&mut sound, at, 'k', 1.0);
                at += apart;
            }
            let film = listen(&sound, 60.0);
            assert!(close(bpm_at(&film, 14.0), 128.0), "{apart}");
            let late = film.iter().filter(|f| f.0 > 20.0);
            let shown = late.filter(|f| f.1.bpm.is_some() || f.1.pulse > 0.0);
            assert_eq!(shown.count(), 0, "{apart}");
        }
    }

    #[test]
    fn the_pulse_is_still_without_a_tempo() {
        let mut t = super::Tempo::new();
        for (sure, moves) in [(0.1, false), (0.29, false), (0.31, true), (1.0, true)] {
            t.sure = sure;
            assert_eq!((t.pulse() > 0.0, t.bpm().is_some()), (moves, moves));
            assert_eq!(t.bar() > 0.0, moves);
        }
        assert!(t.pulse() == 1.0 && t.bar() == 1.0);
        // Both are at their highest on a beat, but the bar only on one in four.
        for beat in 1..=4 {
            t.shown = f64::from(beat);
            let bar = [0.5, 0.0, 0.5, 1.0][beat as usize - 1];
            assert!(t.pulse() > 0.999 && (t.bar() - bar).abs() < 1e-3, "{beat}");
        }
    }

    #[test]
    fn follows_a_new_tempo() {
        // Another track, straight after.
        let mut sound = silence(30.0);
        groove(&mut sound, 0.5, 15.0, HOUSE, |_| 128.0);
        let beats = groove(&mut sound, 15.2, 30.0, ROCK, |_| 95.0);
        let film = listen(&sound, 60.0);
        assert!(close(bpm_at(&film, 14.0), 128.0));
        let found = film
            .iter()
            .find(|f| f.0 > 15.0 && f.1.bpm.is_some_and(|b| close(b, 95.0)))
            .unwrap()
            .0;
        println!("  found after {:.1} s", found - 15.2);
        assert!(found < 25.0);
        assert!(close(bpm_at(&film, 29.0), 95.0));
        let late = errors(&film, &beats, 26.0, 29.5);
        assert!(!late.is_empty() && late.iter().all(|e| *e < 0.04));
        // One that speeds up, as a DJ might.
        let mut sound = silence(30.0);
        let beats = groove(&mut sound, 0.5, 30.0, HOUSE, |t| 120.0 + 0.4 * t);
        let film = listen(&sound, 60.0);
        let late = errors(&film, &beats, 8.0, 29.5);
        println!(
            "  worst while speeding up: {:.3}",
            late.iter().fold(0f32, |m, e| m.max(*e))
        );
        assert!(
            late.len() > 40 && late.iter().all(|e| *e < 0.06),
            "{late:.3?}"
        );
    }

    #[test]
    fn the_pulse_is_smooth() {
        let mut sound = silence(20.0);
        groove(&mut sound, 0.5, 20.0, BROKEN, |_| 126.0);
        let film = listen(&sound, 144.0);
        let most = film
            .windows(2)
            .filter(|w| w[0].0 > 6.0)
            .map(|w| (w[1].1.pulse - w[0].1.pulse).abs())
            .fold(0f32, f32::max);
        assert!(most < 0.15, "{most}");
    }

    #[test]
    fn the_pulse_goes_on_evenly() {
        let mut sound = silence(BUFFER as f32 / RATE as f32);
        sound.extend(silence(20.0));
        let from = BUFFER as f32 / RATE as f32;
        groove(&mut sound, from, 20.0, HOUSE, |_| 126.0);
        for (fps, chunk) in [30.0, 60.0, 144.0]
            .into_iter()
            .flat_map(|f| [(f, 256), (f, 1024)])
        {
            let mut a = Analyser::new();
            let (mut at, mut before) = (0, 0.0);
            let even = 126.0 / 60.0 / fps;
            for frame in 1.. {
                let now = (frame as f32 / fps * RATE as f32) as usize / chunk * chunk;
                if now + BUFFER > sound.len() {
                    break;
                }
                a.listen(&sound[now..now + BUFFER], (now - at) as f32, 1.0 / fps);
                at = now;
                let went = (a.beats.tempo.shown - before) as f32;
                before = a.beats.tempo.shown;
                if frame as f32 / fps > 8.0 {
                    assert!(
                        (went / even - 1.0).abs() < 0.15,
                        "{fps} {chunk}: {}",
                        went / even
                    );
                }
            }
            let tempo = &a.beats.tempo;
            assert!((tempo.shown - tempo.count).abs() < 0.06 && tempo.beat().is_some());
        }
    }

    /// Music that stops and starts again somewhere else must not make things jump.
    #[test]
    fn the_clock_never_jumps() {
        let start = BUFFER as f32 / RATE as f32;
        let mut sound = silence(start + 50.0);
        groove(&mut sound, start + 2.3, 15.0, HOUSE, |_| 126.0);
        groove(&mut sound, start + 31.1, 18.0, HOUSE, |_| 97.0);
        let mut a = Analyser::new();
        a.beats.tempo.clock = super::LAP - 20.0; // so that it starts again on the way
        let fps = 60.0;
        for frame in 1..(50.0 * fps) as usize {
            let now = (frame as f32 / fps * RATE as f32) as usize;
            let before = a.beats.tempo.clock;
            a.listen(&sound[now..now + BUFFER], RATE as f32 / fps, 1.0 / fps);
            let tempo = &a.beats.tempo;
            let went = (tempo.clock - before).rem_euclid(super::LAP) as f32;
            assert!(went > 0.0 && went < 3.5 / fps * 3.0, "{frame}: {went}");
            // In time with the pulse, some time after the music starts.
            if (12.0..16.0).contains(&(frame as f32 / fps)) || frame as f32 / fps > 42.0 {
                let apart = (tempo.clock - tempo.shown).rem_euclid(4.0);
                assert!(apart.min(4.0 - apart) < 0.001, "{frame}: {apart}");
            }
        }
    }
}
