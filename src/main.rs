mod audio;
mod beat;
mod config;
mod drops;
mod help;
mod hits;
mod marks;
mod rack;
mod render;
mod screen;
mod shaders;
mod slider;
mod tempo;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use audio::{Analyser, BUFFER, Capture, Source};
use marks::Notes;
use rack::Rack;
use render::{Renderer, Uniforms};
use screen::{Graphics, Screen, Wait};

const HELP: &str = "\
terminal-acid: a music visualiser for the terminal

Usage: terminal-acid [options]

  --mic              listen to the microphone
  --system           listen to what the computer is playing (default)
  --demo             use a built-in test sound (makes no noise)
  --patch PATCH      start with a patch you saved, or a list of components, such
                     as cube,kaleidoscope,trails (default: the last one you had)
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
      A  let it change by itself, on drops and beats
      s  save a patch   l  load one   b  look through the gallery
      e  open or close the controls    ?  show all the keys
      i  switch between microphone and system audio
      +/-  sensitivity    q  quit
      F11  full screen: only the picture, until F11 or esc

Edits in src/shaders show up as soon as you save, and a new file in
src/shaders/components becomes a new component.";

struct Options {
    source: Source,
    graphics: Graphics,
    snapshot: Option<String>,
    /// The name of a patch, or a list of components.
    patch: Option<String>,
    /// Fill the gallery for this many minutes, without showing anything.
    sweep: Option<f32>,
    gallery: bool,
    /// Where to save the drops you mark, and where to read them from.
    mark: Option<String>,
    check: Option<String>,
}

