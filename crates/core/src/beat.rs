//! Beat detection by spectral flux: a beat is a sudden rise in loudness across
//! many pitches, however loud the music already is.

use std::f32::consts::TAU;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

use crate::audio::RATE;
use crate::drops::Drops;
use crate::hits::Hits;
use crate::marks::Notes;
use crate::tempo::Tempo;

/// Compares each stretch of sound with the one just before it, about 21 ms each.
const HALF: usize = 1024;
/// Moves through the sound in steps of about 11 ms, whatever the frame rate.
const HOP: usize = 512;
pub const STEP: f32 = HOP as f32 / RATE as f32;
/// Edges of the pitch bands, in FFT bins of about 47 Hz.
const EDGES: [usize; 21] = [
    1, 2, 3, 4, 5, 6, 8, 10, 13, 16, 20, 26, 33, 42, 54, 68, 87, 110, 140, 178, 226,
];
pub const BANDS: usize = EDGES.len() - 1;
/// Bands from here up (above 4 kHz) count for less, so hi-hats don't drown out drums.
const HIGH_BAND: usize = 16;
/// Bands below this one, up to about 200 Hz, are the bass.
const BASS_BANDS: usize = 4;

/// Rises up to this many times a band's usual flicker are ignored.
const FLICKER: f32 = 3.0;
/// The rest must beat the recent average by this factor, plus `margin`.
const RATIO: f32 = 1.8;
/// After a longer stall than this many samples, the rest of it is skipped.
const STALL: f32 = RATE as f32;
/// Seconds between beats, at least.
const GAP: f32 = 0.2;

pub struct BeatDetector {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// The least rise that counts, set by the "Beat threshold" slider. Real
    /// beats usually reach 0.3 to 1.8.
    pub margin: f32,
    /// Samples that have arrived but not been looked at.
    pending: f32,
    /// How much each band usually rises from one step to the next.
    flicker: [f32; EDGES.len() - 1],
    /// The same for all the bands together, after allowing for flicker.
    average: f32,
    since: f32,
    /// False until the rise that caused the last beat is over.
    armed: bool,
    pub hits: Hits,
    pub tempo: Tempo,
    /// Not in use yet, only compared with the one in `hits`.
    pub drops: Drops,
    /// Written down as it goes, if you are marking drops.
    pub notes: Option<Notes>,
}

impl BeatDetector {
    pub(crate) fn new() -> Self {
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(HALF),
            window: (0..HALF)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / HALF as f32).cos())
                .collect(),
            margin: 0.12,
            pending: 0.0,
            flicker: [0.0; EDGES.len() - 1],
            average: 0.0,
            since: GAP,
            armed: true,
            hits: Hits::new(),
            tempo: Tempo::new(),
            drops: Drops::new(),
            notes: None,
        }
    }

    /// Returns true if a beat started since the last call. `samples` is the
    /// latest sound, of which so many are `fresh`, and `peak` the loudest sample
    /// recently.
    pub fn update(&mut self, samples: &[f32], peak: f32, gain: f32, fresh: f32) -> bool {
        self.pending = (self.pending + fresh).min(STALL);
        self.hits.begin();
        self.drops.begin();
        let mut beat = false;
        while self.pending >= HOP as f32 {
            self.pending -= HOP as f32;
            // After a stall the oldest sound is gone. The oldest that is left
            // stands in for it, so that no time is lost.
            let back = self.pending as usize + 2 * HALF;
            let start = samples.len().saturating_sub(back);
            beat |= self.step(&samples[start..start + 2 * HALF], peak, gain);
        }
        beat
    }

    /// Call it once a frame, after `update`, for what should move evenly.
    pub fn follow(&mut self, dt: f32) {
        self.tempo.follow(dt, self.pending / HOP as f32);
    }

    fn step(&mut self, samples: &[f32], peak: f32, gain: f32) -> bool {
        let before = self.sizes(&samples[..HALF], peak);
        let after = self.sizes(&samples[HALF..], peak);
        let settle = 1.0 - (-STEP / 1.0).exp();
        let mut rise = 0.0;
        let mut total = 0.0;
        let mut jump = 0.0;
        let mut ups = 0.0;
        for (band, (new, old)) in after.iter().zip(before).enumerate() {
            let weight = if band >= HIGH_BAND { 0.4 } else { 1.0 };
            // Hiss flickers all the time; count only what is more than usual.
            let up = (loudness(*new) - loudness(old)).max(0.0);
            ups += weight * up;
            rise += weight * (up - FLICKER * self.flicker[band]).max(0.0);
            self.flicker[band] += (up - self.flicker[band]) * settle;
            total += weight;
            jump += weight * (new - old).max(0.0).powi(2);
        }
        let bass: f32 = after[..BASS_BANDS].iter().map(|b| b * b).sum();
        rise = rise / total * gain;

        self.since += STEP;
        let threshold = self.average * RATIO + self.margin;
        let beat = self.armed && self.since >= GAP && rise > threshold;
        if beat {
            self.since = 0.0;
            self.armed = false;
        } else if rise < threshold * 0.6 {
            self.armed = true;
        }
        self.average += (rise - self.average) * settle;
        let (jump, bass) = (jump.sqrt() * peak, bass.sqrt() * peak);
        self.hits.step(beat, jump, bass, STEP);
        // All of it, as what is usual matters here, and no slider does.
        self.tempo.step(ups / total);
        let bands = after.map(|size| size * peak);
        let one = self.tempo.beat();
        self.drops.step(bass, above_bass(&bands), one, STEP);
        if let Some(notes) = &mut self.notes {
            notes.step(beat, jump, bass, &bands, one);
        }
        beat
    }

    /// How much there is of each band, compared with the peak.
    fn sizes(&self, samples: &[f32], peak: f32) -> [f32; EDGES.len() - 1] {
        let mut input: Vec<f32> = samples
            .iter()
            .zip(&self.window)
            .map(|(s, w)| s * w / peak)
            .collect();
        let mut bins = self.fft.make_output_vec();
        self.fft
            .process(&mut input, &mut bins)
            .expect("buffers match the FFT plan");
        std::array::from_fn(|band| {
            let power: f32 = bins[EDGES[band]..EDGES[band + 1]]
                .iter()
                .map(|c| c.norm_sqr())
                .sum();
            power.sqrt() * 4.0 / HALF as f32
        })
    }
}

