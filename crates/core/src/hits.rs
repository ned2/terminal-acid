//! How hard each beat hits, which are the hardest, and when the music drops: the bass stays away for a
//! while, and then comes back with a bang.

/// A beat is noticed as it starts, so its strength may still grow for this long.
const GROWS: f32 = 0.05;
/// Seconds of beats that a new one is compared with.
const MEMORY: f32 = 8.0;

/// A hard beat is up with the hardest tenth of the last so many seconds, give
/// or take a little...
const LATELY: f32 = 30.0;
const HARDEST: f32 = 0.9;
const ABOUT: f32 = 0.1;
/// ...and stands out from the rest: if more than three in ten are as hard, then
/// that's just how this music goes.
const REST: f32 = 0.7;
const CLEAR: f32 = 0.35;
/// Until there is more to go by, and mixed in with it after that: how beats tend
/// to spread around the middle one. All these are on a scale of doublings.
const TYPICAL: [f32; 10] = [-0.8, -0.5, -0.3, -0.2, -0.1, 0.1, 0.2, 0.3, 0.5, 0.8];
/// But there have to be this many to know where the middle is.
const ENOUGH: usize = 8;

/// Bass below this much of the usual is away...
const AWAY: f32 = 0.4;
/// ...and above this much it is back, if it stays for this many seconds.
const BACK: f32 = 0.55;
const STAYS: f32 = 1.0;
/// A drop reaches this much of the usual at once, within so many seconds.
const BANG: f32 = 0.8;
const SUDDEN: f32 = 0.2;
/// This much more than the loudest lately is a drop even after a short break, as
/// when a sparse start gives way to the real thing.
const HUGE: f32 = 1.4;
const PAUSE: f32 = 0.5;
/// If the bass doesn't stay, that was a lone thump, and the drop is still to
/// come. It has to be this much louder, though less so as the seconds go by.
const LOUDER: f32 = 1.3;
const THUMP: f32 = 60.0;
/// Seconds between drops, at least.
const APART: f32 = 1.2;
/// When next to nothing is left of it, this much of the break is enough. It has
/// to be longer than the gaps between kicks.
const EMPTY: f32 = 0.15;
const STOP: f32 = 0.4;
/// ...and this much longer than the last two gaps, in case those are slow.
const LONGER: f32 = 1.5;
/// Seconds of bass to hear before knowing what is usual.
const LEARN: f32 = 6.0;
/// Seconds that the usual bass is measured over...
const USUAL: f32 = 20.0;
/// ...and that it takes to forget, once the bass is away.
const FORGET: f32 = 90.0;
/// Anything quieter than this isn't bass.
const FLOOR: f32 = 0.001;

pub struct Hits {
    /// Seconds the bass has to be away for its return to be a drop.
    pub long: f32,
    /// The strength of a beat that is just starting, from 0 to 1. About a half
    /// is ordinary. 0 the rest of the time.
    pub strike: f32,
    /// Whether that is one of the hardest lately.
    pub hard: bool,
    /// Whether the music has just dropped.
    pub dropped: bool,
    /// Whether the bass has been away for long enough for a drop.
    pub primed: bool,
    /// The size of recent beats, on a scale of doublings.
    ordinary: Option<f32>,
    since: f32,
    /// The sizes of the beats lately, and how many seconds ago they were.
    lately: Vec<(f32, f32)>,
    /// How big one has to be to count as hard.
    bar: Option<f32>,
    /// How long the latest beat may still grow, and its size so far.
    growing: f32,
    size: f32,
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
    /// Seconds that there has been next to none at all.
    empty: f32,
    /// Seconds since then, and how long the two gaps before were.
    full: f32,
    gaps: (f32, f32),
    /// Seconds since it was last quiet.
    rising: f32,
    /// How loud it got at the last drop, if it is still to be seen whether it
    /// was one.
    thump: f32,
    since_drop: f32,
}

