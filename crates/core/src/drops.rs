//! When the music drops: the bass goes away, and comes back with a bang. How
//! long it has to be away is not fixed. A long break, a complete stop, a build-up
//! and a louder return all speak for a drop, and gaps that this music has all the
//! time speak against it. Together they have to be enough.
//!
//! This is being tried out next to the one in hits.rs, which has a slider for it.

/// Bass below this much of the usual is away...
const AWAY: f32 = 0.4;
/// ...and above this much it is back, if it stays for this many seconds.
const BACK: f32 = 0.55;
const STAYS: f32 = 1.0;
/// Below this there is next to none.
const EMPTY: f32 = 0.15;
/// A drop reaches this much of the usual at once, within so many seconds.
const BANG: f32 = 0.8;
const SUDDEN: f32 = 0.2;

/// Seconds in a beat, until the tempo is known.
const BEAT: f32 = 0.5;
/// A break of so many beats is just enough if nothing else speaks for a drop or
/// against it. Twice as long counts for 1, and half as long for -1.
const BREAK: f32 = 6.0;
const LONGEST: f32 = 1.5;
/// What it counts for that there was no bass at all.
const COMPLETE: f32 = 1.5;
/// What it counts for that the bass is twice as loud as the loudest lately. A
/// small difference, in doublings, means nothing.
const LOUDER: f32 = 7.0;
const ALIKE: f32 = 0.2;
const LOUDEST: f32 = 2.6;
const SOFTEST: f32 = -1.5;
/// What it counts for that the rest of the music got twice as loud in the break,
/// and how much of that is nothing special.
const BUILD: f32 = 0.5;
const WAVER: f32 = 0.5;
const STEEPEST: f32 = 1.5;
/// What it counts against it that the last two gaps were as long. It should be
/// this much longer.
const COMMON: f32 = 2.0;
const LONGER: f32 = 1.5;
/// What it counts against it that there has just been one, and how many seconds
/// it takes to forget that.
const AGAIN: f32 = 1.0;
const FORGIVE: f32 = 20.0;

/// If the bass doesn't stay, that was a lone thump, and the drop is still to
/// come. It has to be this much louder, though less so as the seconds go by.
const TOP: f32 = 1.3;
const THUMP: f32 = 60.0;
/// Seconds between drops, at least.
const APART: f32 = 1.2;
/// Seconds of bass to hear before knowing what is usual.
const LEARN: f32 = 6.0;
/// Seconds that the usual bass is measured over...
const USUAL: f32 = 20.0;
/// ...and that it takes to forget, once the bass is away.
const FORGET: f32 = 90.0;
/// Anything quieter than this isn't bass.
const FLOOR: f32 = 0.001;

/// What speaks for a drop. It is one if this adds up to more than 0.
#[derive(Clone, Copy, Default, Debug)]
pub struct Reasons {
    /// How many beats the break had.
    pub beats: f32,
    pub length: f32,
    pub complete: f32,
    pub build: f32,
    pub louder: f32,
    pub common: f32,
    pub again: f32,
}

impl Reasons {
    pub fn total(&self) -> f32 {
        self.length + self.complete + self.build + self.louder - self.common - self.again
    }
}

pub struct Drops {
    /// Whether the music has just dropped, and why.
    pub dropped: Option<Reasons>,
    /// Whether it would if the bass came back now, as loud as it was.
    pub primed: bool,
    pub since: f32,
    /// Seconds in a beat.
    beat: f32,
    /// The power of the bass lately, and usually.
    bass: f32,
    usual: f32,
    learnt: f32,
    /// The loudest bass lately, leaving out what is just coming in.
    loudest: f32,
    /// The top of what is coming in, and the seconds since then.
    surge: (f32, f32),
    /// Seconds that it has been away, and back again.
    away: f32,
    back: f32,
    /// Seconds that there has been next to none at all, seconds since then, and
    /// how long the two gaps before were.
    empty: f32,
    full: f32,
    gaps: (f32, f32),
    /// Seconds since it was last quiet.
    rising: f32,
    /// The power of everything else, the least of it in this break, and how many
    /// times that it got to.
    rest: f32,
    least: f32,
    climb: f32,
    /// How loud it got at the last drop, if it is still to be seen whether it
    /// was one.
    thump: f32,
    /// What the last drops count for.
    again: f32,
}

impl Drops {
    pub fn new() -> Self {
        Self {
            dropped: None,
            primed: false,
            since: f32::MAX,
            beat: BEAT,
            bass: 0.0,
            usual: 0.0,
            learnt: 0.0,
            loudest: 0.0,
            surge: (0.0, 0.0),
            away: 0.0,
            back: 0.0,
            empty: 0.0,
            full: 0.0,
            gaps: (0.0, 0.0),
            rising: 0.0,
            rest: 0.0,
            least: 0.0,
            climb: 1.0,
            thump: 0.0,
            again: 0.0,
        }
    }

    /// Call before the steps for a new frame.
    pub fn begin(&mut self) {
        self.dropped = None;
    }

