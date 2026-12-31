//! The sidebar of sliders, built from the `Params` struct in the shader.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::{fs, io};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::config;

pub const WIDTH: u16 = 42;
/// The shader's parameter buffer holds this many numbers.
pub const MAX_PARAMS: usize = 64;

// Columns inside the panel: " > label          ━━━━●─────── 0.50 "
const LABEL_WIDTH: usize = 15;
const TRACK_START: usize = 3 + LABEL_WIDTH;
const TRACK_WIDTH: usize = 16;
const HEADER: usize = 2;
const FOOTER: [&str; 5] = [
    "",
    " n/p or 1-9 effect   a auto-change",
    " drag or scroll   right-click resets",
    " ↑↓ pick  ←→ change  shift ←→ faster",
    " 0 reset  R reset all  s save  e close",
];

/// Shown below the sliders of every effect, with one value for them all.
const SHARED: [&str; 1] =
    ["beat_threshold: f32, // slider: Beat threshold, 0.02 to 0.6, step 0.02, default 0.12"];

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub decimals: usize,
    pub default: f32,
    pub value: f32,
    /// The signal it follows at first, and how strongly; only in the rack.
    pub follows: Option<(String, f32)>,
}

impl Param {
    /// Moves to the nearest valid step.
    pub fn set(&mut self, value: f32) {
        let steps = ((value - self.min) / self.step).round();
        self.value = (self.min + steps * self.step).clamp(self.min, self.max);
    }

    #[cfg(test)]
    pub fn default_value(&self) -> f32 {
        self.default
    }

    #[cfg(test)]
    pub fn lowest(&self) -> f32 {
        self.min
    }

    #[cfg(test)]
    pub fn highest(&self) -> f32 {
        self.max
    }

    pub fn changed(&self) -> bool {
        (self.value - self.default).abs() > self.step * 0.01
    }

    pub fn fraction(&self) -> f32 {
        (self.value - self.min) / (self.max - self.min)
    }
}

/// Reads the sliders from the shader. Each field of `struct Params` looks like
/// `name: f32, // slider: Label, 0 to 5, step 0.1, default 1`.
pub fn parse(source: &str) -> Result<Vec<Param>, String> {
    let mut params: Vec<Param> = Vec::new();
    let body = source
        .lines()
        .enumerate()
        .skip_while(|(_, l)| !l.trim_start().starts_with("struct Params"));
    for (i, line) in body
        .skip(1)
        .take_while(|(_, l)| !l.trim_start().starts_with('}'))
    {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let param = parse_field(line).ok_or_else(|| {
            format!("line {}: expected `name: f32, // slider: Label, 0 to 5, step 0.1, default 1`, with the default in range", i + 1)
        })?;
        params.push(param);
    }
    if params.len() > MAX_PARAMS {
        return Err(format!(
            "Params has {} sliders; the most is {MAX_PARAMS}",
            params.len()
        ));
    }
    Ok(params)
}

pub fn parse_field(line: &str) -> Option<Param> {
    let (field, spec) = line.split_once("// slider:")?;
    let (name, ty) = field.split_once(':')?;
    if ty.trim().trim_end_matches(',') != "f32" {
        return None;
    }
    let mut parts = spec.split(',').map(str::trim);
    let label = parts.next()?.to_owned();
    let (min, max) = parts.next()?.split_once(" to ")?;
    let step = parts.next()?.strip_prefix("step ")?.trim();
    let default = parts
        .next()?
        .strip_prefix("default ")?
        .trim()
        .parse()
        .ok()?;
    let (min, max): (f32, f32) = (min.trim().parse().ok()?, max.trim().parse().ok()?);
    let decimals = step.split_once('.').map_or(0, |(_, d)| d.len());
    let step: f32 = step.parse().ok()?;
    let follows = match parts.next() {
        Some(text) => {
            let (signal, depth) = text.strip_prefix("follows ")?.split_once(' ')?;
            Some((
                signal.to_owned(),
                depth.trim().parse().ok().filter(|d: &f32| d.abs() <= 1.0)?,
            ))
        }
        None => None,
    };
    let valid = min < max && step > 0.0 && (min..=max).contains(&default) && max.is_finite();
    valid.then(|| Param {
        name: name.trim().to_owned(),
        label,
        min,
        max,
        step,
        decimals,
        default,
        value: default,
        follows,
    })
}