impl Hits {
    pub fn new() -> Self {
        Self {
            long: 3.0,
            strike: 0.0,
            hard: false,
            dropped: false,
            primed: false,
            ordinary: None,
            since: 0.0,
            lately: Vec::new(),
            bar: None,
            growing: 0.0,
            size: 0.0,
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
            thump: 0.0,
            since_drop: 0.0,
        }
    }

    /// Call before the steps for a new frame.
    pub fn begin(&mut self) {
        self.strike = 0.0;
        self.hard = false;
        self.dropped = false;
    }

    /// `jump` is how much louder it just got, and `bass` how loud the bass is.
    pub fn step(&mut self, beat: bool, jump: f32, bass: f32, dt: f32) {
        self.follow_bass(bass, dt);
        self.look_for_drop(bass, dt);
        self.since += dt;
        self.lately.iter_mut().for_each(|(_, ago)| *ago += dt);
        if beat {
            self.growing = GROWS;
            self.size = 0.0;
            self.bar = self.hard_size();
        }
        if self.growing <= 0.0 {
            return;
        }
        self.size = self.size.max(jump);
        let size = self.size.max(1e-6).log2();
        let ordinary = self.ordinary.unwrap_or(size);
        // Twice as hard as an ordinary one is as strong as it gets.
        let strength = (0.5 + 0.5 * (size - ordinary)).clamp(0.05, 1.0);
        self.strike = self.strike.max(strength);
        self.hard |= self.bar.is_some_and(|bar| size >= bar);
        self.growing -= dt;
        if self.growing <= 0.0 {
            let share = 1.0 - (-self.since / MEMORY).exp();
            self.ordinary = Some(ordinary + (size - ordinary) * share);
            self.since = 0.0;
            self.lately.push((size, 0.0));
        }
    }

    /// How big a beat has to be to count as hard, going by those before it.
    fn hard_size(&mut self) -> Option<f32> {
        self.lately.retain(|(_, ago)| *ago < LATELY);
        if self.lately.len() < ENOUGH {
            return None;
        }
        let mut sizes: Vec<f32> = self.lately.iter().map(|(size, _)| *size).collect();
        sizes.sort_by(f32::total_cmp);
        let at = |sizes: &[f32], share: f32| sizes[((sizes.len() - 1) as f32 * share) as usize];
        let (middle, rest) = (at(&sizes, 0.5), at(&sizes, REST));
        sizes.extend(TYPICAL.map(|away| middle + away));
        sizes.sort_by(f32::total_cmp);
        Some((at(&sizes, HARDEST) - ABOUT).max(rest + CLEAR))
    }

