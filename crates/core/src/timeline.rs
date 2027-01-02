//! The sound of the last minute or so, over the top of the picture, as a waveform or as a
//! spectrogram, with a symbol wherever a trigger heard something. Now is at the right edge. It is drawn into the
//! pixels, so it needs Kitty graphics.

use crate::audio::RATE;
use crate::log::{Event, Log, What};
use crate::pitches::{FULL, PITCHES, bands_up};

/// How a trigger is shown, here and in the sidebar.
#[derive(Clone, Copy)]
pub struct Mark {
    pub symbol: char,
    pub colour: [u8; 3],
}

/// The drop, the hit and the beat.
pub const MARKS: [Mark; 3] = [
    Mark {
        symbol: '▼',
        colour: [255, 95, 160],
    },
    Mark {
        symbol: '▲',
        colour: [255, 190, 50],
    },
    Mark {
        symbol: '■',
        colour: [95, 200, 255],
    },
];
const BEAT: usize = 2;

/// How much of the picture's height it covers.
const HEIGHT: f32 = 0.2;
/// What is behind it: how much of the picture shows through, and the grey over it.
const THROUGH: f32 = 0.25;
const GREY: f32 = 22.0;
/// From the top, as shares of its height: where triggers fired, the sound, and what
/// they let go by.
const FIRED: f32 = 0.13;
const SOUND: f32 = 0.54;
const PASSED: f32 = 0.92;
/// Half the size of those, in the same way.
const LARGE: f32 = 0.085;
const TALL: f32 = 0.3;
const SMALL: f32 = 0.045;
/// The peaks of the sound, and the average in front of them.
const PEAKS: [u8; 3] = [105, 112, 125];
const AVERAGE: [u8; 3] = [175, 182, 195];
/// Sound that is quieter than this stays small.
const QUIET: f32 = 0.02;

/// The spectrogram goes from here to here, which leaves the symbols their places.
const ROOF: f32 = 0.22;
const FLOOR: f32 = 0.87;
/// Its levels are in steps of half a decibel. Music gets quieter towards the high notes, so
/// each band, a semitone, gets a little more than the one below: 3 dB an octave.
const TILT: f32 = 0.5;
/// From the darkest to the brightest: 50 dB.
const RANGE: f32 = 100.0;
/// If the loudest is less than this, as in a quiet room, it stays dark: -34 dB.
const DARK: f32 = FULL - 68.0;
/// Its colours, at these brightnesses. No trigger has any of them.
const COLOURS: [(f32, [f32; 3]); 4] = [
    (0.0, [8.0, 12.0, 36.0]),
    (0.35, [28.0, 48.0, 120.0]),
    (0.7, [120.0, 140.0, 195.0]),
    (1.0, [250.0, 251.0, 255.0]),
];
/// About where the bass ends that drops go by, in Hz. There is a mark at both edges.
const BASS: f32 = 200.0;

/// What the timeline shows the sound as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Waveform,
    Spectrogram,
}

pub struct Timeline {
    /// How much it shows.
    pub seconds: f32,
    /// What it showed in the last frame.
    look: Option<Look>,
    /// The loudest sound in it, which is as high or as bright as it gets. Each look
    /// measures it in its own way.
    loudest: f32,
    /// The spectrogram's levels, band by band. Only kept so as not to ask for the memory
    /// in each frame.
    levels: Vec<u8>,
}

/// Part of the picture, and how to paint on it.
struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
}

impl Canvas<'_> {
    fn mix(&mut self, x: usize, y: usize, colour: [u8; 3], share: f32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let at = (y * self.width + x) * 4;
        if share >= 1.0 {
            self.pixels[at..at + 3].copy_from_slice(&colour);
            return;
        }
        for (old, new) in self.pixels[at..at + 3].iter_mut().zip(colour) {
            *old = (*old as f32 + (new as f32 - *old as f32) * share + 0.5) as u8;
        }
    }

    /// One column from `top` to `bottom`, with soft ends.
    fn column(&mut self, x: usize, top: f32, bottom: f32, colour: [u8; 3], share: f32) {
        let (top, bottom) = (top.max(0.0), bottom.min(self.height as f32));
        for y in top as usize..bottom.ceil().max(0.0) as usize {
            let covered = bottom.min(y as f32 + 1.0) - top.max(y as f32);
            self.mix(x, y, colour, share * covered);
        }
    }

    /// A symbol around the middle of column `x`.
    fn stamp(&mut self, stamp: &Stamp, x: usize, y: f32, share: f32) {
        let side = 2 * stamp.reach + 1;
        for (i, covered) in stamp.covered.iter().enumerate() {
            let (px, py) = (x + i % side, y as usize + i / side);
            // Left of the picture or above it.
            if *covered > 0.0 && px >= stamp.reach && py >= stamp.reach {
                let (px, py) = (px - stamp.reach, py - stamp.reach);
                self.mix(px, py, stamp.colour, share * covered);
            }
        }
    }
}

