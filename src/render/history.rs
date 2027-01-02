//! Keeps what some components saw underneath over the last moments, for earlier()
//! in history.wgsl.

use std::collections::VecDeque;
use std::thread::JoinHandle;

use anyhow::Result;
use bytemuck::{Pod, Zeroable};

use super::{HISTORY_FORMAT, REMEMBER, Renderer, compile, pictures};

/// How many pictures there are, which is about two seconds of them.
const PICTURES: u32 = 128;
/// How many pixels each has at most. With this, a history takes 66 MB.
const PIXELS: f32 = 480.0 * 270.0;
/// One with fewer pixels than this in each is made at once.
const SMALL: u32 = 160 * 90 + 1;
/// Seconds between two pictures, at least. Otherwise a fast screen would fill it up
/// in no time.
const GAP: f64 = 1.0 / 75.0;
/// After a longer stop than this, what came before is of no use.
const STOP: f32 = 2.0;
/// An unused one is kept for so many frames, in case it is wanted again.
const PATIENCE: u32 = 300;

/// Where to look in a history. Must match the end of `Me` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default, Debug, PartialEq)]
pub struct Moment {
    newest: f32,
    kept: f32,
    /// How many there are for each second.
    rate: f32,
    /// How long ago the newest was, in seconds.
    age: f32,
}

/// When the pictures in a history were made.
#[derive(Default)]
struct Times {
    now: f64,
    /// Oldest first.
    times: VecDeque<f64>,
    newest: u32,
}

impl Times {
    /// Goes on by one frame. Says where to put its picture, if it should be kept.
    fn next(&mut self, dt: f32) -> Option<u32> {
        if dt > STOP {
            self.times.clear();
        }
        self.now += f64::from(dt);
        if self.times.back().is_some_and(|t| self.now - t < GAP) {
            return None;
        }
        self.times.push_back(self.now);
        if self.times.len() > PICTURES as usize {
            self.times.pop_front();
        }
        self.newest = (self.newest + 1) % PICTURES;
        Some(self.newest)
    }

    fn moment(&self) -> Moment {
        let (Some(first), Some(last)) = (self.times.front(), self.times.back()) else {
            return Moment::default();
        };
        let count = self.times.len();
        Moment {
            newest: self.newest as f32,
            kept: count as f32,
            rate: if count > 1 {
                ((count - 1) as f64 / (last - first)) as f32
            } else {
                60.0
            },
            age: (self.now - last) as f32,
        }
    }
}

pub struct History {
    size: (u32, u32),
    /// All the pictures together, to read.
    pub all: wgpu::TextureView,
    /// One by one, to draw into.
    each: Vec<wgpu::TextureView>,
    /// Its size, for remember.wgsl.
    pub params: wgpu::Buffer,
    times: Times,
}

impl History {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32)) -> Self {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let texture = pictures(device, size, PICTURES, HISTORY_FORMAT, usage);
        let layer = |i| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: i,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        let params = super::make_buffer(device, 8, wgpu::BufferUsages::UNIFORM);
        let numbers = [size.0 as f32, size.1 as f32];
        queue.write_buffer(&params, 0, bytemuck::cast_slice(&numbers));
        Self {
            size,
            all: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            each: (0..PICTURES).map(layer).collect(),
            params,
            times: Times::default(),
        }
    }

    /// Goes on by one frame, and says what to draw its picture into, if anything.
    pub fn next(&mut self, dt: f32) -> Option<&wgpu::TextureView> {
        let i = self.times.next(dt)?;
        Some(&self.each[i as usize])
    }

    pub fn moment(&self) -> Moment {
        self.times.moment()
    }

    /// Whether it still does for a picture of this size. Small differences are fine,
    /// so that pulling at a window doesn't start it again all the time.
    pub fn suits(&self, size: (u32, u32)) -> bool {
        let want = size_for(size);
        let near = |a: u32, b: u32| a.abs_diff(b) * 5 <= b;
        near(self.size.0, want.0) && near(self.size.1, want.1)
    }
}

/// The size of the pictures in a history: of the same shape, but not too big.
fn size_for((width, height): (u32, u32)) -> (u32, u32) {
    let scale = (PIXELS / (width as f32 * height as f32)).sqrt().min(1.0);
    let scaled = |n: u32| ((n as f32 * scale).round() as u32).max(1);
    (scaled(width), scaled(height))
}