    /// `bass` is how loud the bass is, and `rest` everything else. `beat` is how
    /// many seconds a beat has, if that is known.
    pub fn step(&mut self, bass: f32, rest: f32, beat: Option<f32>, dt: f32) {
        self.since += dt;
        // The tempo may get lost in the break, but it was this one before.
        self.beat = beat.unwrap_or(self.beat);
        self.follow(bass, rest, dt);
        if self.learnt < LEARN {
            return;
        }
        let reasons = self.weigh(bass);
        self.primed = self.gap() > 0.0 && reasons.total() - reasons.louder > 0.0;

        if self.thump > 0.0 && self.since < 2.0 * SUDDEN {
            self.thump = self.thump.max(bass); // the same one
            return;
        }
        self.thump *= (-dt / THUMP).exp();
        self.again *= (-dt / FORGIVE).exp();
        let enough = (BANG * self.usual.sqrt()).max(TOP * self.thump);
        let apart = self.since > APART;
        let sudden = self.rising.min(self.full) <= SUDDEN;
        if apart && sudden && bass > enough && self.gap() > 0.0 && reasons.total() > 0.0 {
            self.dropped = Some(reasons);
            self.thump = bass;
            self.since = 0.0;
            self.again += AGAIN;
        }
    }

    /// Seconds without bass until just now.
    fn gap(&self) -> f32 {
        let stop = if self.full <= SUDDEN { self.empty } else { 0.0 };
        self.away.max(stop)
    }

    fn weigh(&self, bass: f32) -> Reasons {
        let gap = self.gap().max(1e-3);
        let beats = gap / self.beat;
        let stop = if self.full <= SUDDEN { self.empty } else { 0.0 };
        let normal = self.gaps.0.min(self.gaps.1).max(1e-3);
        let louder = (bass / self.loudest.max(FLOOR)).log2();
        Reasons {
            beats,
            length: (beats / BREAK).log2().min(LONGEST),
            complete: COMPLETE * (stop / gap).min(1.0),
            build: BUILD * (self.climb.log2() - WAVER).clamp(0.0, STEEPEST),
            louder: (LOUDER * (louder - louder.clamp(-ALIKE, ALIKE))).clamp(SOFTEST, LOUDEST),
            common: COMMON * (LONGER * normal / gap).log2().clamp(0.0, 1.0),
            again: self.again,
        }
    }

    fn follow(&mut self, bass: f32, rest: f32, dt: f32) {
        let part = |seconds: f32| 1.0 - (-dt / seconds).exp();
        self.bass += (bass * bass - self.bass) * part(0.4);
        if self.learnt < LEARN {
            self.rest += (rest * rest - self.rest) * part(1.0);
            if self.bass > FLOOR * FLOOR {
                self.learnt += dt;
                self.usual += (self.bass - self.usual) * (dt / self.learnt);
                self.loudest = self.loudest.max(bass);
            }
            return;
        }
        // The last stop still counts while the bass is coming in.
        if bass < EMPTY * self.usual.sqrt() {
            if self.full > SUDDEN {
                self.gaps = (self.empty, self.gaps.0);
                self.empty = 0.0;
            }
            self.empty += dt;
            self.full = 0.0;
        } else {
            self.full += dt;
        }
        let now = (self.bass / self.usual).sqrt();
        if now < AWAY {
            self.away += dt;
            self.rising = 0.0;
        }
        self.rising += dt;
        // Between kicks it may dip for a moment.
        self.back = (self.back + if now > BACK { dt } else { -dt }).max(0.0);
        if self.back > STAYS {
            (self.back, self.away, self.thump) = (0.0, 0.0, 0.0);
        }
        // The build-up ends where the bass comes in.
        if self.away == 0.0 {
            (self.least, self.climb) = (f32::MAX, 1.0);
        }
        if self.away == 0.0 || now < AWAY && bass < AWAY * self.usual.sqrt() {
            self.rest += (rest * rest - self.rest) * part(1.0);
        }
        // What is left of the full sound at first isn't part of it.
        if self.away > 1.0 {
            self.least = self.least.min(self.rest);
            let climb = (self.rest / self.least.max(FLOOR * FLOOR)).sqrt();
            self.climb = self.climb.max(climb);
        }

        let over = if self.away > 0.0 { FORGET } else { USUAL };
        self.loudest *= 1.0 - part(over);
        self.surge.1 += dt;
        if bass > self.surge.0 {
            self.surge = (bass, 0.0);
        } else if self.surge.1 > SUDDEN {
            self.loudest = self.loudest.max(self.surge.0);
            self.surge = (0.0, 0.0);
        }
        self.usual += (self.bass - self.usual) * part(over);
        self.usual = self.usual.max(FLOOR * FLOOR);
    }
}

#[cfg(test)]
mod tests {
    use super::Reasons;
    use crate::audio::{Analyser, BUFFER, RATE};
    use std::f32::consts::TAU;