pub struct Panel {
    pub open: bool,
    /// The current effect and its title.
    effect: String,
    title: String,
    /// The effect's sliders, then the shared ones.
    params: Vec<Param>,
    /// Sliders of the other effects used so far, by effect.
    others: BTreeMap<String, Vec<Param>>,
    /// Values from the settings file, by "effect.slider".
    saved: BTreeMap<String, f32>,
    selected: usize,
    dragging: Option<usize>,
    message: String,
    /// How long the rack takes to change patches. It only has a slider there.
    patch_fade: Param,
    /// The rack has changed one of its settings here, and it isn't saved yet.
    unsaved: bool,
}

/// The slider that the effects and the rack share.
pub fn patch_fade_slider() -> Param {
    parse_field("patch_fade: f32, // slider: Patch fade, 0 to 8, step 0.25, default 3")
        .expect("the patch fade slider is valid")
}

pub fn beat_threshold_slider() -> Param {
    parse_field(SHARED[0]).expect("shared sliders are valid")
}

impl Panel {
    pub fn new(saved: BTreeMap<String, f32>) -> Self {
        let mut shared = SHARED.map(|line| parse_field(line).expect("shared sliders are valid"));
        let mut patch_fade = patch_fade_slider();
        for p in shared.iter_mut().chain([&mut patch_fade]) {
            if let Some(v) = saved.get(&p.name) {
                p.set(*v);
            }
        }
        Self {
            open: false,
            effect: String::new(),
            title: String::new(),
            params: shared.into(),
            others: BTreeMap::new(),
            saved,
            selected: 0,
            dragging: None,
            message: String::new(),
            patch_fade,
            unsaved: false,
        }
    }

    /// Shows the sliders of an effect that was just chosen or reloaded. Ones
    /// you have moved keep their values; the others follow the file's defaults.
    pub fn show(&mut self, effect: &str, title: String, mut params: Vec<Param>) {
        self.title = title;
        let shared = self.params.split_off(self.own());
        if effect != self.effect {
            let old = std::mem::take(&mut self.params);
            self.others
                .insert(std::mem::replace(&mut self.effect, effect.to_owned()), old);
            self.params = self.others.remove(effect).unwrap_or_default();
            self.selected = 0;
        }
        for p in &mut params {
            match self.params.iter().find(|old| old.name == p.name) {
                Some(old) if old.changed() => p.set(old.value),
                Some(_) => {}
                None => {
                    if let Some(v) = self.saved.get(&format!("{effect}.{}", p.name)) {
                        p.set(*v);
                    }
                }
            }
        }
        self.params = params;
        self.params.extend(shared);
        self.selected = self.selected.min(self.params.len().saturating_sub(1));
        self.dragging = None;
    }

    /// How many of the sliders belong to the effect.
    fn own(&self) -> usize {
        self.params.len() - SHARED.len()
    }

    /// Loudness jump that counts as a beat; higher means fewer beats.
    pub fn beat_threshold(&self) -> f32 {
        self.params[self.own()].value
    }

    /// Follows a change made in the rack.
    pub fn set_beat_threshold(&mut self, value: f32) {
        let own = self.own();
        if self.params[own].value != value {
            self.params[own].value = value;
            self.unsaved = true;
        }
    }

    /// Seconds that the rack takes to change patches.
    pub fn patch_fade(&self) -> f32 {
        self.patch_fade.value
    }

    pub fn set_patch_fade(&mut self, value: f32) {
        if self.patch_fade.value != value {
            self.patch_fade.value = value;
            self.unsaved = true;
        }
    }

    /// Saves the settings that the rack changed, and nothing else.
    pub fn keep_rack_settings(&mut self) {
        if std::mem::take(&mut self.unsaved) {
            let own = self.own();
            save_values(&mut self.saved, "", &self.params[own..]);
            let fade = std::slice::from_ref(&self.patch_fade);
            save_values(&mut self.saved, "", fade);
            // Not worth interrupting anyone for; it still works until they quit.
            let _ = self.write_saved();
        }
    }

    /// The effect's values, in the order of its `Params`.
    pub fn values(&self) -> Vec<f32> {
        self.params[..self.own()].iter().map(|p| p.value).collect()
    }