/// A symbol, worked out once as there may be hundreds of them.
struct Stamp {
    colour: [u8; 3],
    /// Pixels to each side of the middle one.
    reach: usize,
    /// How much of each pixel it covers, row by row.
    covered: Vec<f32>,
}

impl Stamp {
    /// `size` is half its width, in pixels.
    fn new(mark: Mark, size: f32) -> Self {
        let inside = |u: f32, v: f32| match mark.symbol {
            '▼' => v.abs() <= 0.9 && u.abs() <= (0.9 - v) / 1.8,
            '▲' => v.abs() <= 0.9 && u.abs() <= (0.9 + v) / 1.8,
            _ => u.abs().max(v.abs()) <= 0.8,
        };
        let reach = size.ceil() as usize;
        let side = 2 * reach + 1;
        // Each pixel is looked at in sixteen places, for smooth edges.
        let covered = |i: usize| {
            let hits = (0..16).filter(|place| {
                let at = |pixel: usize, part: usize| {
                    let from_middle = pixel as f32 - reach as f32 - 0.5;
                    (from_middle + (part as f32 + 0.5) / 4.0) / size
                };
                inside(at(i % side, place % 4), at(i / side, place / 4))
            });
            hits.count() as f32 / 16.0
        };
        Self {
            colour: mark.colour,
            reach,
            covered: (0..side * side).map(covered).collect(),
        }
    }
}

impl Timeline {
    pub fn new(seconds: f32) -> Self {
        Self {
            seconds,
            look: None,
            loudest: 0.0,
            levels: Vec::new(),
        }
    }

    /// Makes room for something louder at once, but takes it back slowly.
    fn rescale(&mut self, loudest: f32, dt: f32) {
        let left = (self.loudest - loudest).max(0.0);
        self.loudest = loudest + left * (-dt * 3.0).exp();
    }

    /// Draws over the top of a picture that is this wide. Call it in each frame, also if
    /// there is nothing to show.
    pub fn draw(
        &mut self,
        look: Option<Look>,
        pixels: &mut [u8],
        width: usize,
        log: &Log,
        dt: f32,
    ) {
        // A scale from another time would be wrong at first.
        if self.look != look {
            self.look = look;
            self.loudest = 0.0;
        }
        let Some(look) = look else { return };
        let height = ((pixels.len() / (width * 4)) as f32 * HEIGHT) as usize;
        let tall = height as f32;
        let mut canvas = Canvas {
            pixels: &mut pixels[..height * width * 4],
            width,
            height,
        };
        let dark: [u8; 256] =
            std::array::from_fn(|c| (c as f32 * THROUGH + GREY * (1.0 - THROUGH)) as u8);
        for pixel in canvas.pixels.as_chunks_mut::<4>().0 {
            for c in &mut pixel[..3] {
                *c = dark[*c as usize];
            }
        }

        // A column always stands for the same moments and moves along as a whole. Otherwise
        // the peaks would fall into other columns in each frame, and shimmer.
        let each = f64::from(self.seconds) * f64::from(RATE) / width as f64;
        let last = ((log.end() - 1.0) / each).floor();
        let first = last - (width - 1) as f64;
        let times = |x: usize| ((first + x as f64) * each, (first + x as f64 + 1.0) * each);

        match look {
            Look::Waveform => {
                self.lines(&mut canvas, 0.07);
                self.waveform(&mut canvas, log, times, dt);
            }
            Look::Spectrogram => {
                self.spectrogram(&mut canvas, log, times, dt);
                self.lines(&mut canvas, 0.12);
            }
        }

        let place = |e: &Event| {
            let x = ((e.at / each).floor() - first).min((width - 1) as f64);
            (x >= 0.0).then_some(x as usize)
        };
        // What matters most comes last, and so on top: what fired, and the drops.
        for i in (0..MARKS.len()).rev() {
            let small = Stamp::new(MARKS[i], SMALL * tall);
            for event in log.events() {
                // There are two beats a second, and it says little that one went by.
                if matches!(event.what, What::Passed(t, _) if t == i && i != BEAT)
                    && let Some(x) = place(event)
                {
                    canvas.stamp(&small, x, PASSED * tall, 0.6);
                }
            }
        }
        for i in (0..MARKS.len()).rev() {
            let large = Stamp::new(MARKS[i], LARGE * tall);
            for event in log.events() {
                if matches!(event.what, What::Fired(t, _) if t == i)
                    && let Some(x) = place(event)
                {
                    canvas.column(x, FIRED * tall, tall, MARKS[i].colour, 0.7);
                    canvas.stamp(&large, x, FIRED * tall, 1.0);
                }
            }
        }
    }

