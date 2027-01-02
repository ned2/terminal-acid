//! How loud each pitch is at one moment, for the spectrogram. It knows nothing about
//! time: the log decides which moments to ask about.

use std::f32::consts::TAU;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex};

use crate::audio::RATE;

/// How many samples it looks at, 43 ms. With more, kicks would smear out in time, and with
/// fewer, notes above the bass would look like bass.
pub const WINDOW: usize = 2048;
/// One band for each semitone, over eight octaves.
pub const PITCHES: usize = 96;
/// The bottom of the lowest band, in Hz.
const LOWEST: f32 = 40.0;

/// The loudness of each band, from the lowest up, in steps of half a decibel. 0 is silence,
/// and a sine wave at full scale is `FULL`. Nothing in it is scaled or tilted, so that it
/// means the same whatever the drawing does.
pub type Levels = [u8; PITCHES];
pub const FULL: f32 = 230.0;

/// How many bands a pitch is above the bottom.
pub fn bands_up(hertz: f32) -> f32 {
    (hertz / LOWEST).log2() * 12.0
}

pub struct Ear {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// The middle of each band and both its edges, in FFT bins.
    bands: Vec<[f32; 3]>,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Ear {
    pub fn new() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(WINDOW);
        let bin = |band: f32| LOWEST * (band / 12.0).exp2() * WINDOW as f32 / RATE as f32;
        Self {
            window: (0..WINDOW)
                .map(|i| 0.5 - 0.5 * (i as f32 / WINDOW as f32 * TAU).cos())
                .collect(),
            bands: (0..PITCHES)
                .map(|i| [0.5, 0.0, 1.0].map(|part| bin(i as f32 + part)))
                .collect(),
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
        }
    }

    /// `samples` has to be as long as the window, and `middle` is what silence is in it.
    pub fn hear(&mut self, samples: &[f32], middle: f32) -> Levels {
        for ((i, s), w) in self.input.iter_mut().zip(samples).zip(&self.window) {
            *i = (s - middle) * w;
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .expect("the buffers fit");
        let output = &self.output;
        std::array::from_fn(|i| {
            let [centre, low, high] = self.bands[i];
            // Low bands are narrower than a bin, so they read between two of them.
            let (below, part) = (centre as usize, centre.fract());
            let between = output[below].norm() * (1.0 - part) + output[below + 1].norm() * part;
            let inside = &output[low.ceil() as usize..high.ceil() as usize];
            let loudest = inside.iter().fold(between, |m, c| m.max(c.norm()));
            // The window halves a sine, which is then split between two halves of the FFT.
            let decibels = 20.0 * (loudest * 4.0 / WINDOW as f32).log10();
            // Silence is minus infinity, which ends up as 0.
            (FULL + 2.0 * decibels).round() as u8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32, offset: f32) -> Levels {
        let wave: Vec<f32> = (0..WINDOW)
            .map(|i| (i as f32 * hertz * TAU / RATE as f32).sin() * 0.5 + offset)
            .collect();
        Ear::new().hear(&wave, offset)
    }

    #[test]
    fn tones_land_in_their_band() {
        for (hertz, near) in [(60.0, 3.0), (440.0, 2.0), (5000.0, 1.0)] {
            let levels = tone(hertz, 0.0);
            let loudest = (0..PITCHES).max_by_key(|i| levels[*i]).unwrap();
            let off = loudest as f32 + 0.5 - bands_up(hertz);
            assert!(off.abs() <= near, "{hertz} Hz is off by {off}");
            // Half of full scale is 6 dB less.
            let level = f32::from(levels[loudest]) - (FULL - 12.0);
            assert!(level.abs() <= 4.0, "{hertz} Hz: {level}");
        }
    }

    #[test]
    fn silence_is_nothing_and_an_offset_is_ignored() {
        let mut ear = Ear::new();
        assert_eq!(ear.hear(&[0.0; WINDOW], 0.0), [0; PITCHES]);
        assert_eq!(ear.hear(&[0.3; WINDOW], 0.3), [0; PITCHES]);
        let (plain, offset) = (tone(440.0, 0.0), tone(440.0, 0.25));
        let loud = (0..PITCHES).filter(|i| plain[*i] > 130);
        assert!(loud.into_iter().all(|i| plain[i].abs_diff(offset[i]) <= 1));
    }

    #[test]
    fn low_mids_are_not_bass() {
        let levels = tone(220.0, 0.0);
        let loudest = levels.iter().max().unwrap();
        let bass = levels[..bands_up(100.0) as usize].iter().max().unwrap();
        assert!(loudest - bass >= 50, "{loudest} {bass}");
    }
}
