//! The sound of the last minute or so, over the top of the picture, with a symbol
//! wherever a trigger heard something. Now is at the right edge. It is drawn into the
//! pixels, so it needs Kitty graphics.

use crate::audio::RATE;
use crate::log::{Event, Log, What};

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

pub struct Timeline {
    /// How much it shows.
    pub seconds: f32,
    /// The loudest sound in it, which reaches its full height.
    loudest: f32,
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
            loudest: 0.0,
        }
    }

    /// Draws over the top of a picture that is this wide.
    pub fn draw(&mut self, pixels: &mut [u8], width: usize, log: &Log, dt: f32) {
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
        let sound: Vec<_> = (0..width)
            .map(|x| log.between((first + x as f64) * each, (first + x as f64 + 1.0) * each))
            .collect();

        for ago in (1..).map(|i| i as f32 * step(self.seconds)) {
            if ago >= self.seconds {
                break;
            }
            let x = width - 1 - (ago / self.seconds * width as f32) as usize;
            canvas.column(x, 0.0, tall, [255; 3], 0.07);
        }

        let heard = sound.iter().flatten();
        let loudest = heard.fold(QUIET, |m, s| m.max(s.high).max(-s.low));
        // Make room at once, but take it back slowly.
        let left = (self.loudest - loudest).max(0.0);
        self.loudest = loudest + left * (-dt * 3.0).exp();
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

    fn draw(log: &Log) -> Vec<u8> {
        let mut pixels = vec![200; WIDE * HIGH * 4];
        Timeline::new(10.0).draw(&mut pixels, WIDE, log, 0.016);
        pixels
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
        // Loud and quiet by turns, so that a column that changes would show.
        let noise = |i: usize| ((i * 7919) % 1000) as f32 / 1000.0 - 0.5;
        let mut log = Log::new(60.0, Source::Demo);
        let mut strip = Timeline::new(10.0);
        let mut heard = 0usize;
        let mut before: Option<(f64, Vec<u8>)> = None;
        for frame in 0..400 {
            heard += 800;
            let recent: Vec<f32> = (0..8192)
                .map(|i| {
                    (heard + i)
                        .checked_sub(8192)
                        .map_or(0.0, |i| noise(i) * noise(i / 900))
                })
                .collect();
            log.hear(&recent, 800.0);
            if frame < 300 {
                continue;
            }
            let mut pixels = vec![0; WIDE * HIGH * 4];
            strip.draw(&mut pixels, WIDE, &log, 0.016);
            let row = (SOUND * 0.8 * HEIGHT * HIGH as f32) as usize * WIDE * 4;
            let row = pixels[row..row + WIDE * 4].to_vec();
            let last = ((log.end() - 1.0) / 800.0).floor();
            if let Some((then, old)) = before.replace((last, row.clone())) {
                let moved = (last - then) as usize;
                // Away from the lines, which stay, and from the newest column.
                let same = (400..430)
                    .filter(|x| row[x * 4] == old[(x + moved) * 4])
                    .count();
                assert_eq!(same, 30, "{frame}");
            }
        }
    }

    #[test]
    fn small_pictures_do_no_harm() {
        let log = log(&[(5.9, What::Fired(0, Wish::Mutate))]);
        for (width, height) in [(1, 1), (3, 200), (200, 4), (40, 30)] {
            let mut pixels = vec![9; width * height * 4];
            Timeline::new(300.0).draw(&mut pixels, width, &log, 0.016);
        }
    }
}
