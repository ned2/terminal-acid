//! Draws the rack's sidebar and handles the mouse in it.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::{Knob, Menu, Rack, THRESHOLD};
use crate::panel::WIDTH;

// Columns: " > label        ━━━●────────  0.50 treble "
const LABEL: usize = 13;
const TRACK_START: usize = 3 + LABEL;
const TRACK: usize = 12;
const TAG_START: usize = TRACK_START + TRACK + 7;
const TAG: usize = 6;
/// The shared sliders have longer names, but no signal to show.
const WIDER: usize = 2;
/// Up to here, a click on a component switches it in or out.
const SWITCH: i32 = 5;

const HELP: [&str; 7] = [
    " 1-9 in or out   space this one in or out",
    " a add   x remove   tab next   [ ] move",
    " ↑↓ pick   ←→ change   0 reset",
    " c connect to the music   , . how much",
    " g surprise me   v vary it   k lock this",
    " u undo  U redo  s save  l load  e hide",
    " b gallery   t taste test   r presets",
];
const PICK_HELP: [&str; 1] = [" ↑↓ enter/1-9 add   tab kind   esc cancel"];
const PATCH_HELP: [&str; 2] = [" ↑↓ enter/1-9 load   esc cancel", " n rename   x delete"];
const NAME_HELP: [&str; 1] = [" enter when done   esc cancel"];

const BASE: &str = "\x1b[0;48;5;235;38;5;250m";
const BRIGHT: &str = "\x1b[1;38;5;231m";
const DIM: &str = "\x1b[38;5;244m";

/// What one line of the sidebar shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Title,
    /// The start of the sources, or else of the operators.
    Section(bool),
    Slot(usize),
    /// The name of whatever is listed below it.
    Heading,
    /// The start of the sliders that don't belong to a component.
    Global,
    Knob(usize),
    Pick(usize),
    Patch(usize),
    /// The name being typed.
    Name,
    Info,
    Help(&'static str),
    Blank,
}

