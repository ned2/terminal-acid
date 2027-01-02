//! Audio capture (microphone, system audio or a built-in demo) and analysis.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::beat::BeatDetector;
use libpulse_binding::{def::BufferAttr, sample, stream::Direction};
use libpulse_simple_binding::Simple;
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex};

pub const RATE: u32 = 48_000;
const FFT_SIZE: usize = 2048;
/// Samples kept from the capture, enough to cover a slow frame. The spectrum
/// uses the newest `FFT_SIZE`; the beat detector looks at all that are new.
pub const BUFFER: usize = 8192;
/// Points of waveform handed to the shader. Must match `WAVE` in the WGSL.
pub const WAVE_POINTS: usize = 512;
/// The spectrum: bands from low to high, and how many past rows are kept.
pub const SPECTRUM_BANDS: usize = 64;
pub const SPECTRUM_HISTORY: usize = 48;
/// Seconds between rows of history.
const ROW_TIME: f32 = 0.06;
/// Samples per read: about 5 ms.
const CHUNK: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Mic,
    System,
    Demo,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::System, Self::Demo, Self::Mic];

    /// What it is called in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Source::Mic => "mic",
            Source::System => "system",
            Source::Demo => "demo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Mic => "mic",
            Source::System => "system audio",
            Source::Demo => "demo",
        }
    }
}

struct Shared {
    samples: VecDeque<f32>,
    /// How many have arrived since the last look.
    fresh: usize,
    last_write: Instant,
    error: Option<String>,
}

/// A running capture. Dropping it tells its thread to stop.
pub struct Capture {
    pub source: Source,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    started: Instant,
    /// Until when time has been counted without any samples: silence, or the demo.
    counted: Option<Instant>,
}

