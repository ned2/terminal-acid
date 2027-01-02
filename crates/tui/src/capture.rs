//! Listens to the microphone, to what the computer is playing, or to the demo.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use libpulse_binding::{def::BufferAttr, sample, stream::Direction};
use libpulse_simple_binding::Simple;

use terminal_acid_core::audio::{BUFFER, RATE, Source, demo};

/// Samples per read: about 5 ms.
const CHUNK: usize = 256;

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
