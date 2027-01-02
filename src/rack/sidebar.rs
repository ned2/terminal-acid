//! Draws the rack's sidebar and handles the mouse in it.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::auto::{DOES, MODES};
use super::{AUTO, Entry, Knob, Menu, Rack, THRESHOLD};

pub const WIDTH: u16 = 42;

// Columns: " > label        ━━━●────────  0.50 treble "
const LABEL: usize = 13;
const TRACK_START: usize = 3 + LABEL;
const TRACK: usize = 12;
const TAG_START: usize = TRACK_START + TRACK + 7;
const TAG: usize = 6;
/// The shared sliders have longer names, but no signal to show.
const WIDER: usize = 2;
/// Sources are on the left, operators on the right.
const HALF: usize = WIDTH as usize / 2;
/// There are three triggers side by side.
const THIRD: usize = WIDTH as usize / 3;
/// Shorter than this, they only show while one is selected.
const TALL: usize = 16;
/// Up to here in its column, a click on a component switches it in or out.
const SWITCH: i32 = 3;

/// The keys for the menus. The others are on the help panel.
const PICK_HELP: [&str; 1] = [" ↑↓ ←→   enter/1-9 add   esc cancel"];
const PATCH_HELP: [&str; 2] = [
    " ↑↓ enter/1-9 load   u undo   esc close",
    " n rename   x delete",
];
const NAME_HELP: [&str; 1] = [" enter when done   esc cancel"];

/// Which arrows do what, beside the names of what they do it to.
const SELECT: &str = "shift ↑↓←→";
const SET: &str = "↑↓ ←→";
/// This many of a list go before the help.
const ENOUGH: usize = 6;
/// How wide most names of patches are.
const NAME: usize = 12;

const BASE: &str = "\x1b[0;48;5;235;38;5;250m";
const BRIGHT: &str = "\x1b[1;38;5;231m";
const DIM: &str = "\x1b[38;5;244m";