impl Rack {
    fn rows(&self, rows: u16) -> Vec<Row> {
        let rows = rows as usize;
        let mut lines = vec![Row::Title];
        let (items, at, help): (Vec<Row>, _, &[&'static str]) = match self.menu {
            Menu::Closed => {
                let own = self.knobs() - self.shared.len();
                let mut list: Vec<Row> = (0..self.knobs()).map(Row::Knob).collect();
                list.insert(own, Row::Global);
                (list, self.knob + usize::from(self.knob >= own), &HELP)
            }
            Menu::Add(at) => {
                let list = sections(
                    (0..self.components.len())
                        .map(|i| (self.components[i].is_source, Row::Pick(i))),
                );
                let at = list.iter().position(|r| *r == Row::Pick(at)).unwrap_or(0);
                (list, at, &PICK_HELP)
            }
            Menu::Patches { at, .. } => (
                (0..self.entries.len()).map(Row::Patch).collect(),
                at,
                &PATCH_HELP,
            ),
            Menu::Name { .. } => (vec![Row::Name], 0, &NAME_HELP),
        };
        // Leave space for the title, heading and message, and for a few items.
        let space = rows.saturating_sub(3 + items.len().min(4)).max(1);
        let staying = (0..self.slots.len()).filter(|i| !self.slots[*i].leaving);
        let staying = sections(staying.map(|i| (self.slots[i].is_source, Row::Slot(i))));
        let at_slot = staying
            .iter()
            .position(|r| *r == Row::Slot(self.selected))
            .unwrap_or(0);
        let from = (at_slot + 1).saturating_sub(space);
        lines.extend(staying.into_iter().skip(from).take(space));
        lines.push(Row::Heading);
        // The help goes first when space is short, then the lists scroll.
        let room = rows.saturating_sub(lines.len() + 1);
        let help = if items.len() + help.len() <= room {
            help
        } else {
            &[]
        };
        let visible = room - help.len();
        let first = (at + 1).saturating_sub(visible);
        lines.extend(items.into_iter().skip(first).take(visible));
        // The global sliders stay at the bottom, away from the component's own.
        let spare = rows.saturating_sub(1 + help.len() + lines.len());
        let end = lines.iter().position(|r| *r == Row::Global);
        let end = end.unwrap_or(lines.len());
        lines.splice(end..end, vec![Row::Blank; spare]);
        lines.push(Row::Info);
        lines.extend(help.iter().map(|h| Row::Help(h)));
        lines.truncate(rows);
        lines
    }

    /// Draws the sidebar as `rows` lines, each exactly `WIDTH` columns wide.
    pub fn draw(&self, rows: u16) -> Vec<String> {
        const W: usize = WIDTH as usize;
        let line = |row| match row {
            Row::Title => {
                let playing = self.slots.iter().filter(|s| s.on).count();
                let staying = self.slots.iter().filter(|s| !s.leaving).count();
                let count = format!("{playing} of {staying}");
                // A star means there are changes to save.
                let star = if self.changed { "*" } else { "" };
                let name = self
                    .patch
                    .as_ref()
                    .map_or("Rack".to_owned(), |p| format!("{p}{star}"));
                let w = W - 2 - count.len();
                format!("{BRIGHT}\x1b[48;5;238m {name:<w$.w$}{count} ")
            }
            Row::Section(is_source) => {
                format!(
                    "\x1b[38;5;80m {:<w$}",
                    if is_source { "Sources" } else { "Operators" },
                    w = W - 1
                )
            }
            Row::Slot(i) => {
                let s = &self.slots[i];
                let back = if i == self.selected {
                    "\x1b[48;5;238m"
                } else {
                    ""
                };
                let light = if s.on {
                    "\x1b[38;5;120m●"
                } else {
                    "\x1b[38;5;240m○"
                };
                let name = if s.on { BRIGHT } else { DIM };
                let tag = if s.locked { "locked" } else { "" };
                let number = if i < 9 {
                    char::from(b'1' + i as u8)
                } else {
                    ' '
                };
                format!(
                    "{back} {number} {light}{name} {:<25.25}{BASE}{back}\x1b[38;5;215m{tag:>11} ",
                    s.title
                )
            }
            Row::Heading => {
                let text = match (&self.menu, self.slots.get(self.selected)) {
                    (Menu::Add(_), _) => "Add:",
                    (Menu::Patches { .. }, _) => "Patches",
                    (
                        Menu::Name {
                            renaming: Some(_), ..
                        },
                        _,
                    ) => "New name:",
                    (Menu::Name { .. }, _) => "Save this rack as:",
                    (_, Some(s)) => &s.title,
                    _ => "Empty. Press a to add something.",
                };
                format!("\x1b[38;5;80m ── {:<w$.w$} ", text, w = W - 5)
            }
            Row::Global => format!("\x1b[38;5;80m ── {:<w$}", "Global", w = W - 4),
            Row::Knob(i) if self.shared_at(i).is_some() => {
                let tag = match self.shared_at(i) {
                    Some(THRESHOLD) if self.beat_light => "●",
                    Some(THRESHOLD) => "·",
                    _ => "sec",
                };
                draw_knob(self.knob_at(i), i == self.knob, LABEL + WIDER, tag)
            }
            Row::Knob(i) => {
                let k = self.knob_at(i);
                draw_knob(
                    k,
                    i == self.knob,
                    LABEL,
                    k.link.as_ref().map_or("", |l| l.signal.name()),
                )
            }
            Row::Pick(i) => {
                let c = &self.components[i];
                let (mark, style) = if matches!(self.menu, Menu::Add(at) if at == i) {
                    (">", BRIGHT)
                } else {
                    (" ", "")
                };
                let number = if i < 9 {
                    char::from(b'1' + i as u8)
                } else {
                    ' '
                };
                format!("{style} {mark} {number} {:<w$.w$}", c.title, w = W - 5)
            }
            Row::Patch(i) => {
                let chosen = matches!(self.menu, Menu::Patches { at, .. } if at == i);
                let (mark, style) = if chosen { (">", BRIGHT) } else { (" ", "") };
                let number = if i < 9 {
                    char::from(b'1' + i as u8)
                } else {
                    ' '
                };
                format!(
                    "{style} {mark} {number} {:<w$.w$}",
                    self.entries[i].title(),
                    w = W - 5
                )
            }
            Row::Name => {
                let text = if let Menu::Name { text, .. } = &self.menu {
                    text.as_str()
                } else {
                    ""
                };
                format!("{BRIGHT}   {:<w$.w$}", format!("{text}█"), w = W - 3)
            }
            Row::Info => format!("\x1b[38;5;215m {:<w$.w$}", self.info(), w = W - 1),
            Row::Help(text) => format!("{DIM}{text:<W$.W$}"),
            Row::Blank => " ".repeat(W),
        };
        self.rows(rows)
            .into_iter()
            .map(|r| format!("{BASE}{}\x1b[0m", line(r)))
            .collect()
    }

    fn info(&self) -> String {
        if !self.message.is_empty() || self.choosing() {
            return self.message.clone();
        }
        let k = self.knob_at(self.knob);
        match &k.link {
            _ if self.shared_at(self.knob) == Some(THRESHOLD) => {
                "higher: fewer beats. Shared by everything".into()
            }
            _ if self.shared_at(self.knob).is_some() => {
                "for g, v, undo and loading. 0: at once".into()
            }
            Some(l) => format!(
                "{} follows {} by {:+.1}",
                k.param.label,
                l.signal.name(),
                l.depth
            ),
            None => String::new(),
        }
    }

    /// Handles the mouse. `x` is relative to the sidebar.
    pub fn mouse(&mut self, event: MouseEvent, x: i32, rows: u16) {
        match event.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(i) = self.dragging {
                    self.slide(i, x);
                }
                return;
            }
            MouseEventKind::Up(_) => {
                self.dragging = None;
                return;
            }
            _ => {}
        }
        let row = self.rows(rows).get(event.row as usize).copied();
        let Some(row) = row.filter(|_| x >= 0) else {
            return;
        };
        let left = event.kind == MouseEventKind::Down(MouseButton::Left);
        match row {
            Row::Slot(i) if left && x < SWITCH => self.toggle(i),
            Row::Slot(i) if left => {
                self.close_menu();
                self.select(i, false);
            }
            Row::Slot(i) if event.kind == MouseEventKind::Down(MouseButton::Right) => self.lock(i),
            Row::Pick(i) if left => self.add(i),
            Row::Patch(i) if left => self.choose(i),
            Row::Knob(i) => {
                let start = self.track_start(i) as i32;
                let track = start - 1..=start + TRACK as i32;
                let selected = std::mem::replace(&mut self.knob, i);
                match event.kind {
                    MouseEventKind::Down(MouseButton::Left) if track.contains(&x) => {
                        self.dragging = Some(i);
                        self.slide(i, x);
                    }
                    MouseEventKind::Down(MouseButton::Left) if x >= TAG_START as i32 => {
                        self.connect_selected();
                    }
                    MouseEventKind::Down(MouseButton::Left) => {}
                    MouseEventKind::Down(MouseButton::Right) => self.reset(),
                    MouseEventKind::ScrollUp => self.nudge(1.0),
                    MouseEventKind::ScrollDown => self.nudge(-1.0),
                    _ => self.knob = selected, // just passing over
                }
            }
            _ => {}
        }
    }

    fn slide(&mut self, i: usize, x: i32) {
        let fraction = (x - self.track_start(i) as i32) as f32 / (TRACK - 1) as f32;
        let k = self.knob_at_mut(i);
        k.param
            .set(k.param.min + fraction.clamp(0.0, 1.0) * (k.param.max - k.param.min));
    }

    fn track_start(&self, i: usize) -> usize {
        TRACK_START
            + if self.shared_at(i).is_some() {
                WIDER
            } else {
                0
            }
    }
}