/// What all histories need, and one that is out of use for now.
pub struct Recorder {
    pub pipeline: wgpu::RenderPipeline,
    pub me: wgpu::Buffer,
    spare: Option<History>,
    idle: u32,
    /// One that is being made.
    coming: Option<JoinHandle<History>>,
}

impl Recorder {
    pub fn new(r: &Renderer, layout: &wgpu::BindGroupLayout, me: wgpu::Buffer) -> Result<Self> {
        let source = crate::rack::complete(include_str!("../shaders/remember.wgsl"));
        let pipeline =
            compile(&r.device, layout, &source, &REMEMBER).map_err(anyhow::Error::msg)?;
        Ok(Self {
            pipeline,
            me,
            spare: None,
            idle: 0,
            coming: None,
        })
    }

    /// An empty history, or nothing yet. Getting this much memory takes longer than a
    /// frame, so that is done on the side. Ask again on the next frame.
    pub fn history(&mut self, r: &Renderer) -> Option<History> {
        if let Some(old) = self.spare.take_if(|h| h.suits(r.size())) {
            return Some(History {
                times: Times::default(),
                ..old
            });
        }
        let size = size_for(r.size());
        if size.0 * size.1 < SMALL {
            return Some(History::new(&r.device, &r.queue, size));
        }
        if self.coming.is_none() {
            let (device, queue) = (r.device.clone(), r.queue.clone());
            let make = move || History::new(&device, &queue, size);
            self.coming = Some(std::thread::spawn(make));
        }
        None
    }

    pub fn take_spare(&mut self) -> Option<History> {
        self.spare.take()
    }

    pub fn give_back(&mut self, history: Option<History>) {
        if history.is_some() {
            self.spare = history;
            self.idle = 0;
        }
    }

    /// Call this every frame, to let go of memory that nothing uses.
    pub fn tidy(&mut self) {
        if let Some(made) = self.coming.take_if(|c| c.is_finished()) {
            self.give_back(made.join().ok());
        }
        self.idle += 1;
        if self.idle > PATIENCE {
            self.spare = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_knows_when_its_pictures_were_made() {
        for (fps, kept) in [(30.0, 30.0), (60.0, 60.0), (144.0, 72.0), (240.0, 60.0)] {
            let mut times = Times::default();
            assert_eq!(times.moment(), Moment::default());
            assert!(times.next(1.0 / fps).is_some());
            assert_eq!((times.moment().kept, times.moment().age), (1.0, 0.0));
            for _ in 0..(fps * 10.0) as u32 {
                times.next(1.0 / fps);
            }
            let m = times.moment();
            assert!((m.rate - kept).abs() < 0.5, "{fps}: {m:?}");
            assert!(m.kept == 128.0 && m.newest < 128.0, "{fps}: {m:?}");
            assert!(m.age < 1.0 / 60.0, "{fps}: {m:?}");
        }
        let mut times = Times::default();
        (0..9).for_each(|_| _ = times.next(0.02));
        assert_eq!(times.moment().kept, 9.0);
        times.next(5.0);
        assert_eq!(times.moment().kept, 1.0);
    }

    #[test]
    fn memory_is_used_again_soon_or_let_go() {
        let r = Renderer::new(64, 36).unwrap();
        let me = super::super::make_buffer(&r.device, 64, wgpu::BufferUsages::UNIFORM);
        let layout = super::super::make_layout(&r.device);
        let mut recorder = Recorder::new(&r, &layout, me).unwrap();
        for (frames, kept) in [(10, true), (400, false)] {
            let mut history = recorder.history(&r).unwrap();
            history.next(0.1);
            recorder.give_back(Some(history));
            (0..frames).for_each(|_| recorder.tidy());
            let spare = recorder.take_spare();
            assert_eq!(spare.is_some(), kept);
            recorder.give_back(spare);
            let again = recorder.history(&r).unwrap();
            assert_eq!(again.moment(), Moment::default(), "it starts empty");
        }
    }

    #[test]
    fn a_history_has_the_shape_of_the_picture() {
        assert_eq!(size_for((1280, 720)), (480, 270));
        assert_eq!(size_for((64, 36)), (64, 36));
        let (w, h) = size_for((300, 1200));
        assert!(w * h <= 130_000 && (h as f32 / w as f32 - 4.0).abs() < 0.05);
    }
}
