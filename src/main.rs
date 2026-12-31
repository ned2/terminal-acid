mod audio;
mod beat;
mod config;
mod effects;
mod panel;
mod rack;
mod render;
mod screen;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use audio::{Analyser, BUFFER, Capture, Levels, Source};
use effects::Effects;
use panel::Panel;
use rack::Rack;
use render::{Renderer, Uniforms};
use screen::{Graphics, Screen, Wait};

const HELP: &str = "\
terminal-acid: a music visualiser for the terminal

Usage: terminal-acid [options]

  --mic              listen to the microphone
  --system           listen to what the computer is playing (default)
  --demo             use a built-in test sound (makes no noise)
  --effect NAME      start with this effect: ring, tunnel, kaleidoscope, fractal,
                     coral, horizon, matrix, or a file of your own
  --auto             change effect by itself
  --rack[=PATCH]     start in the rack, optionally with a patch you saved or a
                     list of components, such as --rack=cube,kaleidoscope,trails
  --sweep[=MINUTES]  look for good patches by itself, for 10 minutes by default
  --gallery          look through what the sweeps found, and keep what you like
  --graphics KIND    kitty or blocks (default: whichever the terminal supports)
  --snapshot FILE    render 5 seconds of the demo and save the last frame as a PNG
  -h, --help         show this help

Keys: n/p or 1-9  next, previous or numbered effect
      a  change effect by itself, about every 20 seconds, on a beat
      r  switch between the effects and the rack
      e  open or close the controls
      m  switch between microphone and system audio
      +/-  sensitivity    h  hide the status line    q  quit

The rack is for building your own visuals live: stack up components, bring them
in and out with 1-9, and connect their sliders to the music. Its other keys are
shown beside it.

Edits in src/shaders show up as soon as you save, and a new file in
src/shaders/effects or src/shaders/components becomes a new effect or component.";

struct Options {
    source: Source,
    graphics: Graphics,
    snapshot: Option<String>,
    effect: Option<String>,
    auto: bool,
    /// Start in the rack, with these components if any are named.
    rack: Option<String>,
    /// Fill the gallery for this many minutes, without showing anything.
    sweep: Option<f32>,
    gallery: bool,
}