    /// Faint lines, to tell the time by.
    fn lines(&self, canvas: &mut Canvas, share: f32) {
        for ago in (1..).map(|i| i as f32 * step(self.seconds)) {
            if ago >= self.seconds {
                break;
            }
            let x = canvas.width - 1 - (ago / self.seconds * canvas.width as f32) as usize;
            canvas.column(x, 0.0, canvas.height as f32, [255; 3], share);
        }
    }

    /// `times` is when a column begins and ends.
    fn waveform(
        &mut self,
        canvas: &mut Canvas,
        log: &Log,
        times: impl Fn(usize) -> (f64, f64),
        dt: f32,
    ) {
        let between = |(from, to)| log.between(from, to);
        let sound: Vec<_> = (0..canvas.width).map(|x| between(times(x))).collect();
        let heard = sound.iter().flatten();
        self.rescale(heard.fold(QUIET, |m, s| m.max(s.high).max(-s.low)), dt);
        let tall = canvas.height as f32;
        let scale = TALL * tall / self.loudest;
        let middle = SOUND * tall;
        for (x, slice) in sound.iter().enumerate() {
            let Some(s) = slice else { continue };
            let (top, bottom) = (middle - s.high * scale, middle - s.low * scale);
            // Silence is a thin line, and nothing at all is a gap.
            canvas.column(
                x,
                top.min(middle - 0.5),
                bottom.max(middle + 0.5),
                PEAKS,
                1.0,
            );
            let average = s.power.sqrt() * scale;
            let (top, bottom) = (top.max(middle - average), bottom.min(middle + average));
            canvas.column(x, top, bottom, AVERAGE, 1.0);
        }
    }

    /// Bass at the bottom, and brighter where it is louder. It hides the picture, which
    /// could be taken for sound otherwise.
    fn spectrogram(
        &mut self,
        canvas: &mut Canvas,
        log: &Log,
        times: impl Fn(usize) -> (f64, f64),
        dt: f32,
    ) {
        let (width, tall) = (canvas.width, canvas.height as f32);
        self.levels.resize(width * PITCHES, 0);
        let tilt: [f32; PITCHES] =
            std::array::from_fn(|i| ((i as f32 - PITCHES as f32 / 2.0) * TILT).round());
        let mut heard = vec![false; width];
        let mut loudest = DARK;
        for (x, heard) in heard.iter_mut().enumerate() {
            let (from, to) = times(x);
            let Some(levels) = log.pitches_between(from, to) else {
                continue;
            };
            *heard = true;
            for (i, (level, tilt)) in levels.iter().zip(&tilt).enumerate() {
                let level = f32::from(*level) + tilt;
                loudest = loudest.max(level);
                self.levels[i * width + x] = level as u8;
            }
        }
        self.rescale(loudest, dt);

        let bottom = self.loudest - RANGE;
        let colours: [[u8; 3]; 256] =
            std::array::from_fn(|level| colour((level as f32 - bottom) / RANGE));
        let (roof, floor) = (ROOF * tall, FLOOR * tall);
        let each = (floor - roof) / PITCHES as f32;
        for y in roof.ceil() as usize..floor as usize {
            // Between the middles of two bands. If a row is taller than a band, the louder of
            // them counts, or a pure note would fade between two rows.
            let band = ((floor - y as f32 - 0.5) / each - 0.5).clamp(0.0, PITCHES as f32 - 1.001);
            let (below, part) = (band as usize, (band.fract() * 256.0) as i32);
            let (low, high) = self.levels[below * width..][..2 * width].split_at(width);
            let row = canvas.pixels[y * width * 4..][..width * 4]
                .as_chunks_mut::<4>()
                .0;
            for (((pixel, low), high), heard) in row.iter_mut().zip(low).zip(high).zip(&heard) {
                if *heard {
                    let (low, high) = (i32::from(*low), i32::from(*high));
                    let level = if each < 1.0 {
                        low.max(high)
                    } else {
                        low + (((high - low) * part) >> 8)
                    };
                    pixel[..3].copy_from_slice(&colours[level as usize]);
                }
            }
        }

        let y = (floor - bands_up(BASS) * each).floor();
        let long = (0.12 * tall) as usize;
        for x in (0..long).chain(width.saturating_sub(long)..width) {
            canvas.column(x, y, y + 0.015 * tall, MARKS[0].colour, 1.0);
        }
    }
}