/// Puts a heading before the sources and before the operators.
fn sections(rows: impl Iterator<Item = (bool, Row)>) -> Vec<Row> {
    let mut lines = Vec::new();
    let mut last = None;
    for (is_source, row) in rows {
        if last.replace(is_source) != Some(is_source) {
            lines.push(Row::Section(is_source));
        }
        lines.push(row);
    }
    lines
}

/// The dot is where you set the slider. When it follows a signal, the bright
/// line shows where the signal has taken it.
/// `tag` goes at the end.
fn draw_knob(k: &Knob, selected: bool, label: usize, tag: &str) -> String {
    let p = &k.param;
    let column =
        |value: f32| ((value - p.min) / (p.max - p.min) * (TRACK - 1) as f32).round() as usize;
    let (set, live) = (column(p.value), column(k.live));
    let (from, to) = if k.link.is_some() {
        (set.min(live), set.max(live))
    } else {
        (0, set)
    };
    let line_colour = if k.link.is_some() {
        "\x1b[38;5;215m"
    } else {
        "\x1b[38;5;80m"
    };
    let track: String = (0..TRACK)
        .map(|i| match i {
            _ if i == set => format!("{BRIGHT}●{BASE}"),
            _ if (from..=to).contains(&i) => format!("{line_colour}━"),
            _ => "\x1b[38;5;240m─".to_owned(),
        })
        .collect();
    let (mark, style) = if selected { (">", BRIGHT) } else { (" ", "") };
    let value_style = if p.changed() { "\x1b[1;38;5;215m" } else { "" };
    let value = format!("{:.*}", p.decimals, k.live);
    let end = LABEL + TAG - label;
    format!(
        "{style} {mark} {:<label$.label$}{BASE}{track}{BASE}{value_style}{value:>6.6} {BASE}\x1b[38;5;215m{tag:<end$} ",
        p.label,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn rack() -> Rack {
        let mut r = Rack::new();
        r.compile(&mut crate::render::Renderer::new(16, 16).unwrap());
        r.fill("hexagons,cube,kaleidoscope,trails").unwrap();
        r.slots[2].on = false;
        r
    }

    fn mouse(r: &mut Rack, kind: MouseEventKind, x: i32, row: u16) {
        r.mouse(
            MouseEvent {
                kind,
                column: 0,
                row,
                modifiers: KeyModifiers::NONE,
            },
            x,
            40,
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
    fn every_line_fits_at_any_height() {
        let mut r = rack();
        assert!(
            HELP.iter()
                .chain(&PICK_HELP)
                .chain(&PATCH_HELP)
                .chain(&NAME_HELP)
                .all(|h| h.chars().count() <= WIDTH as usize)
        );
        let long = "\u{e9}".repeat(60);
        for (menu, full) in (0..8).map(|i| (i % 4, i >= 4)) {
            r.patch = (menu == 1).then(|| long.clone());
            r.entries = vec![super::super::Entry::Saved(long.clone()); 30];
            r.menu = match menu {
                0 => Menu::Closed,
                1 => Menu::Add(15),
                2 => Menu::Patches {
                    at: 20,
                    deleting: false,
                },
                _ => Menu::Name {
                    text: long.clone(),
                    renaming: None,
                    sure: false,
                },
            };
            if full && r.slots.len() < 16 {
                r.slots.clear();
                r.starter();
                r.selected = 14;
                r.slots[13].locked = true;
            }
            for rows in [1, 2, 6, 9, 14, 23, 60] {
                for knob in 0..r.knobs() {
                    r.knob = knob;
                    let lines = r.draw(rows);
                    assert_eq!(lines.len(), rows as usize);
                    assert!(
                        lines.iter().all(|l| width(l) == WIDTH as usize),
                        "{lines:?}"
                    );
                    if rows >= 9 && menu == 0 {
                        let shown = r.rows(rows);
                        assert!(
                            shown.contains(&Row::Knob(knob))
                                && shown.contains(&Row::Slot(r.selected))
                        );
                    }
                }
            }
        }
        let empty = Rack::new().draw(20);
        assert!(empty.len() == 20 && empty.iter().all(|l| width(l) == WIDTH as usize));
    }

    #[test]
    fn mouse_switches_drags_and_connects() {
        let mut r = rack();
        let left = MouseEventKind::Down(MouseButton::Left);
        mouse(&mut r, left, 3, 5); // the kaleidoscope's light
        assert!(r.slots[2].on && r.selected == 2);
        mouse(&mut r, left, 12, 3); // the cube's name
        assert!(r.slots[1].on && r.selected == 1);
        // Title, four components in two sections, heading, amount, then the cube's own sliders.
        mouse(&mut r, left, TRACK_START as i32, 9);
        mouse(&mut r, MouseEventKind::Drag(MouseButton::Left), 500, 20);
        assert_eq!(r.slots[1].knobs[1].param.value, 2.0);
        mouse(&mut r, MouseEventKind::Up(MouseButton::Left), 500, 20);
        mouse(&mut r, left, TAG_START as i32 + 1, 10);
        assert!(r.slots[1].knobs[2].link.is_some());
        mouse(&mut r, MouseEventKind::Down(MouseButton::Right), 5, 10);
        assert!(r.slots[1].knobs[2].link.is_none());
        r.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        let row = r.rows(40).iter().position(|x| *x == Row::Pick(0)).unwrap() as u16;
        mouse(&mut r, left, 8, row);
        assert_eq!(
            (r.slots.len(), r.slots[2].component.as_str()),
            (5, "waveform")
        );
        mouse(&mut r, left, -4, 1); // outside
        // The waveform has seven sliders, and the global ones are at the bottom.
        let end = 40 - HELP.len() - 1;
        let expected = [
            Row::Blank,
            Row::Global,
            Row::Knob(7),
            Row::Knob(8),
            Row::Info,
        ];
        assert_eq!(r.rows(40)[end - 4..=end], expected);
        let row = r.rows(40).iter().position(|x| *x == Row::Knob(7)).unwrap() as u16;
        mouse(&mut r, left, (TRACK_START + WIDER + TRACK - 1) as i32, row);
        assert!((r.beat_threshold() - 0.6).abs() < 1e-5);
    }
}
