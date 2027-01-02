mod capture;
mod config;
mod events;
mod screen;

use std::io::{self, IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::event::{self, Event};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use capture::Capture;
use screen::{Screen, Wait};
use terminal_acid_core::audio::{Analyser, BUFFER, Source};
use terminal_acid_core::input::{KeyEvent, Mouse, MouseButton};
use terminal_acid_core::log::Log;
use terminal_acid_core::marks::Notes;
use terminal_acid_core::rack::Rack;
use terminal_acid_core::render::{Renderer, Uniforms};
use terminal_acid_core::settings::Graphics;
use terminal_acid_core::storage::Folder;
use terminal_acid_core::timeline::Timeline;
use terminal_acid_core::view::{Action, View};
use terminal_acid_core::{audio, beat, convert, marks, rack, status};

const HELP: &str = "\
terminal-acid: a music visualiser for the terminal

Usage: terminal-acid [options]

  --mic              listen to the microphone
  --system           listen to what the computer is playing (default)
  --demo             use a built-in test sound (makes no noise)
  --patch PATCH      start with a patch you saved, or a list of components, such
                     as cube,kaleidoscope,trails (default: the starting rack)
  --sweep[=MINUTES]  look for good patches by itself, for 10 minutes by default
  --gallery          look through what the sweeps found, and keep what you like
  --mark FILE        press d whenever you hear a drop, to check the detection;
                     saves how loud each band is, about 40 MB an hour, not the sound
  --check FILE       list the drops that the old and new ways of detecting them
                     find, and why, next to those you marked
  --graphics KIND    kitty or blocks (default: whichever the terminal supports)
  --snapshot FILE    play the demo for 5 seconds and save the last frame as a PNG
  -h, --help         show this help

Build your visuals live: stack up components, bring them in and out, and connect
their sliders to the music.

Keys: shift with an arrow  select a component    space  bring it in or out
      g  surprise me    m  mutate it    u  undo
      x  no, not this one    z  worse: it is unpleasant to look at
      A  let it change by itself, on drops and beats
      s  save a patch   l  load one   b  look through the gallery
      e  open or close the controls    ?  show all the keys
      t  show the last minute of the music, and when the triggers fired; again for its
         pitches, and again to close it
      i  switch between microphone and system audio
      +/-  sensitivity    q  quit
      F11  full screen: only the picture, until F11 or esc

Edits in crates/core/src/shaders show up as soon as you save. A new .wgsl file
in its components folder, with a .toml file beside it, becomes a new component.

Every start is the same, unless you save something: s saves a patch, and D in the
controls makes a slider's value your default. Your files are in
~/.config/terminal-acid, and edits to them show up at once too.";

struct Options {
    /// What to use instead of what the settings say.
    source: Option<Source>,
    graphics: Option<Graphics>,
    snapshot: Option<String>,
    /// The name of a patch, or a list of components.
    patch: Option<String>,
    /// Fill the gallery without showing anything, for this many minutes if it says so.
    sweep: Option<Option<f32>>,
    gallery: bool,
    /// Where to save the drops you mark, and where to read them from.
    mark: Option<String>,
    check: Option<String>,
}

fn options() -> Result<Option<Options>> {
    let mut o = Options {
        source: None,
        graphics: None,
        snapshot: None,
        patch: None,
        sweep: None,
        gallery: false,
        mark: None,
        check: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mic" => o.source = Some(Source::Mic),
            "--system" => o.source = Some(Source::System),
            "--demo" => o.source = Some(Source::Demo),
            "--patch" => o.patch = Some(args.next().context("--patch needs a name")?),
            "--graphics" => {
                o.graphics = Some(match args.next().as_deref() {
                    Some("kitty") => Graphics::Kitty,
                    Some("blocks") => Graphics::Blocks,
                    _ => bail!("--graphics needs kitty or blocks"),
                })
            }
            "--snapshot" => o.snapshot = Some(args.next().context("--snapshot needs a file name")?),
            "--sweep" => o.sweep = Some(None),
            "--mark" => o.mark = Some(args.next().context("--mark needs a file name")?),
            "--check" => o.check = Some(args.next().context("--check needs a file name")?),
            "--gallery" => o.gallery = true,
            "-h" | "--help" => return Ok(None),
            other if other.starts_with("--patch=") => o.patch = Some(other[8..].to_owned()),
            other if other.starts_with("--sweep=") => {
                let minutes = other[8..].parse().ok();
                o.sweep = Some(Some(
                    minutes
                        .filter(|m| (0.0..=10_000.0).contains(m))
                        .context("--sweep= needs a number of minutes")?,
                ));
            }
            other => bail!("unknown option {other} (try --help)"),
        }
    }
    Ok(Some(o))
}