/// What one line of the sidebar shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Title,
    /// The names of the two columns.
    Kinds,
    Slots([Option<usize>; 2]),
    /// The name above the triggers, and the triggers.
    Change,
    Triggers,
    /// The name of whatever is listed below it.
    Heading,
    /// The start of the sliders that don't belong to a component.
    Global,
    Knob(usize),
    Picks([Option<usize>; 2]),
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
                (list, self.knob + usize::from(self.knob >= own), &[])
            }
            Menu::Add(at) => {
                let list = columns(self.choices(true), self.choices(false), Row::Picks);
                let here = |r: &Row| matches!(r, Row::Picks(two) if two.contains(&Some(at)));
                let at = list.iter().position(here).unwrap_or(0);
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
        let chosen = self.trigger.is_some() && rows >= 9;
        let triggers = self.menu_closed() && (rows >= TALL || chosen);
        let taken = 3 + 2 * usize::from(triggers);
        let space = rows.saturating_sub(taken + items.len().min(4)).max(1);
        let slots = columns(self.column(true), self.column(false), Row::Slots);
        let here = |r: &Row| matches!(r, Row::Slots(two) if two.contains(&Some(self.selected)));
        let at_slot = slots.iter().position(here).unwrap_or(0);
        let from = (at_slot + 1).saturating_sub(space);
        lines.extend(slots.into_iter().skip(from).take(space));
        if triggers {
            lines.extend([Row::Change, Row::Triggers]);
        }
        lines.push(Row::Heading);
        // The help goes only when there is hardly any space. Long lists scroll.
        let room = rows.saturating_sub(lines.len() + 1);
        let help = if items.len().min(ENOUGH) + help.len() <= room {
            help
        } else {
            &[]
        };
        let visible = room - help.len();
        let mut first = (at + 1).saturating_sub(visible);
        if matches!(self.menu, Menu::Patches { .. }) {
            // This one stays open, so it only moves when it has to.
            let most = items.len().saturating_sub(visible);
            first = self.top.get().clamp(first.min(at), at).min(most);
            self.top.set(first);
        }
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
            Row::Kinds => {
                let sources = match self.menu {
                    Menu::Add(at) => self.components[at].is_source,
                    _ => self.in_sources(),
                };
                let slots = self.trigger.is_none();
                // In a menu, the arrows are for that.
                let arrows = if self.menu_closed() { SELECT } else { "" };
                let w = HALF - arrows.chars().count();
                kind("Sources", slots && sources, HALF)
                    + &kind("Operators", slots && !sources, w)
                    + &format!("{DIM}{arrows}{BASE}")
            }
            Row::Slots(two) => self.pair(two, |i| self.draw_slot(i)),
            Row::Change => kind("Triggers: change the patch on", self.trigger.is_some(), W),
            Row::Triggers => (0..self.triggers.len())
                .map(|i| self.draw_trigger(i))
                .collect(),
            Row::Heading if self.trigger.is_some() && self.menu_closed() => {
                let t = &self.triggers[self.trigger.unwrap_or(0)];
                heading(&format!("{}: {}", t.name, t.hears), true)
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
                heading(text, self.menu_closed() && !self.slots.is_empty())
            }
            Row::Global => format!("\x1b[38;5;80m ── {:<w$}", "Global", w = W - 4),
            Row::Knob(i) if self.shared_at(i).is_some() => {
                let (names, tag): (&[&str], _) = match self.shared_at(i) {
                    Some(THRESHOLD) if self.beat_light => (&[], "●"),
                    Some(THRESHOLD) => (&[], "·"),
                    Some(AUTO) => (&MODES, ""),
                    _ => (&[], "sec"),
                };
                let knob = self.knob_at(i);
                draw_knob(knob, i == self.knob, LABEL + WIDER, names, tag)
            }
            Row::Knob(i) if self.trigger.is_some() => {
                let k = self.knob_at(i);
                let (names, tag): (&[&str], _) = match k.param.name.as_str() {
                    "does" => (&DOES, ""),
                    _ => (&[], "sec"),
                };
                draw_knob(k, i == self.knob, LABEL, names, tag)
            }
            Row::Knob(i) => {
                let k = self.knob_at(i);
                draw_knob(
                    k,
                    i == self.knob,
                    LABEL,
                    &[],
                    k.link.as_ref().map_or("", |l| l.signal.name()),
                )
            }
            Row::Picks(two) => self.pair(two, |i| self.draw_pick(i)),
            Row::Patch(i) => {
                let chosen = matches!(self.menu, Menu::Patches { at, .. } if at == i);
                let (mark, style) = if chosen { (">", BRIGHT) } else { (" ", "") };
                let title = self.entries[i].title();
                let saved = matches!(self.entries[i], Entry::Saved(_));
                let plays = saved && self.patch.as_deref() == Some(title);
                let light = if plays { "\x1b[38;5;120m●" } else { " " };
                let number = digit(Some(i));
                let space = W - 6;
                let name = title.chars().count().clamp(NAME, space);
                // As many as fit whole.
                let mut inside = String::new();
                for part in self.inside.get(i).map_or("", |s| s).split_whitespace() {
                    if name + inside.chars().count() + 1 + part.chars().count() > space {
                        break;
                    }
                    inside = format!("{inside} {part}");
                }
                format!(
                    "{style} {mark}{light}{BASE}{style} {number} {title:<name$.name$}{BASE}{DIM}{inside:<w$}",
                    w = space - name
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

    /// Two cells side by side, each `HALF` columns wide.
    fn pair(&self, two: [Option<usize>; 2], draw: impl Fn(usize) -> String) -> String {
        two.map(|i| i.map_or(" ".repeat(HALF), &draw)).concat()
    }

    fn draw_slot(&self, i: usize) -> String {
        let s = &self.slots[i];
        let chosen = i == self.selected && self.trigger.is_none();
        let back = if chosen { "\x1b[48;5;238m" } else { "" };
        let light = match (s.locked, s.on) {
            (false, true) => "\x1b[38;5;120m●",
            (false, false) => "\x1b[38;5;240m○",
            (true, true) => "\x1b[38;5;215m◆",
            (true, false) => "\x1b[38;5;215m◇",
        };
        let name = if s.on { BRIGHT } else { DIM };
        let w = HALF - 3;
        format!("{back} {light}{name} {:<w$.w$}{BASE}", s.title)
    }

    fn draw_trigger(&self, i: usize) -> String {
        let t = &self.triggers[i];
        let back = if self.just_fired(i) {
            "\x1b[48;5;130m" // it has just changed the patch
        } else if self.trigger == Some(i) {
            "\x1b[48;5;238m"
        } else {
            ""
        };
        let (light, name) = if t.on {
            ("\x1b[38;5;120m●", BRIGHT)
        } else {
            ("\x1b[38;5;240m○", DIM)
        };
        let w = THIRD - 3;
        format!("{back} {light}{name} {:<w$.w$}{BASE}", t.name)
    }

    fn menu_closed(&self) -> bool {
        matches!(self.menu, Menu::Closed)
    }

    fn draw_pick(&self, i: usize) -> String {
        let Menu::Add(at) = self.menu else {
            return " ".repeat(HALF);
        };
        let c = &self.components[i];
        let (mark, style) = if at == i { (">", BRIGHT) } else { (" ", "") };
        let here = c.is_source == self.components[at].is_source;
        let row = self.choices(c.is_source).iter().position(|j| *j == i);
        let number = digit(row.filter(|_| here));
        let w = HALF - 5;
        format!("{style} {mark} {number} {:<w$.w$}{BASE}", c.title)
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
            _ if self.shared_at(self.knob) == Some(AUTO) => {
                "changes the patch by itself. Key: A".into()
            }
            _ if self.shared_at(self.knob).is_some() => {
                "for g, m, undo and loading. 0: at once".into()
            }
            _ if let Some(t) = self.trigger => self.trigger_status(t),
            Some(l) => format!(
                "{} follows {} by {:+.1}",
                k.param.label,
                l.signal.name(),
                l.depth
            ),
            None if self.slots.get(self.selected).is_some_and(|s| s.locked) => {
                "locked: g and m leave this one alone".into()
            }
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
        // The column, and where in it.
        let (side, inner) = (x as usize / HALF, x % HALF as i32);
        let one = |two: [Option<usize>; 2]| two.get(side).copied().flatten();
        match row {
            Row::Slots(two) => match one(two) {
                Some(i) if left && inner < SWITCH => self.toggle(i),
                Some(i) if left => {
                    self.close_menu();
                    self.go_to(Some(i));
                }
                Some(i) if event.kind == MouseEventKind::Down(MouseButton::Right) => self.lock(i),
                _ => {}
            },
            Row::Triggers if left => {
                let i = (x as usize / THIRD).min(self.triggers.len() - 1);
                self.select_trigger(Some(i));
                if x % (THIRD as i32) < SWITCH {
                    self.switch_trigger(i);
                }
            }
            Row::Picks(two) if left => {
                if let Some(i) = one(two) {
                    self.add(i);
                }
            }
            Row::Patch(i) if left => self.choose(i),
            Row::Patch(_) => {
                let last = self.entries.len() - 1;
                if let Menu::Patches { at, deleting } = &mut self.menu {
                    match event.kind {
                        MouseEventKind::ScrollUp => *at = at.saturating_sub(1),
                        MouseEventKind::ScrollDown => *at = (*at + 1).min(last),
                        _ => return,
                    }
                    *deleting = false;
                }
            }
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
                    _ => {
                        self.knob = selected; // just passing over
                        return;
                    }
                }
                self.select_knob(i);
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

/// Lists the sources beside the operators, under a heading.
fn columns(left: Vec<usize>, right: Vec<usize>, row: fn([Option<usize>; 2]) -> Row) -> Vec<Row> {
    let rows = left.len().max(right.len());
    let heading = (rows > 0).then_some(Row::Kinds);
    let pairs = (0..rows).map(|i| row([left.get(i).copied(), right.get(i).copied()]));
    heading.into_iter().chain(pairs).collect()
}

/// The name above some sliders, with the arrows for those if there is space.
fn heading(text: &str, sliders: bool) -> String {
    let w = WIDTH as usize - 5;
    let start = w - SET.chars().count();
    if sliders && text.chars().count() < start {
        return format!("\x1b[38;5;80m ── {text:<start$}{DIM}{SET} ");
    }
    format!("\x1b[38;5;80m ── {text:<w$.w$} ")
}

/// The name of a kind of thing, brighter if one of them is selected.
fn kind(text: &str, here: bool, width: usize) -> String {
    let style = if here {
        "\x1b[1;38;5;80m"
    } else {
        "\x1b[38;5;66m"
    };
    format!("{style} {text:<w$}{BASE}", w = width - 1)
}

/// The number key for a row, for as many as there are.
fn digit(row: Option<usize>) -> char {
    row.filter(|r| *r < 9)
        .map_or(' ', |r| char::from(b'1' + r as u8))
}

/// The dot is where you set the slider. When it follows a signal, the bright
/// line shows where the signal has taken it.
/// `tag` goes at the end.
/// `names` are for the positions, if they mean something other than a number.
fn draw_knob(k: &Knob, selected: bool, label: usize, names: &[&str], tag: &str) -> String {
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
    let end = LABEL + TAG - label;
    let value = match names.get(k.live as usize) {
        Some(name) => format!("{value_style}  {name:<w$}{BASE}", w = 5 + end),
        None => {
            let value = format!("{:.*}", p.decimals, k.live);
            format!("{value_style}{value:>6.6} {BASE}\x1b[38;5;215m{tag:<end$}")
        }
    };
    format!(
        "{style} {mark} {:<label$.label$}{BASE}{track}{BASE}{value} ",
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
            PICK_HELP
                .iter()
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
            for (rows, trigger) in [1, 2, 6, 9, 14, 23, 60]
                .into_iter()
                .flat_map(|rows| [(rows, None), (rows, Some(1))])
            {
                r.trigger = trigger;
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
                                && shown.iter().any(|row| matches!(row, Row::Slots(two) if two.contains(&Some(r.selected))))
                        );
                    }
                }
            }
        }
        let empty = Rack::new().draw(20);
        assert!(empty.len() == 20 && empty.iter().all(|l| width(l) == WIDTH as usize));
    }

    #[test]
    fn a_long_list_scrolls_only_when_it_has_to() {
        let mut r = rack();
        r.entries = vec![Entry::Saved("one".into()); 40];
        r.menu = Menu::Patches {
            at: 0,
            deleting: false,
        };
        let shown = |r: &Rack| {
            let rows = r.rows(40);
            assert!(rows.contains(&Row::Help(PATCH_HELP[1])));
            let first = rows.iter().position(|r| matches!(r, Row::Patch(_)));
            let Row::Patch(i) = rows[first.unwrap()] else {
                unreachable!()
            };
            let count = rows.iter().filter(|r| matches!(r, Row::Patch(_))).count();
            (first.unwrap() as u16, i, count)
        };
        let at = |r: &Rack| match r.menu {
            Menu::Patches { at, .. } => at,
            _ => 99,
        };
        let (row, first, count) = shown(&r);
        assert!(first == 0 && count > 20);
        for _ in 0..count {
            mouse(&mut r, MouseEventKind::ScrollDown, 9, row);
        }
        assert_eq!((at(&r), shown(&r).1), (count, 1));
        for _ in 0..5 {
            mouse(&mut r, MouseEventKind::ScrollUp, 9, row);
        }
        assert_eq!((at(&r), shown(&r).1), (count - 5, 1));
        for _ in 0..99 {
            mouse(&mut r, MouseEventKind::ScrollDown, 9, row);
        }
        assert_eq!((at(&r), shown(&r).1), (39, 40 - count));
    }

    #[test]
    fn mouse_switches_drags_and_connects() {
        let mut r = rack();
        let left = MouseEventKind::Down(MouseButton::Left);
        let right = MouseEventKind::Down(MouseButton::Right);
        let other = HALF as i32;
        mouse(&mut r, left, other + 1, 2); // the kaleidoscope's light
        assert!(r.slots[2].on && r.selected == 2);
        mouse(&mut r, right, other + 9, 3); // the trails
        assert!(r.slots[3].locked && r.selected == 3);
        r.key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        assert!(!r.slots[3].locked && r.message == "unlocked Zoom trails");
        mouse(&mut r, left, 12, 3); // the cube's name
        assert!(r.slots[1].on && r.selected == 1);
        mouse(&mut r, left, THIRD as i32 + 1, 5); // the light of Hit
        assert!(!r.triggers[1].on && r.trigger == Some(1) && r.selected == 1);
        mouse(&mut r, left, 12, 3);
        // Title, column names, two rows, the triggers, heading, amount, then the
        // cube's own sliders.
        mouse(&mut r, left, TRACK_START as i32, 8);
        mouse(&mut r, MouseEventKind::Drag(MouseButton::Left), 500, 20);
        assert_eq!(r.slots[1].knobs[1].param.value, 2.0);
        mouse(&mut r, MouseEventKind::Up(MouseButton::Left), 500, 20);
        mouse(&mut r, left, TAG_START as i32 + 1, 9);
        assert!(r.slots[1].knobs[2].link.is_some());
        mouse(&mut r, right, 5, 9);
        assert!(r.slots[1].knobs[2].link.is_none());
        r.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        let row = r
            .rows(40)
            .iter()
            .position(|x| matches!(x, Row::Picks([Some(0), _])))
            .unwrap() as u16;
        mouse(&mut r, left, 8, row);
        assert_eq!(
            (r.slots.len(), r.slots[2].component.as_str()),
            (5, "waveform")
        );
        mouse(&mut r, left, -4, 1); // outside
        // The waveform has seven sliders, and the global ones are at the bottom.
        let end = 40 - 1;
        let expected = [
            Row::Blank,
            Row::Global,
            Row::Knob(7),
            Row::Knob(8),
            Row::Knob(9),
            Row::Info,
        ];
        assert_eq!(r.rows(40)[end - 5..=end], expected);
        let row = r.rows(40).iter().position(|x| *x == Row::Knob(7)).unwrap() as u16;
        mouse(&mut r, left, (TRACK_START + WIDER + TRACK - 1) as i32, row);
        assert!((r.beat_threshold() - 0.6).abs() < 1e-5);
    }
}