    /// The current value of a slider, if the effect has it.
    pub fn value(&self, name: &str) -> Option<f32> {
        self.params[..self.own()]
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.value)
    }

    /// Handles a key while the panel is open. Returns false if it isn't ours.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        self.message.clear();
        let last = self.params.len().saturating_sub(1);
        let faster = if key.modifiers.contains(KeyModifiers::SHIFT) {
            5.0
        } else {
            1.0
        };
        match key.code {
            KeyCode::Up => self.selected = self.selected.checked_sub(1).unwrap_or(last),
            KeyCode::Down => {
                self.selected = if self.selected >= last {
                    0
                } else {
                    self.selected + 1
                }
            }
            KeyCode::Left => self.nudge(self.selected, -faster),
            KeyCode::Right => self.nudge(self.selected, faster),
            KeyCode::Char('0') | KeyCode::Backspace => self.reset(self.selected),
            KeyCode::Char('R') => self.params.iter_mut().for_each(|p| p.value = p.default),
            KeyCode::Char('s') => {
                self.message = match self.save() {
                    Ok(()) => "saved: these load next time".to_owned(),
                    Err(e) => format!("could not save: {e}"),
                }
            }
            _ => return false,
        }
        true
    }

    /// Handles the mouse while the panel is open. `x` is relative to the panel.
    /// Returns -1 or 1 to ask for the previous or next effect.
    pub fn mouse(&mut self, event: MouseEvent, x: i32, rows: u16) -> Option<isize> {
        if event.row == 0 && x >= 0 {
            return match event.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    Some(if x < WIDTH as i32 / 2 { -1 } else { 1 })
                }
                MouseEventKind::ScrollUp => Some(-1),
                MouseEventKind::ScrollDown => Some(1),
                _ => None,
            };
        }
        let hit = if x >= 0 {
            self.param_at(event.row as usize, rows)
        } else {
            None
        };
        match (event.kind, hit) {
            (MouseEventKind::Down(MouseButton::Left), Some(i)) => {
                self.selected = i;
                let track = TRACK_START as i32 - 1..=(TRACK_START + TRACK_WIDTH) as i32;
                if track.contains(&x) {
                    self.dragging = Some(i);
                    self.slide(i, x);
                }
            }
            (MouseEventKind::Drag(MouseButton::Left), _) => {
                if let Some(i) = self.dragging {
                    self.slide(i, x);
                }
            }
            (MouseEventKind::Up(_), _) => self.dragging = None,
            (MouseEventKind::Down(MouseButton::Right), Some(i)) => {
                self.selected = i;
                self.reset(i);
            }
            (MouseEventKind::ScrollUp, Some(i)) => self.nudge(i, 1.0),
            (MouseEventKind::ScrollDown, Some(i)) => self.nudge(i, -1.0),
            _ => {}
        }
        None
    }

    fn slide(&mut self, i: usize, x: i32) {
        let p = &mut self.params[i];
        let fraction = (x - TRACK_START as i32) as f32 / (TRACK_WIDTH - 1) as f32;
        p.set(p.min + fraction.clamp(0.0, 1.0) * (p.max - p.min));
    }

    fn nudge(&mut self, i: usize, steps: f32) {
        if let Some(p) = self.params.get_mut(i) {
            p.set(p.value + steps * p.step);
        }
    }

    fn reset(&mut self, i: usize) {
        if let Some(p) = self.params.get_mut(i) {
            p.value = p.default;
        }
    }

    /// Rows per slider, first visible slider and number visible.
    fn layout(&self, rows: u16) -> (usize, usize, usize) {
        let space = (rows as usize).saturating_sub(HEADER + FOOTER.len()).max(1);
        // Spread out when there is room, as it is easier to click.
        let pitch = if self.params.len() * 2 <= space { 2 } else { 1 };
        let visible = (space / pitch).max(1);
        let first = (self.selected + 1).saturating_sub(visible);
        (pitch, first, visible)
    }

    fn param_at(&self, row: usize, rows: u16) -> Option<usize> {
        let (pitch, first, visible) = self.layout(rows);
        let row = row.checked_sub(HEADER)?;
        let i = first + row / pitch;
        (row % pitch == 0 && row / pitch < visible && i < self.params.len()).then_some(i)
    }

    /// Draws the panel as `rows` lines, each exactly `WIDTH` columns wide.
    pub fn draw(&self, rows: u16) -> Vec<String> {
        const BASE: &str = "\x1b[0;48;5;235;38;5;250m";
        let width = WIDTH as usize;
        let mut lines = Vec::with_capacity(rows as usize);
        for row in 0..rows as usize {
            let footer = (row + FOOTER.len()).checked_sub(rows as usize);
            let text = if row == 0 {
                format!(
                    "\x1b[1;38;5;231;48;5;238m ‹ {:^inner$.inner$} › ",
                    self.title,
                    inner = width - 6
                )
            } else if let Some(i) = self.param_at(row, rows) {
                self.draw_param(i, BASE)
            } else if let Some(f) = footer.filter(|_| row >= HEADER) {
                let text = if f == 0 {
                    format!(" {}", self.message)
                } else {
                    FOOTER[f].to_owned()
                };
                format!("\x1b[38;5;244m{:<width$.width$}", text)
            } else {
                " ".repeat(width)
            };
            lines.push(format!("{BASE}{text}\x1b[0m"));
        }
        lines
    }

    fn draw_param(&self, i: usize, base: &str) -> String {
        let p = &self.params[i];
        let selected = i == self.selected;
        let knob = (p.fraction() * (TRACK_WIDTH - 1) as f32).round() as usize;
        let (marker, style) = if selected {
            (">", "\x1b[1;38;5;231m")
        } else {
            (" ", "")
        };
        // Values you have changed stand out from the defaults.
        let value_style = if p.changed() { "\x1b[1;38;5;215m" } else { "" };
        let value = format!("{:.*}", p.decimals, p.value);
        format!(
            "{style} {marker} {:<LABEL_WIDTH$.LABEL_WIDTH$}{base}\x1b[38;5;80m{}\x1b[1;38;5;231m●{base}\x1b[38;5;240m{}{base}{value_style}{value:>7.7} ",
            p.label,
            "━".repeat(knob),
            "─".repeat(TRACK_WIDTH - 1 - knob),
        )
    }

    /// Writes the changed values of every effect; everything else keeps
    /// following the shaders.
    fn save(&mut self) -> io::Result<()> {
        // Start from what was saved, as it may cover effects not opened today.
        let (own, shared) = self.params.split_at(self.own());
        let others = self
            .others
            .iter()
            .map(|(effect, params)| (format!("{effect}."), params.as_slice()));
        for (prefix, params) in
            others.chain([(format!("{}.", self.effect), own), (String::new(), shared)])
        {
            save_values(&mut self.saved, &prefix, params);
        }
        let fade = std::slice::from_ref(&self.patch_fade);
        save_values(&mut self.saved, "", fade);
        self.unsaved = false;
        self.write_saved()
    }

    fn write_saved(&self) -> io::Result<()> {
        let path = settings_path().ok_or_else(|| io::Error::other("no home folder"))?;
        let text: String = self
            .saved
            .iter()
            .map(|(k, v)| format!("{k} = {v}\n"))
            .collect();
        config::write(&path, &text)
    }
}