    /// What happens from one beat to another: how loud the drums and bass are,
    /// and the melody, and whether a snare roll builds up.
    type Scene = (f32, f32, f32, bool);

    fn noise(i: usize) -> f32 {
        let n = (i as u32).wrapping_mul(2_654_435_761);
        let n = (n ^ (n >> 15)).wrapping_mul(2_246_822_519);
        ((n ^ (n >> 13)) as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Plays the scenes, each for so many beats, and returns at which beats there
    /// were drops, and why.
    fn play(bpm: f32, scenes: &[Scene]) -> Vec<(f32, Reasons)> {
        let beats: f32 = scenes.iter().map(|s| s.0).sum();
        let mut played = vec![0.0; BUFFER];
        for i in 0..(beats * 60.0 / bpm * RATE as f32) as usize {
            let t = i as f32 / RATE as f32;
            let at = t * bpm / 60.0;
            let mut begin = 0.0;
            let (length, bass, melody, build) = *scenes
                .iter()
                .find(|s| {
                    begin += s.0;
                    at < begin
                })
                .unwrap_or(&scenes[scenes.len() - 1]);
            let done = 1.0 - (begin - at) / length;
            let since = at.fract() * 60.0 / bpm;
            let kick = (TAU * (50.0 * since + 1.5 * (1.0 - (-since * 40.0).exp()))).sin();
            let line = (TAU * 65.0 * t).sin() * if at.fract() < 0.4 { 0.0 } else { 0.2 };
            let note = (TAU * 660.0 * t).sin() * (-since * 6.0).exp();
            let fine = (at * 4.0).fract() * 15.0 / bpm;
            let hat = 0.05 * (noise(i) - noise(i + 1)) * (-fine * 60.0).exp();
            let roll = if build {
                0.3 * done * noise(i) * (-fine * 20.0).exp()
            } else {
                0.0
            };
            played.push(
                bass * (0.6 * kick * (-since * 9.0).exp() + line + hat)
                    + 0.1 * melody * note
                    + roll,
            );
        }
        let mut a = Analyser::new();
        let mut new = Vec::new();
        for frame in 0..(played.len() - BUFFER) * 60 / RATE as usize {
            let start = frame * RATE as usize / 60;
            let at = frame as f32 / 3600.0 * bpm;
            a.update(&played[start..start + BUFFER], 1.0 / 60.0);
            if let Some(why) = a.beats.drops.dropped {
                new.push((at, why));
            }
        }
        new
    }

    fn full(beats: f32) -> Scene {
        (beats, 1.0, 1.0, false)
    }

    /// The same music drops at the same beats, however fast it is.
    #[track_caller]
    fn check(name: &str, scenes: &[Scene], expected: &[f32]) {
        for bpm in [85.0, 126.0, 174.0] {
            let new = play(bpm, scenes);
            let right = new.len() == expected.len()
                && new
                    .iter()
                    .zip(expected)
                    .all(|((t, _), e)| (0.0..0.25).contains(&(t - e)));
            assert!(
                right,
                "{name} at {bpm}: expected {expected:?}, found {new:.1?}"
            );
        }
    }

    #[test]
    fn breaks_are_counted_in_beats() {
        let after = |beats, bass| [full(40.0), (beats, bass, 1.0, false), full(16.0)];
        check("steady", &[full(64.0)], &[]);
        check("a fill", &after(1.0, 0.0), &[]);
        check("a short stop", &after(2.0, 0.0), &[]);
        check("a bar's stop", &after(4.0, 0.0), &[44.0]);
        check("a bar with less", &after(4.0, 0.25), &[]);
        check("a break", &after(32.0, 0.0), &[72.0]);
        check("a break with a little", &after(32.0, 0.25), &[72.0]);
    }

    #[test]
    fn a_louder_return_needs_less_of_a_break() {
        let soft = (40.0, 0.3, 1.0, false);
        let rest = (1.0, 0.0, 1.0, false);
        check("louder at once", &[soft, full(16.0)], &[]);
        check("louder after a beat", &[soft, rest, full(16.0)], &[41.0]);
    }

    #[test]
    fn build_ups_count() {
        let roll = (15.0, 0.0, 1.0, true);
        let scenes = [full(40.0), (16.0, 0.0, 1.0, false), roll, full(16.0)];
        check("a build-up", &scenes, &[71.0]);
        assert!(play(126.0, &scenes)[0].1.build > 0.1);
    }

    #[test]
    fn gaps_all_the_time_are_nothing_special() {
        let mut scenes = vec![full(28.0)];
        for _ in 0..5 {
            scenes.extend([(4.0, 0.0, 1.0, false), full(12.0)]);
        }
        check("stops", &scenes, &[32.0, 48.0]);
    }

    #[test]
    fn a_thump_in_the_break_is_not_the_end() {
        let none = |beats| (beats, 0.0, 1.0, false);
        let thump = (1.0, 0.6, 1.0, false);
        let scenes = [full(40.0), none(32.0), thump, none(8.0), full(16.0)];
        check("a thump", &scenes, &[72.0, 81.0]);
    }
}