fn main() -> Result<()> {
    let Some(options) = options()? else {
        println!("{HELP}");
        return Ok(());
    };
    if let Some(path) = &options.check {
        let report = marks::check(path.as_ref(), beat::STEP);
        println!(
            "{}",
            report.map_err(anyhow::Error::msg).context(path.clone())?
        );
        return Ok(());
    }
    let folder = config::folder();
    if let Some(folder) = &folder {
        for news in convert::run(folder) {
            eprintln!("{news}");
        }
    }
    let mut rack = Rack::load(folder.map(Folder));
    // Once the program closes, this is still in the terminal.
    let warn = |rack: &Rack| rack.mistakes().iter().for_each(|m| eprintln!("{m}"));
    if let Some(minutes) = options.sweep {
        warn(&rack);
        let mut renderer = Renderer::new(16, 16)?;
        let minutes = minutes.unwrap_or(rack.config.sweep_minutes);
        let time = Duration::from_secs_f32(minutes * 60.0);
        return sweep(&mut rack, &mut renderer, time);
    }
    let started = rack.start(options.patch.as_deref());
    warn(&rack);
    started.map_err(anyhow::Error::msg)?;
    if options.gallery {
        rack.open_gallery().map_err(anyhow::Error::msg)?;
    }
    match &options.snapshot {
        Some(path) => snapshot(path, &mut rack),
        None => {
            let result = run(&options, &mut rack);
            rack.keep();
            result
        }
    }
}

fn sweep(rack: &mut Rack, renderer: &mut Renderer, time: Duration) -> Result<()> {
    let live = io::stdout().is_terminal();
    let show = |line| {
        if live {
            print!("\r{line} | ctrl-c stops\x1b[K");
            let _ = io::stdout().flush();
        }
    };
    let report = rack
        .sweep(renderer, time, &*stop_signals()?, show)
        .map_err(anyhow::Error::msg)?;
    if live {
        print!("\r\x1b[K");
    }
    println!("{report}");
    Ok(())
}

/// Set when being killed, or when the window closes, to stop in an orderly way.
fn stop_signals() -> Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGTERM, SIGHUP, SIGINT] {
        signal_hook::flag::register(signal, stop.clone())?;
    }
    Ok(stop)
}