/// Puts changed values among the saved ones, and takes out unchanged ones.
fn save_values(saved: &mut BTreeMap<String, f32>, prefix: &str, params: &[Param]) {
    for p in params {
        let key = format!("{prefix}{}", p.name);
        if p.changed() {
            let rounded = format!("{:.*}", p.decimals, p.value);
            saved.insert(key, rounded.parse().unwrap_or(p.value));
        } else {
            saved.remove(&key);
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    Some(config::folder()?.join("params.txt"))
}

pub fn load_saved() -> BTreeMap<String, f32> {
    let text = settings_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (name, value) = l.split_once('=')?;
            let value: f32 = value.trim().parse().ok()?;
            value.is_finite().then(|| (name.trim().to_owned(), value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER: &str = "\
struct Params {
    // A comment.
    one: f32, // slider: First, 0 to 2, step 0.1, default 1
    two: f32, // slider: Second, 0.05 to 3, step 0.05, default 0.5
};";

    fn panel() -> Panel {
        let mut p = Panel::new(BTreeMap::from([("x.two".into(), 2.0)]));
        p.show("x", "X".into(), parse(SHADER).unwrap());
        p
    }

    fn click(p: &mut Panel, kind: MouseEventKind, x: i32, row: u16) {
        p.mouse(
            MouseEvent {
                kind,
                column: 0,
                row,
                modifiers: KeyModifiers::NONE,
            },
            x,
            30,
        );
    }

    /// Width on screen, ignoring colour codes.
    fn width(line: &str) -> usize {
        line.split('\x1b')
            .enumerate()
            .map(|(i, s)| {
                if i == 0 {
                    s
                } else {
                    s.split_once('m').unwrap().1
                }
            })
            .map(|s| s.chars().count())
            .sum()
    }

    #[test]
    fn built_in_shader_has_sliders() {
        assert!(
            parse(&crate::effects::Effects::built_in().source())
                .unwrap()
                .len()
                > 5
        );
    }

    #[test]
    fn bad_sliders_name_the_line() {
        for bad in ["default 9", "default x"] {
            let e = parse(&SHADER.replace("default 1", bad)).unwrap_err();
            assert!(e.starts_with("line 3:"), "{e}");
        }
        assert!(parse(&SHADER.replace("one: f32", "one: vec2f")).is_err());
    }

    #[test]
    fn values_stay_valid() {
        let mut p = panel();
        assert_eq!(p.values(), [1.0, 2.0]);
        for _ in 0..50 {
            p.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
        }
        assert_eq!(p.values()[0], 2.0);
        p.key(KeyEvent::new(KeyCode::Char('0'), KeyModifiers::NONE));
        assert_eq!(p.values()[0], 1.0);
    }

    #[test]
    fn mouse_drags_scrolls_and_resets() {
        let mut p = panel();
        let left = MouseButton::Left;
        click(&mut p, MouseEventKind::Down(left), TRACK_START as i32, 2);
        assert_eq!(p.values()[0], 0.0);
        // A drag keeps hold of its slider, even off the end and another row.
        click(&mut p, MouseEventKind::Drag(left), 500, 9);
        assert_eq!(p.values(), [2.0, 2.0]);
        click(&mut p, MouseEventKind::Up(left), 500, 9);
        click(&mut p, MouseEventKind::Drag(left), 0, 2);
        assert_eq!(p.values()[0], 2.0);
        let header = MouseEvent {
            kind: MouseEventKind::Down(left),
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            (p.mouse(header, 1, 30), p.mouse(header, 40, 30)),
            (Some(-1), Some(1))
        );
        click(&mut p, MouseEventKind::ScrollDown, 5, 2);
        assert!((p.values()[0] - 1.9).abs() < 1e-5);
        click(&mut p, MouseEventKind::Down(MouseButton::Right), 5, 2);
        assert_eq!(p.values()[0], 1.0);
    }

    #[test]
    fn reload_keeps_moved_sliders_and_follows_new_defaults() {
        let mut p = panel();
        let edited = SHADER
            .replace("default 1", "default 1.5")
            .replace("default 0.5", "default 0.6");
        p.show("x", "X".into(), parse(&edited).unwrap());
        assert_eq!(p.values(), [1.5, 2.0]);
    }

    #[test]
    fn effects_keep_their_own_values() {
        let mut p = panel();
        p.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        p.show("y", "Y".into(), parse(SHADER).unwrap());
        assert_eq!(p.values(), [1.0, 0.5]);
        p.show("x", "X".into(), parse(SHADER).unwrap());
        assert_eq!(p.values(), [1.1, 2.0]);
    }

    #[test]
    fn beat_threshold_is_shared_by_all_effects() {
        let mut p = Panel::new(BTreeMap::from([("beat_threshold".into(), 0.3)]));
        p.show("x", "X".into(), parse(SHADER).unwrap());
        assert!((p.beat_threshold() - 0.3).abs() < 1e-5);
        p.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)); // wraps to the last
        p.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        p.show("y", "Y".into(), parse(SHADER).unwrap());
        assert!((p.beat_threshold() - 0.32).abs() < 1e-5);
        assert_eq!(p.values().len(), 2); // the shader only gets its own
    }

    #[test]
    fn every_line_fits_at_any_height() {
        let mut p = panel();
        for rows in [1, 5, 7, 12, 50] {
            for selected in 0..2 {
                p.selected = selected;
                let lines = p.draw(rows);
                assert_eq!(lines.len(), rows as usize);
                assert!(
                    lines.iter().all(|l| width(l) == WIDTH as usize),
                    "{lines:?}"
                );
            }
        }
    }
}