impl Capture {
    pub fn start(source: Source) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            samples: VecDeque::from(vec![0.0; BUFFER]),
            fresh: 0,
            last_write: Instant::now(),
            error: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let device = match source {
            Source::Mic => Some("@DEFAULT_SOURCE@"),
            Source::System => Some("@DEFAULT_MONITOR@"),
            Source::Demo => None,
        };
        if let Some(device) = device {
            let (shared, stop) = (shared.clone(), stop.clone());
            // Reads can block while a device is suspended, so the thread is
            // never joined: it exits after its next read.
            thread::spawn(move || {
                if let Err(e) = capture_loop(device, &shared, &stop) {
                    shared.lock().unwrap().error = Some(e);
                }
            });
        }
        Self {
            source,
            shared,
            stop,
            started: Instant::now(),
            counted: None,
        }
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().unwrap().error.clone()
    }

    /// Copies the newest `BUFFER` samples into `out`, and returns how many are
    /// new since the last call. That is the clock for whatever keeps time with
    /// the music, as frames come late and the sound comes in chunks.
    pub fn latest(&mut self, out: &mut [f32]) -> f32 {
        let now = Instant::now();
        if self.source == Source::Demo {
            demo((now - self.started).as_secs_f32(), out);
            let since = self.counted.replace(now).unwrap_or(self.started);
            return (now - since).as_secs_f32() * RATE as f32;
        }
        let mut shared = self.shared.lock().unwrap();
        let fresh = std::mem::take(&mut shared.fresh);
        // A suspended device sends nothing: show silence, not a frozen wave.
        if shared.last_write.elapsed() > Duration::from_millis(200) {
            out.fill(0.0);
            let since = self.counted.replace(now).unwrap_or(shared.last_write);
            now.saturating_duration_since(since).as_secs_f32() * RATE as f32
        } else {
            for (o, s) in out.iter_mut().zip(&shared.samples) {
                *o = *s;
            }
            self.counted = None;
            fresh as f32
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn capture_loop(device: &str, shared: &Mutex<Shared>, stop: &AtomicBool) -> Result<(), String> {
    let spec = sample::Spec {
        format: sample::Format::FLOAT32NE,
        channels: 1,
        rate: RATE,
    };
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        // Without this the server may batch up long, laggy chunks.
        fragsize: (CHUNK * 4) as u32,
    };
    let err = |e: libpulse_binding::error::PAErr| e.to_string().unwrap_or_else(|| format!("{e:?}"));
    let pulse = Simple::new(
        None,
        "terminal-acid",
        Direction::Record,
        Some(device),
        "visualiser",
        &spec,
        None,
        Some(&attr),
    )
    .map_err(err)?;

    let mut chunk = [0f32; CHUNK];
    while !stop.load(Ordering::Relaxed) {
        pulse
            .read(bytemuck::cast_slice_mut(&mut chunk))
            .map_err(err)?;
        let mut shared = shared.lock().unwrap();
        shared.samples.drain(..CHUNK);
        shared.samples.extend(chunk);
        shared.fresh += CHUNK;
        shared.last_write = Instant::now();
    }
    Ok(())
}

/// A kick drum, a wandering tone and a hi-hat, for working without audio.
pub fn demo(now: f32, out: &mut [f32]) {
    demo_with(now, 0.2, out);
}

/// The same with a louder or quieter hi-hat. At full volume it counts as a
/// beat of its own, which makes four a second.
pub fn demo_with(now: f32, hats: f32, out: &mut [f32]) {
    let len = out.len();
    for (i, o) in out.iter_mut().enumerate() {
        let t = (now - (len - i) as f32 / RATE as f32).max(0.0);
        let beat = t % 0.5;
        let kick = (TAU * 55.0 * beat).sin() * (-beat * 9.0).exp();
        let pitch = [220.0, 277.2, 329.6, 440.0][(t / 0.5) as usize % 4];
        let tone = (TAU * pitch * t).sin() + 0.4 * (TAU * pitch * 2.01 * t).sin();
        let hat_t = (t + 0.25) % 0.5;
        let hat = (TAU * 7_100.0 * t).sin() * (TAU * 5_300.0 * t).sin() * (-hat_t * 40.0).exp();
        *o = 0.6 * kick + 0.15 * tone + hats * hat;
    }
}

/// Levels are relative to the recent average: 1.0 means "as loud as usual".
#[derive(Clone, Copy, Default, Debug)]
pub struct Levels {
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// Jumps to 1 on a beat, then decays.
    pub beat: f32,
    /// Beats so far.
    pub beats: f32,
    /// Like `beat`, but jumps only as high as the beat was strong.
    pub hit: f32,
    /// Jumps to 1 when the music drops, then decays slowly.
    pub drop: f32,
    /// The strength of a beat that is just starting; 0 at other times.
    pub strike: f32,
    /// Whether that is one of the hardest beats lately.
    pub hard: bool,
    /// The tempo, if there is a steady beat.
    pub bpm: Option<f32>,
    /// Swells into each beat and out again, by the tempo.
    pub pulse: f32,
    /// The same, but over four beats. Nobody knows which of them is the first.
    pub bar: f32,
    /// Beats by the tempo, going on smoothly. See `Tempo::clock`.
    pub clock: f32,
    /// Drops so far.
    pub drops: f32,
    /// Whether a drop may be coming, as the bass has gone.
    pub primed: bool,
}

pub struct Analyser {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    averages: [f32; 3],
    smooth: [f32; 3],
    peak: f32,
    beat: f32,
    count: f32,
    hit: f32,
    drop: f32,
    drops: f32,
    pub beats: BeatDetector,
    /// User sensitivity; 1.0 is neutral.
    pub gain: f32,
    pub wave: [f32; WAVE_POINTS],
    /// Loudness from 0 to 1. The first row is now; older rows follow.
    pub spectrum: Vec<f32>,
    spectrum_peak: f32,
    /// Progress towards the next row of history, from 0 to 1.
    pub scroll: f32,
}

const BANDS: [(f32, f32); 3] = [(20.0, 250.0), (250.0, 2_000.0), (2_000.0, 10_000.0)];
/// Quietest signal that automatic gain will scale up to full size.
const PEAK_FLOOR: f32 = 0.02;
const BAND_FLOOR: f32 = 1e-4;

impl Analyser {
    pub fn new() -> Self {
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (TAU * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(FFT_SIZE),
            window,
            averages: [BAND_FLOOR; 3],
            smooth: [0.0; 3],
            peak: PEAK_FLOOR,
            beat: 0.0,
            count: 0.0,
            hit: 0.0,
            drop: 0.0,
            drops: 0.0,
            beats: BeatDetector::new(),
            gain: 1.0,
            wave: [0.0; WAVE_POINTS],
            spectrum: vec![0.0; SPECTRUM_BANDS * SPECTRUM_HISTORY],
            spectrum_peak: PEAK_FLOOR,
            scroll: 0.0,
        }
    }

    /// For sound that is made to fit the frames.
    pub fn update(&mut self, recent: &[f32], dt: f32) -> Levels {
        self.listen(recent, dt * RATE as f32, dt)
    }

    /// Looks at the latest sound, of which so many samples are `fresh`.
    pub fn listen(&mut self, recent: &[f32], fresh: f32, dt: f32) -> Levels {
        let samples = &recent[recent.len() - FFT_SIZE..];
        // Remove any DC offset, which cheap microphones often have.
        // Weighted by the window, so the correction itself adds no false bass.
        let weighted = samples
            .iter()
            .zip(&self.window)
            .map(|(s, w)| s * w)
            .sum::<f32>();
        let mean = weighted / self.window.iter().sum::<f32>();

        let peak = samples.iter().fold(0f32, |m, s| m.max((s - mean).abs()));
        self.peak = peak.max(self.peak * (-dt / 3.0).exp()).max(PEAK_FLOOR);
        // Newest samples, every other one: the last ~21 ms.
        let start = samples.len() - WAVE_POINTS * 2;
        for (i, w) in self.wave.iter_mut().enumerate() {
            let pair = samples[start + i * 2] + samples[start + i * 2 + 1];
            *w = ((pair / 2.0 - mean) / self.peak * self.gain).clamp(-1.5, 1.5);
        }

        let mut input: Vec<f32> = samples
            .iter()
            .zip(&self.window)
            .map(|(s, w)| (s - mean) * w)
            .collect();
        let mut spectrum = self.fft.make_output_vec();
        self.fft
            .process(&mut input, &mut spectrum)
            .expect("buffers match the FFT plan");

        let hz_per_bin = RATE as f32 / FFT_SIZE as f32;
        for (band, (lo, hi)) in BANDS.into_iter().enumerate() {
            let bins = &spectrum[(lo / hz_per_bin).ceil() as usize..(hi / hz_per_bin) as usize];
            let power = bins.iter().map(|c| c.norm_sqr()).sum::<f32>() / bins.len() as f32;
            let level = power.sqrt() * 4.0 / FFT_SIZE as f32;
            let avg = &mut self.averages[band];
            *avg = (*avg + (level - *avg) * (dt / 3.0).min(1.0)).max(BAND_FLOOR);
            let relative = (level / *avg * self.gain).min(3.0);
            // Rise fast, fall slowly.
            let speed = if relative > self.smooth[band] {
                40.0
            } else {
                9.0
            };
            self.smooth[band] += (relative - self.smooth[band]) * (1.0 - (-dt * speed).exp());
        }

        self.update_spectrum(&spectrum, dt);

        self.beat *= (-dt * 5.0).exp();
        if self.beats.update(recent, self.peak, self.gain, fresh) {
            self.beat = 1.0;
            self.count += 1.0;
        }
        self.beats.follow(dt);
        let hits = &self.beats.hits;
        self.hit = (self.hit * (-dt * 5.0).exp()).max(hits.strike);
        self.drop *= (-dt * 1.2).exp();
        if hits.dropped {
            self.drop = 1.0;
            self.drops += 1.0;
        }
        let [bass, mid, treble] = self.smooth;
        Levels {
            bass,
            mid,
            treble,
            beat: self.beat,
            beats: self.count,
            hit: self.hit,
            drop: self.drop,
            strike: hits.strike,
            hard: hits.hard,
            bpm: self.beats.tempo.bpm(),
            pulse: self.beats.tempo.pulse(),
            bar: self.beats.tempo.bar(),
            clock: self.beats.tempo.clock(),
            drops: self.drops,
            primed: hits.primed,
        }
    }

    fn update_spectrum(&mut self, bins: &[Complex<f32>], dt: f32) {
        self.scroll += dt / ROW_TIME;
        while self.scroll >= 1.0 {
            self.scroll -= 1.0;
            // Shift history back a row; the front row carries on from there.
            self.spectrum
                .copy_within(..SPECTRUM_BANDS * (SPECTRUM_HISTORY - 1), SPECTRUM_BANDS);
        }

        // Bands are evenly spaced in pitch, from 40 Hz to 12 kHz.
        let bin_at = |band: usize| {
            40.0 * 300f32.powf(band as f32 / SPECTRUM_BANDS as f32) * FFT_SIZE as f32 / RATE as f32
        };
        let level = |band: usize| {
            let (lo, hi) = (bin_at(band), bin_at(band + 1));
            // Low bands are narrower than a bin, so read between bins.
            let i = lo as usize;
            let mut loudest = bins[i].norm() + (bins[i + 1].norm() - bins[i].norm()) * lo.fract();
            for bin in &bins[lo.ceil() as usize..=hi as usize] {
                loudest = loudest.max(bin.norm());
            }
            // Music gets quieter with pitch; lean against that.
            loudest * 4.0 / FFT_SIZE as f32 * (lo / 2.0).sqrt()
        };
        let levels: [f32; SPECTRUM_BANDS] = std::array::from_fn(level);
        let peak = levels.iter().fold(0f32, |m, l| m.max(*l));
        self.spectrum_peak = peak
            .max(self.spectrum_peak * (-dt / 4.0).exp())
            .max(PEAK_FLOOR);
        for (now, level) in self.spectrum.iter_mut().zip(levels) {
            let target = (level / self.spectrum_peak * self.gain).min(1.0).powf(0.7);
            let speed = if target > *now { 45.0 } else { 7.0 };
            *now += (target - *now) * (1.0 - (-dt * speed).exp());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amp: f32) -> Vec<f32> {
        (0..FFT_SIZE)
            .map(|i| amp * (TAU * hz * i as f32 / RATE as f32).sin())
            .collect()
    }

    fn settle(samples: &[f32]) -> (Analyser, Levels) {
        let mut a = Analyser::new();
        let mut levels = Levels::default();
        for _ in 0..10 {
            levels = a.update(samples, 1.0 / 60.0);
        }
        (a, levels)
    }

    #[test]
    fn tones_land_in_their_band() {
        let (_, l) = settle(&tone(100.0, 0.5));
        assert!(l.bass > 1.0 && l.treble < 0.5, "{l:?}");
        let (_, l) = settle(&tone(5_000.0, 0.5));
        assert!(l.treble > 1.0 && l.bass < 0.5, "{l:?}");
    }

    #[test]
    fn spectrum_follows_pitch_and_keeps_history() {
        let loudest = |hz| {
            let (a, _) = settle(&tone(hz, 0.5));
            let row = |r: usize| a.spectrum[r * SPECTRUM_BANDS..][..SPECTRUM_BANDS].to_vec();
            assert!(a.spectrum.iter().all(|v| (0.0..=1.0).contains(v)));
            assert!(row(2).iter().any(|v| *v > 0.1) && row(20).iter().all(|v| *v == 0.0));
            (0..SPECTRUM_BANDS)
                .max_by(|x, y| row(0)[*x].total_cmp(&row(0)[*y]))
                .unwrap()
        };
        let (low, middle, high) = (loudest(80.0), loudest(800.0), loudest(8_000.0));
        assert!(
            low < 12 && (28..40).contains(&middle) && high > 52,
            "{low} {middle} {high}"
        );
    }

    #[test]
    fn silence_is_still() {
        let (a, l) = settle(&vec![0.0; FFT_SIZE]);
        assert_eq!((l.bass, l.mid, l.treble, l.beat), (0.0, 0.0, 0.0, 0.0));
        assert!(a.wave.iter().all(|w| *w == 0.0));
    }

    #[test]
    fn quiet_microphone_fills_the_wave_and_ignores_dc() {
        let quiet: Vec<f32> = tone(440.0, 0.03).iter().map(|s| s + 0.2).collect();
        let (a, _) = settle(&quiet);
        let max = a.wave.iter().fold(0f32, |m, w| m.max(w.abs()));
        assert!(max > 0.8 && max < 1.1, "{max}");
    }
}