/// How loud everything but the bass is.
pub fn above_bass(bands: &[f32]) -> f32 {
    bands[BASS_BANDS..]
        .iter()
        .map(|b| b * b)
        .sum::<f32>()
        .sqrt()
}

/// On a roughly logarithmic scale, as we hear it.
fn loudness(size: f32) -> f32 {
    (1.0 + 60.0 * size).ln()
}

#[cfg(test)]
mod tests {
    use crate::audio::{Analyser, BUFFER, RATE};
    use std::f32::consts::TAU;

    fn sine(hz: f32, t: f32) -> f32 {
        (TAU * hz * t).sin()
    }

    fn noise(t: f32) -> f32 {
        let n = ((t * RATE as f32).round() as i64 as u32).wrapping_mul(2_654_435_761);
        let n = (n ^ (n >> 15)).wrapping_mul(2_246_822_519);
        ((n ^ (n >> 13)) as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// A sound that starts at `at` and dies away; silent before.
    fn hit(t: f32, at: f32, decay: f32) -> f32 {
        if t < at {
            0.0
        } else {
            (-(t - at) * decay).exp()
        }
    }

    fn kick(t: f32, at: f32) -> f32 {
        sine(55.0 + 60.0 * hit(t, at, 40.0), t - at) * hit(t, at, 10.0)
    }

    /// Plays `seconds` of a sound and returns when beats were found.
    fn beats(fps: f32, seconds: f32, sound: impl Fn(f32) -> f32) -> Vec<f32> {
        // Silence first, so that the buffer is full from the start.
        let mut played = vec![0.0; BUFFER];
        played.extend((0..(seconds * RATE as f32) as usize).map(|i| sound(i as f32 / RATE as f32)));
        let mut a = Analyser::new();
        let mut found = Vec::new();
        for frame in 0..(seconds * fps) as usize {
            let now = frame as f32 / fps;
            let start = (now * RATE as f32) as usize;
            if a.update(&played[start..start + BUFFER], 1.0 / fps).beat == 1.0 {
                found.push(now);
            }
        }
        found
    }

    /// Every expected beat is found once, within 50 ms, and nothing else is.
    #[track_caller]
    fn check(name: &str, expected: &[f32], sound: impl Fn(f32) -> f32) {
        for fps in [30.0, 60.0, 144.0] {
            let found = beats(fps, 6.0, &sound);
            println!("  {name} @ {fps}: {found:.2?}");
            let matched = found.len() == expected.len()
                && found
                    .iter()
                    .zip(expected)
                    .all(|(f, e)| (0.0..0.05).contains(&(f - e)));
            assert!(
                matched,
                "{name} at {fps} fps: expected {expected:?}, found {found:?}"
            );
        }
    }

    fn every(step: f32) -> Vec<f32> {
        (0..)
            .map(|i| 0.5 + i as f32 * step)
            .take_while(|t| *t < 5.9)
            .collect()
    }

    fn sum_hits(t: f32, step: f32, f: impl Fn(f32) -> f32) -> f32 {
        every(step).into_iter().filter(|at| t >= *at).map(f).sum()
    }

    #[test]
    fn kicks_at_any_volume() {
        for volume in [0.8, 0.05] {
            check("kicks", &every(0.5), |t| {
                volume * sum_hits(t, 0.5, |at| kick(t, at))
            });
        }
    }

    #[test]
    fn late_frames_lose_no_time() {
        // Kicks twice a second, with frames of all lengths and a stall of 0.3
        // seconds in the sixth second, between two kicks.
        let seconds = 10;
        let sound = |i: usize| kick(i as f32 / RATE as f32 % 0.5, 0.0);
        let mut played = vec![0.0; BUFFER];
        played.extend((0..seconds * RATE as usize).map(sound));
        let mut a = Analyser::new();
        let (mut at, mut steps, mut beats) = (0, 0, Vec::new());
        for frame in 0.. {
            let fresh = match at {
                288_000.. if steps == 0 => {
                    steps = 1;
                    14_400
                }
                _ => 256 * [1, 3, 2, 7, 4][frame % 5],
            };
            at += fresh;
            if at + BUFFER > played.len() {
                break;
            }
            // The frames think that less time has passed.
            let levels = a.listen(&played[at..at + BUFFER], fresh as f32, 0.01);
            if levels.strike > 0.0 && levels.beat == 1.0 {
                beats.push(at as f32 / RATE as f32);
            }
        }
        assert_eq!(beats.len(), 2 * seconds, "{beats:?}");
        for (i, at) in beats.iter().enumerate() {
            let late = at - i as f32 * 0.5;
            let most = if i == 12 { 0.36 } else { 0.08 }; // just after the stall
            assert!((0.0..most).contains(&late), "{i}: {late}");
        }
    }

    #[test]
    fn long_bass_notes_count_once() {
        check("long bass", &[0.5, 3.0], |t| {
            0.6 * if t < 0.5 {
                0.0
            } else if t < 3.0 {
                sine(55.0, t)
            } else {
                sine(82.0, t)
            }
        });
    }

    #[test]
    fn kicks_over_a_steady_bassline() {
        check(
            "kicks over bass",
            &[&[0.0], &every(0.5)[..]].concat(),
            |t| 0.25 * sine(65.0, t) + 0.6 * sum_hits(t, 0.5, |at| kick(t, at)),
        );
    }

    #[test]
    fn plucked_notes_without_bass() {
        check("plucks", &every(0.4), |t| {
            0.4 * sum_hits(t, 0.4, |at| {
                let hz = 330.0 + 110.0 * ((at * 2.5) as i32 % 3) as f32;
                (1..6)
                    .map(|h| sine(hz * h as f32, t - at) / h as f32)
                    .sum::<f32>()
                    * hit(t, at, 6.0)
            })
        });
    }

    #[test]
    fn snares() {
        check("snares", &every(0.5), |t| {
            sum_hits(t, 0.5, |at| 0.5 * noise(t) * hit(t, at, 18.0))
        });
    }

    #[test]
    fn hiss_is_nearly_always_ignored() {
        // One as it starts, then a few a minute at most. A higher margin would
        // remove those too, but starts missing real beats in busy music.
        for volume in [0.004, 0.02, 0.1, 0.5] {
            let found = beats(60.0, 60.0, |t| volume * noise(t));
            println!("  hiss at {volume}: {found:.1?}");
            assert!(found.len() <= 4, "at volume {volume}: {found:?}");
        }
    }

    #[test]
    fn a_whole_band() {
        // Kick and snare in turn, over a bassline that changes on the beat.
        check("band", &[&[0.0], &every(0.5)[..]].concat(), |t| {
            let drums = sum_hits(t, 1.0, |at| kick(t, at))
                + sum_hits(t - 0.5, 1.0, |at| 0.4 * noise(t) * hit(t - 0.5, at, 20.0));
            let hz = [55.0, 65.4, 73.4, 49.0][(t * 0.5) as usize % 4];
            let chord = sine(220.0, t) + sine(277.2, t) + sine(329.6, t);
            0.5 * drums + 0.2 * sine(hz, t) + 0.05 * chord + 0.003 * noise(t)
        });
    }

    #[test]
    fn soft_hi_hats_are_not_beats() {
        // High-passed noise between the kicks.
        check("hats", &every(0.5), |t| {
            let hat = noise(t) - noise(t - 1.0 / RATE as f32);
            0.7 * sum_hits(t, 0.5, |at| kick(t, at))
                + 0.06 * hat * sum_hits(t, 0.5, |at| hit(t, at + 0.25, 50.0))
        });
    }
}