fn options() -> Result<Option<Options>> {
    let mut o = Options {
        source: Source::System,
        graphics: Graphics::detect(),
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
            "--mic" => o.source = Source::Mic,
            "--system" => o.source = Source::System,
            "--demo" => o.source = Source::Demo,
            "--patch" => o.patch = Some(args.next().context("--patch needs a name")?),
            "--graphics" => {
                o.graphics = match args.next().as_deref() {
                    Some("kitty") => Graphics::Kitty,
                    Some("blocks") => Graphics::Blocks,
                    _ => bail!("--graphics needs kitty or blocks"),
                }
            }
            "--snapshot" => o.snapshot = Some(args.next().context("--snapshot needs a file name")?),
            "--sweep" => o.sweep = Some(10.0),
            "--mark" => o.mark = Some(args.next().context("--mark needs a file name")?),
            "--check" => o.check = Some(args.next().context("--check needs a file name")?),
            "--gallery" => o.gallery = true,
            "-h" | "--help" => return Ok(None),
            other if other.starts_with("--patch=") => o.patch = Some(other[8..].to_owned()),
            other if other.starts_with("--sweep=") => {
                let minutes = other[8..].parse().ok();
                o.sweep = Some(
                    minutes
                        .filter(|m| (0.0..=10_000.0).contains(m))
                        .context("--sweep= needs a number of minutes")?,
                );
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
    let mut rack = Rack::load();
    if let Some(minutes) = options.sweep {
        let mut renderer = Renderer::new(16, 16)?;
        let time = Duration::from_secs_f32(minutes * 60.0);
        return rack
            .sweep(&mut renderer, time, &*stop_signals()?)
            .map_err(anyhow::Error::msg);
    }
    rack.start(options.patch.as_deref())
        .map_err(anyhow::Error::msg)?;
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
    let mut capture = Capture::start(options.source);
    let mut analyser = Analyser::new();
    if let Some(path) = &options.mark {
        let notes = Notes::open(path).with_context(|| format!("could not write {path}"))?;
        analyser.beats.notes = Some(notes);
    }
    let stop = stop_signals()?;
    let mut screen = Screen::open(options.graphics)?;
    // Whether the sidebar is showing.
    let mut open = false;
    let (w, h) = screen.picture_size();
    renderer.resize(w, h);

    // Blocks cost far more bytes per frame than Kitty graphics.
    let fps = if options.graphics == Graphics::Kitty {
        60.0
    } else {
        30.0
    };
    let interval = Duration::from_secs_f64(1.0 / fps);
    let start = Instant::now();
    let mut last = start;
    let mut next = start;
    let mut samples = vec![0.0; BUFFER];
    let mut pixels = Vec::new();
    let mut quit = false;
    let mut reopen = false;
    // Whether the picture has the whole screen, and the sidebar was open before.
    let mut full = false;
    let mut open_before = false;
    // The list of keys, and whether that was showing before.
    let mut help = false;
    let mut help_before = false;
    let (mut shown, mut shown_since, mut shown_fps) = (0u32, start, 0.0);

    loop {
        while !stop.load(Ordering::Relaxed) {
            match screen::wait(next.saturating_duration_since(Instant::now()))? {
                Wait::Input => {}
                Wait::Nothing => break,
                Wait::Closed => {
                    quit = true;
                    break;
                }
            }
            let mut event = event::read()?;
            // A click on a button is the same as its key, but isn't typed into a name.
            if let Event::Mouse(mouse) = event
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && !(open && rack.typing())
                && let Some(key) = screen.button(mouse.column, mouse.row)
            {
                event = Event::Key(key.into());
            }
            match event {
                Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        quit = true
                    }
                    // Even in the gallery, but not while typing a name.
                    KeyCode::F(11) if !(open && rack.typing()) => {
                        full = !full;
                        if full {
                            help_before = std::mem::take(&mut help);
                            open_before = open || std::mem::take(&mut reopen);
                            if open {
                                toggle(&mut open, &mut screen, &mut renderer);
                            }
                        } else {
                            help |= help_before;
                            if open_before && rack.in_gallery() {
                                reopen = true;
                            } else if open_before && !open {
                                toggle(&mut open, &mut screen, &mut renderer);
                            }
                        }
                    }
                    _ if rack.gallery_key(key) => {}
                    // Before anything else, or typing a "q" would quit.
                    _ if open && rack.typing() => {
                        rack.key(key);
                    }
                    KeyCode::Char('d') if let Some(notes) = &mut analyser.beats.notes => {
                        notes.mark()
                    }
                    _ if rack.play(key) => {}
                    KeyCode::Char('a' | 's' | 'l') if !open => {
                        toggle(&mut open, &mut screen, &mut renderer);
                        if open {
                            rack.key(key);
                        }
                    }
                    KeyCode::Esc if open && rack.choosing() => {
                        rack.key(key);
                    }
                    KeyCode::Char('?') => {
                        toggle_help(&mut help, &mut open, &mut screen, &mut renderer)
                    }
                    KeyCode::Esc if help => help = false,
                    KeyCode::Char('e') => toggle(&mut open, &mut screen, &mut renderer),
                    KeyCode::Esc if open => toggle(&mut open, &mut screen, &mut renderer),
                    _ if open && rack.key(key) => {}
                    KeyCode::Esc if full => {
                        full = false;
                        help = help_before;
                        if open_before {
                            toggle(&mut open, &mut screen, &mut renderer);
                        }
                    }
                    KeyCode::Char('q') | KeyCode::Esc => quit = true,
                    KeyCode::Char('i') => {
                        let source = if capture.source == Source::Mic {
                            Source::System
                        } else {
                            Source::Mic
                        };
                        capture = Capture::start(source);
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
                    KeyCode::Char('+' | '=') => analyser.gain = (analyser.gain * 1.25).min(8.0),
                    KeyCode::Char('-') => analyser.gain = (analyser.gain / 1.25).max(0.125),
                    _ => {}
                },
                Event::Mouse(mouse) => {
                    if open {
                        let x = mouse.column as i32 - (screen.cols as i32 - rack::WIDTH as i32);
                        rack.mouse(mouse, x, screen.picture_rows());
                    }
                }
                Event::Resize(..) => {
                    screen.resized()?;
                    if open && !has_room(&screen) {
                        toggle(&mut open, &mut screen, &mut renderer);
                    }
                    let (w, h) = screen.picture_size();
                    renderer.resize(w, h);
                }
                _ => {}
            }
        }

        if !open {
            rack.controls_closed();
        }
        // The gallery hides the sidebar, as its patches aren't in it.
        if rack.in_gallery() && open {
            toggle(&mut open, &mut screen, &mut renderer);
            reopen = true;
        } else if !rack.in_gallery() && std::mem::take(&mut reopen) && !open {
            toggle(&mut open, &mut screen, &mut renderer);
        }

        let now = Instant::now();
        // Keep a steady beat, but don't race to catch up after a stall.
        next = (next + interval).max(now);
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;

        let fresh = capture.latest(&mut samples);
        if quit || stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        analyser.beats.margin = rack.beat_threshold();
        analyser.beats.hits.long = rack.drop_break();
        let levels = analyser.listen(&samples, fresh, dt);

        // Full screen has no status line, unless something needs saying.
        let needed = rack.error().is_some() || capture.error().is_some();
        if screen.set_status_row(!full || needed) {
            let (w, h) = screen.picture_size();
            renderer.resize(w, h);
        }

        let size = renderer.size();
        let time = (now - start).as_secs_f32();
        let uniforms = Uniforms::new(size, time, dt, levels, analyser.scroll);
        rack.poll(&mut renderer);
        // In this order, a change on a beat is in the very next picture.
        rack.run_auto(&levels, dt);
        rack.grant();
        rack.update(&levels, time, dt);
        let (layers, blend) = (rack.layers(), rack.blend());
        renderer.frame_rack(&uniforms, &analyser, &layers, blend, &mut pixels)?;

        let status = match capture.error() {
            _ if let Some(e) = rack.error() => Some(format!(" shader error: {e}")),
            _ if rack.in_gallery() => rack.gallery_status(),
            Some(e) => Some(format!(
                " {}: {e}  (i to switch input, q to quit)",
                capture.source.label()
            )),
            None => Some(format!(
                " {} | bass {} mid {} treble {} beat {} drop {} | {} | gain {:.2} | {shown_fps:.0} fps | {}{}",
                capture.source.label(),
                meter(levels.bass),
                meter(levels.mid),
                meter(levels.treble),
                if levels.beat > 0.4 { '●' } else { '·' },
                match levels.primed {
                    _ if levels.drop > 0.2 => '●',
                    true => '○',
                    false => '·',
                },
                match levels.bpm {
                    Some(bpm) => format!("{bpm:3.0} bpm"),
                    None => "  – bpm".into(),
                },
                analyser.gain,
                rack.auto_status(),
                match &analyser.beats.notes {
                    Some(notes) => format!(
                        " | {} | new drop {}",
                        notes.status(),
                        match &analyser.beats.drops {
                            new if new.since < 0.5 => '●',
                            new if new.primed => '○',
                            _ => '·',
                        }
                    ),
                    None => String::new(),
                },
            )),
        };
        let sidebar = if open {
            rack.draw(screen.picture_rows())
        } else {
            Vec::new()
        };
        help &= !open || help_fits(&screen);
        // The gallery has keys of its own, in the status line.
        let panel = (help && !rack.in_gallery())
            .then(|| help::layout(screen.picture_rows(), screen.picture_cols()).0);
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

fn help_fits(screen: &Screen) -> bool {
    help::layout(screen.picture_rows(), screen.picture_cols()).1
}

/// The sidebar needs space for itself and a picture worth looking at.
fn has_room(screen: &Screen) -> bool {
    screen.cols >= rack::WIDTH + 20
}

fn toggle(open: &mut bool, screen: &mut Screen, renderer: &mut Renderer) {
    *open = !*open && has_room(screen);
    screen.set_sidebar(if *open { rack::WIDTH } else { 0 });
    let (w, h) = screen.picture_size();
    renderer.resize(w, h);
}

fn toggle_help(help: &mut bool, open: &mut bool, screen: &mut Screen, renderer: &mut Renderer) {
    *help = !*help;
    // If there isn't space for both, the last one asked for stays.
    if *help && *open && !help_fits(screen) {
        toggle(open, screen, renderer);
    }
}

/// A one-character level meter; the middle is the recent average.
fn meter(level: f32) -> char {
    [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((level * 4.0) as usize).min(8)]
}

fn snapshot(path: &str, rack: &mut Rack) -> Result<()> {
    let size = (1280, 720);
    let mut renderer = Renderer::new(size.0, size.1)?;
    rack.poll(&mut renderer);
    if let Some(e) = rack.error() {
        bail!("shader error: {e}");
    }
    let mut analyser = Analyser::new();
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