/// The spectrogram's colour for a brightness.
fn colour(bright: f32) -> [u8; 3] {
    let bright = bright.clamp(0.0, 1.0);
    let next = COLOURS
        .iter()
        .position(|c| bright <= c.0)
        .unwrap_or(0)
        .max(1);
    let ((from, dark), (to, light)) = (COLOURS[next - 1], COLOURS[next]);
    let part = (bright - from) / (to - from);
    std::array::from_fn(|i| (dark[i] + (light[i] - dark[i]) * part).round() as u8)
}

/// Seconds between the faint lines.
fn step(seconds: f32) -> f32 {
    if seconds > 120.0 { 60.0 } else { 10.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Source;
    use crate::log::Why;
    use crate::rack::ideas::Wish;

    const WIDE: usize = 600;
    const HIGH: usize = 400;

    /// Six seconds of a steady tone, in which these things happen.
    fn log(events: &[(f32, What)]) -> Log {
        let mut log = Log::new(60.0, Source::Demo);
        for frame in 0..360 {
            let time = frame as f32 / 60.0;
            let tone: Vec<f32> = (0..8192).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
            for (_, what) in events.iter().filter(|(at, _)| (at - time).abs() < 0.008) {
                log.note(*what);
            }
            log.hear(&tone, RATE as f32 / 60.0);
        }
        log
    }

    const LOOKS: [Look; 2] = [Look::Waveform, Look::Spectrogram];

    /// Ten seconds of this sound.
    fn play(sound: impl Fn(usize) -> f32) -> Log {
        let mut log = Log::new(60.0, Source::Demo);
        for frame in 1..=600 {
            let recent: Vec<f32> = (0..8192)
                .map(|i| {
                    (frame * 800 + i as usize)
                        .checked_sub(8192)
                        .map_or(0.0, &sound)
                })
                .collect();
            log.hear(&recent, 800.0);
        }
        log
    }

    fn sine(i: usize, hertz: f32) -> f32 {
        // In doubles, as singles would add noise after a while.
        (i as f64 * f64::from(hertz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
    }

    fn draw_as(look: Look, log: &Log) -> Vec<u8> {
        let mut pixels = vec![200; WIDE * HIGH * 4];
        Timeline::new(10.0).draw(Some(look), &mut pixels, WIDE, log, 0.016);
        pixels
    }

    fn draw(log: &Log) -> Vec<u8> {
        draw_as(Look::Waveform, log)
    }

    /// Where a pitch is in the spectrogram.
    fn pitch(hertz: f32) -> f32 {
        FLOOR - (FLOOR - ROOF) * bands_up(hertz) / PITCHES as f32
    }

    /// The red of a pixel, which grows with the brightness.
    fn bright(pixels: &[u8], x: usize, y: f32) -> i32 {
        i32::from(pixel(pixels, x, y)[0])
    }

    fn pixel(pixels: &[u8], x: usize, y: f32) -> [u8; 3] {
        let at = ((y * HIGH as f32 * HEIGHT) as usize * WIDE + x) * 4;
        [0, 1, 2].map(|i| pixels[at + i])
    }

    #[test]
    fn covers_only_the_top_and_ends_with_now() {
        let pixels = draw(&log(&[]));
        let below = (HIGH as f32 * HEIGHT) as usize * WIDE * 4;
        assert!(pixels[below..].iter().all(|p| *p == 200));
        // Nothing was heard in the first four of the ten seconds.
        let back = pixel(&pixels, 100, SOUND);
        assert!(back[0] < 80, "{back:?}");
        assert_eq!(pixel(&pixels, 300, SOUND), AVERAGE);
        assert_eq!(pixel(&pixels, WIDE - 1, SOUND), AVERAGE);
        assert_eq!(pixel(&pixels, 302, SOUND - TALL * 0.9), PEAKS);
    }

    #[test]
    fn the_spectrogram_leaves_the_rest_alone() {
        let log = log(&[
            (2.0, What::Fired(1, Wish::Mutate)),
            (3.0, What::Passed(0, Why::Off)),
        ]);
        let [wave, pitches] = LOOKS.map(|look| draw_as(look, &log));
        let strip = HIGH as f32 * HEIGHT;
        let (roof, floor) = ((ROOF * strip) as usize, (FLOOR * strip).ceil() as usize);
        let at = |y: usize| y * WIDE * 4;
        assert!(wave[..at(roof)] == pitches[..at(roof)]);
        assert!(wave[at(floor)..] == pitches[at(floor)..]);
        // The tone is at 764 Hz, and ends with now. Before it, nothing was heard.
        for x in [300, WIDE - 1] {
            let tone = bright(&pitches, x, pitch(764.0));
            assert!(tone > 200, "{x}: {tone}");
        }
        assert_eq!(pixel(&pitches, 100, 0.5), pixel(&wave, 100, 0.3));
    }

    #[test]
    fn kicks_stand_where_they_were_heard() {
        let kick = |i: usize| sine(i % 24_000, 60.0) * (-((i % 24_000) as f32) / 2400.0).exp();
        let pixels = draw_as(Look::Spectrogram, &play(kick));
        // There are thirty columns from one to the next.
        for x in (60..WIDE).step_by(30) {
            let bass = |x| bright(&pixels, x, pitch(60.0));
            assert!(bass(x + 1) > 180, "{x}: {}", bass(x + 1));
            assert!(bass(x - 2) < 60, "{x}: {}", bass(x - 2));
        }
    }

    #[test]
    fn bass_that_leaves_or_gets_weaker_shows() {
        let pad = |i| sine(i, 1000.0) * 0.1;
        // Bass that is 8 dB down is away, for the trigger.
        for (left, step) in [(0.0, 150), (0.4, 40)] {
            let pixels = draw_as(
                Look::Spectrogram,
                &play(|i| {
                    let bass = if i < 240_000 { 0.5 } else { 0.5 * left };
                    sine(i, 70.0) * bass + pad(i)
                }),
            );
            let fell = |hertz| {
                let y = pitch(hertz);
                bright(&pixels, 200, y) - bright(&pixels, 400, y)
            };
            assert!(fell(70.0) >= step, "{left}: {}", fell(70.0));
            assert!(fell(1000.0).abs() <= 3);
        }
    }

    #[test]
    fn quiet_sound_stays_dark_and_a_gap_is_not_silence() {
        let hiss = |i: usize| ((i * 7919) % 1000) as f32 / 1e6;
        let quiet = draw_as(Look::Spectrogram, &play(hiss));
        let y = pitch(1000.0);
        assert!(bright(&quiet, 300, y) < 40);
        let silence = draw_as(Look::Spectrogram, &play(|_| 0.0));
        assert_eq!(pixel(&silence, 300, y), COLOURS[0].1.map(|c| c as u8));
        let gap = draw_as(Look::Spectrogram, &log(&[]));
        assert_ne!(pixel(&gap, 100, y), pixel(&silence, 100, y));
    }

    #[test]
    fn the_scale_starts_afresh() {
        let quiet = play(|i| sine(i, 1000.0) * 0.05);
        let loud = play(|i| sine(i, 1000.0));
        let mut strip = Timeline::new(10.0);
        let mut pixels = vec![0; WIDE * HIGH * 4];
        let mut show = |look, log| {
            strip.draw(look, &mut pixels, WIDE, log, 0.016);
            bright(&pixels, 300, pitch(1000.0))
        };
        let spectrogram = Some(Look::Spectrogram);
        show(spectrogram, &loud);
        assert!(show(spectrogram, &quiet) < 200);
        show(None, &quiet);
        let first = show(spectrogram, &quiet);
        assert!(first > 240 && first == show(spectrogram, &quiet));
    }

    #[test]
    fn what_fired_stands_out_from_what_went_by() {
        let resting = Why::Resting(4.0);
        let log = log(&[
            (1.0, What::Passed(1, resting)),
            (2.0, What::Fired(1, Wish::Mutate)),
            (3.0, What::Passed(BEAT, resting)),
            (4.0, What::Fired(BEAT, Wish::Surprise)),
            (4.1, What::Fired(0, Wish::Surprise)),
        ]);
        let pixels = draw(&log);
        // A second is sixty columns, and the log ends six seconds in.
        let at = |second: f32| (WIDE as f32 - (6.0 - second) * 60.0) as usize;
        let plain = pixel(&pixels, at(5.0), FIRED);
        assert_eq!(pixel(&pixels, at(2.0), FIRED), MARKS[1].colour);
        assert_eq!(pixel(&pixels, at(1.0), FIRED), plain);
        let small = pixel(&pixels, at(1.0), PASSED);
        assert!(small[0] > 150 && small[0] < 200, "{small:?}");
        // Beats that went by aren't shown, and a drop is in front of a beat.
        assert_eq!(pixel(&pixels, at(3.0), PASSED), plain);
        assert_eq!(pixel(&pixels, at(4.1) - 2, FIRED), MARKS[0].colour);
    }

    #[test]
    fn scrolling_only_moves_it() {
        // Loud and quiet by turns, so that a column that changes would show. It begins with
        // something louder, so that the scale stays.
        let noise = |i: usize| ((i * 7919) % 1000) as f32 / 1000.0 - 0.5;
        let sound = |i: usize| match i {
            0..48_000 => noise(i) * 2.0,
            _ => noise(i) * noise(i / 900),
        };
        // The noise repeats every thousand samples, and is loudest at 3.9 kHz.
        for (look, y) in [(LOOKS[0], SOUND * 0.9), (LOOKS[1], pitch(3888.0))] {
            let mut log = Log::new(60.0, Source::Demo);
            let mut strip = Timeline::new(10.0);
            let mut heard = 0usize;
            let mut before: Option<(f64, Vec<u8>)> = None;
            for frame in 0..400 {
                heard += 800;
                let recent: Vec<f32> = (0..8192)
                    .map(|i| (heard + i).checked_sub(8192).map_or(0.0, sound))
                    .collect();
                log.hear(&recent, 800.0);
                if frame < 300 {
                    continue;
                }
                let mut pixels = vec![0; WIDE * HIGH * 4];
                strip.draw(Some(look), &mut pixels, WIDE, &log, 0.016);
                let row = (y * HEIGHT * HIGH as f32) as usize * WIDE * 4;
                let row = pixels[row..row + WIDE * 4].to_vec();
                let last = ((log.end() - 1.0) / 800.0).floor();
                if let Some((then, old)) = before.replace((last, row.clone())) {
                    let moved = (last - then) as usize;
                    // Away from the lines, which stay, and from the newest columns.
                    let same = (400..430)
                        .filter(|x| row[x * 4] == old[(x + moved) * 4])
                        .count();
                    assert_eq!(same, 30, "{look:?}, {frame}");
                    let varied = (400..430).any(|x| row[x * 4] != row[400 * 4]);
                    assert!(varied, "{look:?}, {frame}");
                }
            }
        }
    }

    #[test]
    fn small_pictures_do_no_harm() {
        let log = log(&[(5.9, What::Fired(0, Wish::Mutate))]);
        for (width, height) in [(1, 1), (3, 200), (200, 4), (40, 30)] {
            for look in LOOKS {
                let mut pixels = vec![9; width * height * 4];
                Timeline::new(300.0).draw(Some(look), &mut pixels, width, &log, 0.016);
            }
        }
    }
}