    fn follow_bass(&mut self, bass: f32, dt: f32) {
        let part = |seconds: f32| 1.0 - (-dt / seconds).exp();
        self.bass += (bass * bass - self.bass) * part(0.4);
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
        if self.learnt < LEARN {
            if self.bass > FLOOR * FLOOR {
                self.learnt += dt;
                self.usual += (self.bass - self.usual) * (dt / self.learnt);
            }
            return;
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
        let normal = self.gaps.0.min(self.gaps.1);
        let stopped = self.full <= SUDDEN && self.empty >= (STOP * self.long).max(LONGER * normal);
        self.primed = self.away >= self.long || stopped;
        self.loudest *= 1.0 - part(USUAL);
        self.surge.1 += dt;
        if bass > self.surge.0 {
            self.surge = (bass, 0.0);
        } else if self.surge.1 > SUDDEN {
            self.loudest = self.loudest.max(self.surge.0);
            self.surge = (0.0, 0.0);
        }
        let over = if self.away > 0.0 { FORGET } else { USUAL };
        self.usual += (self.bass - self.usual) * part(over);
        self.usual = self.usual.max(FLOOR * FLOOR);
    }

    fn look_for_drop(&mut self, bass: f32, dt: f32) {
        self.since_drop += dt;
        if self.thump > 0.0 && self.since_drop < 2.0 * SUDDEN {
            self.thump = self.thump.max(bass); // the same one
            return;
        }
        self.thump *= (-dt / THUMP).exp();
        let enough = (BANG * self.usual.sqrt()).max(LOUDER * self.thump);
        let apart = self.thump == 0.0 || self.since_drop > APART;
        let huge = self.away >= PAUSE && bass > HUGE * self.loudest;
        if (self.primed || huge) && apart && self.rising <= SUDDEN && bass > enough {
            self.dropped = true;
            self.strike = 1.0;
            self.hard = true;
            self.thump = bass;
            self.since_drop = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::audio::{Analyser, BUFFER, Levels, RATE};
    use std::f32::consts::TAU;

    /// Plays a sound at 60 frames a second, and returns the levels.
    fn play(seconds: f32, sound: impl Fn(f32) -> f32) -> Vec<(f32, Levels)> {
        let mut played = vec![0.0; BUFFER];
        played.extend((0..(seconds * RATE as f32) as usize).map(|i| sound(i as f32 / RATE as f32)));
        let mut a = Analyser::new();
        (0..(seconds * 60.0) as usize)
            .map(|frame| {
                let start = frame * RATE as usize / 60;
                let now = frame as f32 / 60.0;
                (now, a.update(&played[start..start + BUFFER], 1.0 / 60.0))
            })
            .collect()
    }

    fn drops(film: &[(f32, Levels)]) -> Vec<f32> {
        let new = film.iter().filter(|(_, l)| l.drop == 1.0);
        new.map(|(t, _)| *t).collect()
    }

    /// Two kicks a second.
    fn kicks(t: f32) -> f32 {
        let t = t % 0.5;
        0.6 * (TAU * 55.0 * t).sin() * (-t * 9.0).exp()
    }

    fn pad(t: f32) -> f32 {
        0.08 * ((TAU * 440.0 * t).sin() + (TAU * 554.4 * t).sin())
    }

    /// Short high notes, twice a second.
    fn plucks(t: f32) -> f32 {
        let since = t % 0.5;
        0.2 * (TAU * 880.0 * t).sin() * (-since * 12.0).exp()
    }

    #[test]
    fn harder_beats_are_stronger() {
        // Every fourth is twice as hard, and the one after it half as hard.
        let volume = |i: usize| [0.3, 0.6, 0.15, 0.3][i % 4];
        let film = play(12.0, |t| volume((t / 0.5) as usize) * kicks(t));
        let strength = |i: usize| {
            let at = i as f32 * 0.5;
            let near = film.iter().filter(|(t, _)| (at..at + 0.1).contains(t));
            near.map(|(_, l)| l.strike).fold(0.0, f32::max)
        };
        for i in (8..24).step_by(4) {
            let (even, hard, soft) = (strength(i), strength(i + 1), strength(i + 2));
            assert!((0.3..0.75).contains(&even), "{i}: {even}");
            assert!(hard > 0.85 && soft < 0.3, "{i}: {hard} {soft}");
        }
        // The signal jumps up and fades away.
        let peak = film.iter().map(|(_, l)| l.hit).fold(0.0, f32::max);
        assert!(peak > 0.85 && peak <= 1.0);
    }

    #[test]
    fn hard_beats_stand_out_in_any_music() {
        // Seconds at which there were hard ones, if kicks are this loud.
        let hard = |volume: &dyn Fn(usize) -> f32| -> Vec<usize> {
            let film = play(40.0, |t| volume((t / 0.5) as usize) * kicks(t));
            let mut beats: Vec<usize> = film
                .iter()
                .filter(|(_, l)| l.hard)
                .map(|(t, _)| (t / 0.5) as usize)
                .collect();
            beats.dedup();
            beats
        };
        // All alike, or nearly, and at any volume: none.
        for loud in [1.0, 0.05] {
            assert_eq!(hard(&|_| loud), []);
            assert_eq!(hard(&|i| loud * [1.0, 0.9, 1.05, 0.95, 1.1][i % 5]), []);
        }
        // Loud and soft in turn: that's how it goes.
        let turns = hard(&|i| [0.2, 0.8][i % 2]);
        assert!(turns.len() <= 3, "{turns:?}");
        // One in eight, from early on.
        for loud in [1.0, 0.1] {
            let found = hard(&|i| loud * if i % 8 == 7 { 0.9 } else { 0.4 });
            assert!(found.iter().all(|i| i % 8 == 7), "{found:?}");
            assert!(found.len() >= 9, "{found:?}");
        }
        // It gets used to louder music, and to softer.
        let louder = hard(&|i| if i < 40 { 0.3 } else { 0.9 });
        assert!(!louder.is_empty() && louder.iter().all(|i| (40..64).contains(i)));
        assert_eq!(hard(&|i| if i < 40 { 0.9 } else { 0.5 }), []);
    }

    #[test]
    fn a_drop_is_when_the_bass_comes_back() {
        for volume in [1.0, 0.1] {
            let film = play(30.0, |t| {
                let bass = if (12.0..20.0).contains(&t) { 0.0 } else { 1.0 };
                volume * (pad(t) + plucks(t) + bass * kicks(t))
            });
            let found = drops(&film);
            assert!(
                found.len() == 1 && (20.0..20.06).contains(&found[0]),
                "{found:?}"
            );
            let primed = |at: f32| film[(at * 60.0) as usize].1.primed;
            assert!(!primed(11.0) && primed(18.0) && !primed(22.0));
        }
    }

    #[test]
    fn a_short_stop_is_enough_if_it_is_complete() {
        for (left, expected) in [(0.0, 1), (0.25, 0)] {
            let film = play(20.0, |t| {
                let bass = if (12.0..14.0).contains(&t) { left } else { 1.0 };
                pad(t) + bass * (kicks(t) + 0.3 * (TAU * 60.0 * t).sin())
            });
            let found = drops(&film);
            assert_eq!(found.len(), expected, "{left}: {found:?}");
            assert!(found.iter().all(|t| (14.0..14.06).contains(t)));
        }
    }

    #[test]
    fn a_sparse_start_gives_way() {
        // Soft kicks, one every two seconds, and then the real thing.
        let film = play(24.0, |t| {
            let soft = t < 16.0;
            let on = !soft || t % 2.0 < 0.5;
            pad(t)
                + if on {
                    kicks(t) * if soft { 0.4 } else { 1.0 }
                } else {
                    0.0
                }
        });
        let found = drops(&film);
        assert!(
            found.len() == 1 && (found[0] - 16.0).abs() < 0.06,
            "{found:?}"
        );
    }

    #[test]
    fn other_things_are_not_drops() {
        let steady = play(30.0, |t| pad(t) + kicks(t));
        assert_eq!(drops(&steady), []);
        // A thump in the break is taken for one, but the real one still counts.
        // Another thump like it doesn't.
        let thumps = play(30.0, |t| {
            let bass = match t {
                12.0..17.0 | 17.5..19.0 | 19.5..21.0 => 0.0,
                17.0..19.5 => 0.6,
                _ => 1.0,
            };
            pad(t) + bass * kicks(t)
        });
        let found = drops(&thumps);
        assert!(
            found.len() == 2 && (found[0] - 17.0).abs() < 0.06 && (found[1] - 21.0).abs() < 0.06,
            "{found:?}"
        );
        // Bass that fades in has no bang.
        let slow = play(30.0, |t| {
            let bass = match t {
                ..12.0 => 1.0,
                12.0..18.0 => 0.0,
                _ => ((t - 18.0) / 6.0).min(1.0),
            };
            pad(t) + 0.2 * bass * (TAU * 60.0 * t).sin()
        });
        assert_eq!(drops(&slow), []);
        // A missing kick is too short.
        let gap = play(20.0, |t| {
            pad(t)
                + plucks(t)
                + if (12.0..12.5).contains(&t) {
                    0.0
                } else {
                    kicks(t)
                }
        });
        assert_eq!(drops(&gap), []);
        // The break goes on, however hard something else hits.
        let snare = play(20.0, |t| {
            pad(t) + if t < 12.0 { kicks(t) } else { 3.0 * plucks(t) }
        });
        assert_eq!(drops(&snare), []);
        assert_eq!(drops(&play(10.0, |_| 0.0)), []);
    }
}