fn run(options: &Options, rack: &mut Rack) -> Result<()> {
    // Open the GPU before touching the terminal, so errors print normally.
    let mut renderer = Renderer::new(16, 16)?;
    let mut capture = Capture::start(options.source.unwrap_or(rack.config.input));
    let mut analyser = Analyser::new();
    let mut usual_gain = rack.config.sensitivity.value;
    analyser.gain = usual_gain;
    if let Some(path) = &options.mark {
        let notes = Notes::open(path).with_context(|| format!("could not write {path}"))?;
        analyser.beats.notes = Some(notes);
    }
    let stop = stop_signals()?;
    let mut screen = Screen::open(
        options
            .graphics
            .or(rack.config.graphics)
            .unwrap_or_else(screen::detect),
        &rack.config,
    )?;
    let mut view = View::new(&rack.config, screen.room());
    // It is written all the time, so that the timeline is full when you open it. With as
    // much as it can ever show, a longer one is full at once too.
    let seconds = &rack.config.timeline;
    let mut log = Log::new(seconds.max, capture.source);
    let mut timeline = Timeline::new(seconds.value);
    let (w, h) = screen.picture_size();
    renderer.resize(w, h);

    let start = Instant::now();
    let mut last = start;
    let mut next = start;
    let mut samples = vec![0.0; BUFFER];
    let mut pixels = Vec::new();
    let mut quit = false;
    let (mut shown, mut shown_since, mut shown_fps) = (0u32, start, 0.0);

    loop {
        let mut resized = false;
        while !stop.load(Ordering::Relaxed) {
            match screen::wait(next.saturating_duration_since(Instant::now()))? {
                Wait::Input => {}
                Wait::Nothing => break,
                Wait::Closed => {
                    quit = true;
                    break;
                }
            }
            let mut pressed = None;
            match event::read()? {
                Event::Key(key) => pressed = events::key(key),
                Event::Mouse(event) => {
                    let mouse = events::mouse(event.kind);
                    // A click on a button is the same as its key, but isn't typed into a
                    // name.
                    if mouse == Some(Mouse::Down(MouseButton::Left)) && !view.typing(rack) {
                        pressed = screen.button(event.column, event.row).map(KeyEvent::from);
                    }
                    if let Some(mouse) = mouse.filter(|_| pressed.is_none() && view.controls()) {
                        let x = event.column as i32 - (screen.cols as i32 - rack::WIDTH as i32);
                        rack.mouse(mouse, x, event.row, screen.picture_rows());
                    }
                }
                Event::Resize(..) => {
                    screen.resized()?;
                    view.resized(screen.room());
                    resized = true;
                }
                _ => {}
            }
            if let Some(key) = pressed {
                match view.key(key, rack, screen.room(), analyser.beats.notes.is_some()) {
                    Action::Nothing => {}
                    Action::Quit => quit = true,
                    Action::Mark => analyser.beats.notes.iter_mut().for_each(Notes::mark),
                    Action::SwitchInput => {
                        let source = if capture.source == Source::Mic {
                            Source::System
                        } else {
                            Source::Mic
                        };
                        capture = Capture::start(source);
                        log.input(source);
                        // The two sources differ hugely in level, so start afresh.
                        let gain = analyser.gain;
                        let mut notes = analyser.beats.notes.take();
                        if let Some(notes) = &mut notes {
                            notes.start();
                        }
                        analyser = Analyser::new();
                        analyser.beats.notes = notes;
                        analyser.gain = gain;
                    }
                    Action::Louder => {
                        analyser.gain = rack.config.sensitivity.louder(analyser.gain);
                    }
                    Action::Quieter => {
                        analyser.gain = rack.config.sensitivity.quieter(analyser.gain);
                    }
                }
            }
        }

        let now = Instant::now();
        // Keep a steady beat, but don't race to catch up after a stall.
        next = (next + screen.interval()).max(now);
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;

        let fresh = capture.latest(&mut samples);
        if quit || stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        analyser.beats.margin = rack.beat_threshold();
        analyser.beats.tempo.bar_beats = rack.config.bar.value;
        analyser.beats.hits.long = rack.drop_break();
        let levels = analyser.listen(&samples, fresh, dt);
        log.hear(&samples, fresh);

        // Full screen has no status line, unless something needs saying.
        let notes = analyser.beats.notes.as_ref();
        let needed = rack.error().is_some()
            || capture.error().is_some()
            || notes.is_some_and(|n| n.error().is_some())
            || rack.gallery_is_empty();
        resized |= screen.set_status_row(!view.full() || needed);
        view.settle(rack, screen.room());
        resized |= screen.set_sidebar(view.sidebar());
        resized |= screen.check_graphics();
        resized |= screen.set_up(&rack.config);
        if resized {
            let (w, h) = screen.picture_size();
            renderer.resize(w, h);
        }

        let size = renderer.size();
        let time = (now - start).as_secs_f32();
        let uniforms = Uniforms::new(size, time, dt, levels, analyser.scroll);
        rack.poll(&mut renderer);
        // You may have edited your settings. What you have changed since stays.
        let gain = rack.config.sensitivity.value;
        if analyser.gain == usual_gain {
            analyser.gain = gain;
        }
        usual_gain = gain;
        timeline.seconds = rack.config.timeline.value;
        // In this order, a change on a beat is in the very next picture.
        rack.run_auto(&levels, dt);
        rack.grant();
        rack.take_events().into_iter().for_each(|e| log.note(e));
        rack.update(&levels, time, dt);
        let (layers, blend) = (rack.layers(), rack.blend());
        renderer.frame_rack(&uniforms, &analyser, &layers, blend, &mut pixels)?;
        let look = view.timeline(rack, screen.room());
        timeline.draw(look, &mut pixels, size.0 as usize, &log, dt);

        let status = match capture.error() {
            _ if let Some(e) = rack.error() => Some(format!(" shader error: {e}")),
            _ if let Some(line) = rack.gallery_status() => {
                Some(status::gallery(line, analyser.beats.notes.as_ref()))
            }
            Some(e) => Some(format!(
                " {}: {e}  (i to switch input, q to quit)",
                capture.source.label()
            )),
            None => Some(status::line(
                capture.source.label(),
                &levels,
                &analyser,
                shown_fps,
                &rack.auto_status(),
                rack.news().filter(|_| !view.controls()),
                screen::status_room(screen.cols),
            )),
        };
        let sidebar = if view.controls() {
            rack.draw(screen.picture_rows())
        } else {
            Vec::new()
        };
        let panel = view.help(rack, screen.room());
        if screen.show(
            &mut pixels,
            size.0,
            size.1,
            &sidebar,
            panel.as_ref(),
            status.as_deref(),
        )? {
            shown += 1;
        }
        let window = shown_since.elapsed().as_secs_f32();
        if window >= 1.0 {
            shown_fps = shown as f32 / window;
            (shown, shown_since) = (0, now);
        }
    }
}

fn snapshot(path: &str, rack: &mut Rack) -> Result<()> {
    let size = (1280, 720);
    let mut renderer = Renderer::new(size.0, size.1)?;
    rack.poll(&mut renderer);
    if let Some(e) = rack.error() {
        bail!("shader error: {e}");
    }
    let mut analyser = Analyser::new();
    analyser.beats.tempo.bar_beats = rack.config.bar.value;
    let mut samples = vec![0.0; BUFFER];
    let mut pixels = Vec::new();
    let dt = 1.0 / 60.0;
    let begun = Instant::now();
    const FRAMES: u32 = 300;
    for i in 0..FRAMES {
        let time = i as f32 * dt;
        audio::demo(time, &mut samples);
        let levels = analyser.update(&samples, dt);
        let uniforms = Uniforms::new(size, time, dt, levels, analyser.scroll);
        rack.update(&levels, time, dt);
        renderer.frame_layers(&uniforms, &analyser, &rack.layers(), &mut pixels)?;
    }
    let ms = begun.elapsed().as_secs_f32() * 1000.0 / FRAMES as f32;

    let file =
        std::io::BufWriter::new(std::fs::File::create(path).context("could not create the PNG")?);
    let mut encoder = png::Encoder::new(file, size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(&pixels)?;
    println!(
        "Saved {path}: {ms:.1} ms per frame on {}",
        renderer.gpu_name
    );
    Ok(())
}