fn options() -> Result<Option<Options>> {
    let mut o = Options {
        source: Source::System,
        graphics: Graphics::detect(),
        snapshot: None,
        effect: None,
        auto: false,
        rack: None,
        sweep: None,
        gallery: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mic" => o.source = Source::Mic,
            "--system" => o.source = Source::System,
            "--demo" => o.source = Source::Demo,
            "--effect" => o.effect = Some(args.next().context("--effect needs a name")?),
            "--auto" => o.auto = true,
            "--rack" => o.rack = Some(String::new()),
            "--graphics" => {
                o.graphics = match args.next().as_deref() {
                    Some("kitty") => Graphics::Kitty,
                    Some("blocks") => Graphics::Blocks,
                    _ => bail!("--graphics needs kitty or blocks"),
                }
            }
            "--snapshot" => o.snapshot = Some(args.next().context("--snapshot needs a file name")?),
            "--sweep" => o.sweep = Some(10.0),
            "--gallery" => o.gallery = true,
            "-h" | "--help" => return Ok(None),
            other if other.starts_with("--rack=") => o.rack = Some(other[7..].to_owned()),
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

/// How far `u.travel` moves on this frame. Sliders with these names steer it:
/// `speed` scales everything, `drift` is the steady part, which hurries when
/// it's loud, and `surge` is how far each beat throws it forward.
fn travel(panel: &Panel, l: Levels, dt: f32) -> f32 {
    let slider = |name, default| panel.value(name).unwrap_or(default);
    let steady = slider("drift", 1.0) * (0.35 + 0.65 * l.bass) * dt;
    slider("speed", 1.0) * (steady + slider("surge", 0.0) * l.surge)
}

fn main() -> Result<()> {
    let Some(options) = options()? else {
        println!("{HELP}");
        return Ok(());
    };
    let mut effects = Effects::load();
    if let Some(name) = &options.effect
        && !effects.select_name(name)
    {
        bail!(
            "no effect called {name}; there are: {}",
            effects.names().collect::<Vec<_>>().join(", ")
        );
    }
    let mut rack = Rack::load();
    if let Some(minutes) = options.sweep {
        let mut renderer = Renderer::new(16, 16)?;
        let time = Duration::from_secs_f32(minutes * 60.0);
        return rack
            .sweep(&mut renderer, time, &*stop_signals()?)
            .map_err(anyhow::Error::msg);
    }
    rack.start(options.rack.as_deref())
        .map_err(anyhow::Error::msg)?;
    if options.gallery {
        rack.open_gallery().map_err(anyhow::Error::msg)?;
    }
    match &options.snapshot {
        Some(path) => snapshot(path, &effects, options.rack.is_some().then_some(rack)),
        None => {
            let mut panel = Panel::new(panel::load_saved());
            let result = run(&options, effects, &mut panel, &mut rack);
            rack.keep();
            panel.keep_rack_settings();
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

fn run(options: &Options, mut effects: Effects, panel: &mut Panel, rack: &mut Rack) -> Result<()> {
    // Open the GPU before touching the terminal, so errors print normally.
    let mut renderer = Renderer::new(16, 16)?;
    rack.set_beat_threshold(panel.beat_threshold());
    rack.set_patch_fade(panel.patch_fade());
    let mut shader_error = use_effect(&effects, &mut renderer, panel, true);
    let mut auto = options.auto;
    let mut travelled = 0.0;
    let mut capture = Capture::start(options.source);
    let mut analyser = Analyser::new();
    let stop = stop_signals()?;
    let mut screen = Screen::open(options.graphics)?;
    let (w, h) = screen.picture_size();
    renderer.resize(w, h);
    // Whether the rack is showing instead of the effects, and whether the
    // sidebar was open before it was.
    let (mut in_rack, mut was_open) = (options.rack.is_some() || options.gallery, false);
    if in_rack {
        toggle(panel, &mut screen, &mut renderer);
    }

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
    let mut show_status = true;
    let mut changed_at = start;
    let mut quit = false;
    let mut reopen = false;
    let (mut shown, mut shown_since, mut shown_fps) = (0u32, start, 0.0);

    loop {
        let showing = effects.name().to_owned();
        while !stop.load(Ordering::Relaxed) {
            match screen::wait(next.saturating_duration_since(Instant::now()))? {
                Wait::Input => {}
                Wait::Nothing => break,
                Wait::Closed => {
                    quit = true;
                    break;
                }
            }
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        quit = true
                    }
                    _ if in_rack && rack.stage_key(key) => {}
                    // Before anything else, or typing a "q" would quit.
                    _ if in_rack && panel.open && rack.typing() => {
                        rack.key(key);
                    }
                    KeyCode::Char('r') => {
                        in_rack = !in_rack;
                        // The rack is no use without its sidebar at first.
                        let open = in_rack || was_open;
                        if in_rack {
                            was_open = panel.open;
                        }
                        if panel.open != open {
                            toggle(panel, &mut screen, &mut renderer);
                        }
                        changed_at = Instant::now();
                    }
                    _ if in_rack && rack.play(key) => {}
                    KeyCode::Char('a' | 's' | 'l') if in_rack && !panel.open => {
                        toggle(panel, &mut screen, &mut renderer);
                        if panel.open {
                            rack.key(key);
                        }
                    }
                    KeyCode::Esc if in_rack && panel.open && rack.choosing() => {
                        rack.key(key);
                    }
                    KeyCode::Char('e') => toggle(panel, &mut screen, &mut renderer),
                    KeyCode::Esc if panel.open => toggle(panel, &mut screen, &mut renderer),
                    _ if in_rack && panel.open && rack.key(key) => {}
                    _ if !in_rack && panel.open && panel.key(key) => {}
                    KeyCode::Char('q') | KeyCode::Esc => quit = true,
                    KeyCode::Char('n') if !in_rack => effects.step(1),
                    KeyCode::Char('p') if !in_rack => effects.step(-1),
                    KeyCode::Char(c @ '1'..='9') if !in_rack => {
                        effects.select(c as usize - '1' as usize);
                    }
                    KeyCode::Char('a') if !in_rack => {
                        auto = !auto;
                        changed_at = Instant::now();
                    }
                    KeyCode::Char('m') => {
                        let source = if capture.source == Source::Mic {
                            Source::System
                        } else {
                            Source::Mic
                        };
                        capture = Capture::start(source);
                        // The two sources differ hugely in level, so start afresh.
                        let gain = analyser.gain;
                        analyser = Analyser::new();
                        analyser.gain = gain;
                    }
                    KeyCode::Char('+' | '=') => analyser.gain = (analyser.gain * 1.25).min(8.0),
                    KeyCode::Char('-') => analyser.gain = (analyser.gain / 1.25).max(0.125),
                    KeyCode::Char('h') => show_status = !show_status,
                    _ => {}
                },
                Event::Mouse(mouse) => {
                    let pressed = mouse.kind == MouseEventKind::Down(MouseButton::Left);
                    if pressed && show_status && screen.on_button(mouse.column, mouse.row) {
                        toggle(panel, &mut screen, &mut renderer);
                    } else if panel.open {
                        let x = mouse.column as i32 - (screen.cols as i32 - panel::WIDTH as i32);
                        if in_rack {
                            rack.mouse(mouse, x, screen.picture_rows());
                        } else if let Some(by) = panel.mouse(mouse, x, screen.picture_rows()) {
                            effects.step(by);
                        }
                    }
                }
                Event::Resize(..) => {
                    screen.resized()?;
                    if panel.open && !has_room(&screen) {
                        toggle(panel, &mut screen, &mut renderer);
                    }
                    let (w, h) = screen.picture_size();
                    renderer.resize(w, h);
                }
                _ => {}
            }
        }

        if !panel.open {
            rack.close_menu();
        }
        // The taste test and the gallery hide the sidebar, which is about the rack.
        if rack.on_stage() && panel.open {
            toggle(panel, &mut screen, &mut renderer);
            reopen = true;
        } else if !rack.on_stage() && std::mem::take(&mut reopen) && !panel.open {
            toggle(panel, &mut screen, &mut renderer);
        }

        let now = Instant::now();
        // Keep a steady beat, but don't race to catch up after a stall.
        next = (next + interval).max(now);
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;

        capture.latest(&mut samples);
        // The settings, changed from whichever sidebar is showing.
        if in_rack {
            panel.set_beat_threshold(rack.beat_threshold());
            panel.set_patch_fade(rack.patch_fade());
        } else {
            rack.set_beat_threshold(panel.beat_threshold());
        }
        if quit || stop.load(Ordering::Relaxed) {
            return Ok(()); // only now, so that the last change isn't lost
        }
        analyser.beats.margin = panel.beat_threshold();
        let levels = analyser.update(&samples, dt);

        // Wait for a beat to change on, but not for ever.
        let shown_for = changed_at.elapsed().as_secs_f32();
        if auto && !in_rack && ((shown_for > 20.0 && levels.beat == 1.0) || shown_for > 26.0) {
            effects.step(1);
        }
        let edited = effects.poll();
        let switched = effects.name() != showing;
        if switched || edited {
            shader_error = use_effect(&effects, &mut renderer, panel, !switched);
        }
        if switched {
            changed_at = now;
        }
        travelled += travel(panel, levels, dt);

        let size = renderer.size();
        let time = (now - start).as_secs_f32();
        let uniforms = Uniforms::new(size, time, dt, levels, travelled, analyser.scroll);
        if in_rack {
            rack.poll(&mut renderer);
            rack.grant(&mut renderer);
            rack.update(&levels, time, dt);
            renderer.frame_rack(
                &uniforms,
                &analyser,
                &rack.layers(),
                rack.blend(),
                &mut pixels,
            )?;
        } else {
            renderer.frame(&uniforms, &analyser, &panel.values(), &mut pixels)?;
        }

        let (name, keys, error) = if in_rack {
            (
                "rack",
                "1-9 in/out  g surprise  v vary  u undo  r presets",
                rack.error(),
            )
        } else {
            (
                effects.name(),
                "n/p effect  a auto  r rack",
                shader_error.as_deref(),
            )
        };
        let status = match (show_status, capture.error()) {
            _ if let Some(e) = error => Some(format!(" shader error: {e}")),
            _ if in_rack && rack.on_stage() => rack.stage_status(show_status),
            (_, Some(e)) => Some(format!(
                " {}: {e}  (m to switch source, q to quit)",
                capture.source.label()
            )),
            (false, None) => None,
            (true, None) => Some(format!(
                " {}{} | {} | bass {} mid {} treble {} beat {} | gain {:.2} | {shown_fps:.0} fps | {keys}  m source  +/- gain  q quit",
                name,
                if auto && !in_rack { " (auto)" } else { "" },
                capture.source.label(),
                meter(levels.bass),
                meter(levels.mid),
                meter(levels.treble),
                if levels.beat > 0.4 { '●' } else { '·' },
                analyser.gain,
            )),
        };
        let sidebar = match (panel.open, in_rack) {
            (false, _) => Vec::new(),
            (true, true) => rack.draw(screen.picture_rows()),
            (true, false) => panel.draw(screen.picture_rows()),
        };
        if screen.show(&pixels, size.0, size.1, &sidebar, status.as_deref())? {
            shown += 1;
        }
        let window = shown_since.elapsed().as_secs_f32();
        if window >= 1.0 {
            shown_fps = shown as f32 / window;
            (shown, shown_since) = (0, now);
            panel.keep_rack_settings();
        }
    }
}

/// Switches to the current effect. If it doesn't compile, the last one that did
/// stays on screen and the error is returned.
fn use_effect(
    effects: &Effects,
    renderer: &mut Renderer,
    panel: &mut Panel,
    fresh: bool,
) -> Option<String> {
    let source = effects.source();
    let params = panel::parse(&source).and_then(|p| renderer.reload(&source, fresh).map(|()| p));
    match params {
        Ok(params) => {
            panel.show(effects.name(), effects.title(), params);
            None
        }
        Err(e) => Some(effects.locate(&e)),
    }
}

/// The sidebar needs space for itself and a picture worth looking at.
fn has_room(screen: &Screen) -> bool {
    screen.cols >= panel::WIDTH + 20
}

fn toggle(panel: &mut Panel, screen: &mut Screen, renderer: &mut Renderer) {
    panel.open = !panel.open && has_room(screen);
    screen.set_sidebar(if panel.open { panel::WIDTH } else { 0 });
    let (w, h) = screen.picture_size();
    renderer.resize(w, h);
}

/// A one-character level meter; the middle is the recent average.
fn meter(level: f32) -> char {
    [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((level * 4.0) as usize).min(8)]
}

fn snapshot(path: &str, effects: &Effects, mut rack: Option<Rack>) -> Result<()> {
    let size = (1280, 720);
    let mut renderer = Renderer::new(size.0, size.1)?;
    let mut panel = Panel::new(Default::default());
    if let Some(e) = use_effect(effects, &mut renderer, &mut panel, true) {
        bail!("shader error: {e}");
    }
    if let Some(rack) = &mut rack {
        rack.poll(&mut renderer);
        if let Some(e) = rack.error() {
            bail!("shader error: {e}");
        }
    }
    let params = panel.values();
    let mut travelled = 0.0;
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
        travelled += travel(&panel, levels, dt);
        let uniforms = Uniforms::new(size, time, dt, levels, travelled, analyser.scroll);
        if let Some(rack) = &mut rack {
            rack.update(&levels, time, dt);
            renderer.frame_layers(&uniforms, &analyser, &rack.layers(), &mut pixels)?;
        } else {
            renderer.frame(&uniforms, &analyser, &params, &mut pixels)?;
        }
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
