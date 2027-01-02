//! Draws the rack's sidebar and handles the mouse in it.

use super::{Entry, Kind, Knob, Menu, Rack};
use crate::input::{Mouse, MouseButton};
use crate::slider::Param;

pub const WIDTH: u16 = 48;

// Columns: " > label        ━━━●────────  0.50 pulse treble "
const LABEL: usize = 13;
const TRACK_START: usize = 3 + LABEL;
pub const TRACK: usize = 12;
const TAG_START: usize = TRACK_START + TRACK + 7;
/// The clock that a slider follows, and after it what it hears.
const CLOCK: usize = 5;
const HEARD: usize = 6;
const HEARD_START: usize = TAG_START + CLOCK + 1;
/// Sources are on the left, operators on the right.
pub const HALF: usize = WIDTH as usize / 2;
/// Up to here in its column, a click on a component switches it in or out.
pub const SWITCH: i32 = 3;

/// The keys for the menus. The others are on the help panel.
const PICK_HELP: [&str; 1] = [" ↑↓ ←→   enter/1-9 add   esc cancel"];
const PATCH_HELP: [&str; 2] = [
    " ↑↓ enter/1-9 load   u undo   esc close",
    " n rename   x delete",
];
const NAME_HELP: [&str; 1] = [" enter when done   esc cancel"];

/// Which arrows do what, beside the names of what they do it to.
const SELECT: &str = "shift ↑↓←→";
pub const SET: &str = "↑↓ ←→";
/// Where that goes beside the name of a component: above the sliders.
const SET_START: usize = TRACK_START + 3;
/// This many of a list go before the help.
const ENOUGH: usize = 6;
/// How wide most names of patches are.
const NAME: usize = 12;

pub const BASE: &str = "\x1b[0;48;5;235;38;5;250m";
pub const BRIGHT: &str = "\x1b[1;38;5;231m";
pub const DIM: &str = "\x1b[38;5;244m";
pub const PLAIN: &str = "\x1b[38;5;253m";
pub const TEAL: &str = "\x1b[38;5;80m";
/// Clocks are violet and what is heard is orange, wherever they show. Nothing else
/// on a slider has these colours. They are far apart for the colour-blind too.
pub const VIOLET: &str = "\x1b[38;5;141m";
pub const ORANGE: &str = "\x1b[38;5;215m";
/// For what is locked.
pub const YELLOW: &str = "\x1b[38;5;228m";

fn colour(kind: Kind) -> &'static str {
    match kind {
        Kind::Clock => VIOLET,
        Kind::Heard => ORANGE,
    }
}

/// What one line of the sidebar shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Title,
    /// The names of the two columns.
    Kinds,
    Slots([Option<usize>; 2]),
    /// The name of whatever is listed below it.
    Heading,
    Knob(usize),
    Picks([Option<usize>; 2]),
    Patch(usize),
    /// The name being typed.
    Name,
    Info,
    Help(&'static str),
    Blank,
}

/// A list with more lines than there is space for.
pub struct Scroll {
    /// The line of the sidebar that it starts on, and how many of them it has.
    pub from: usize,
    pub visible: usize,
    /// Its first line that shows, and how many there are.
    pub first: usize,
    pub all: usize,
}

impl Scroll {
    /// Puts a piece of a thin bar at the end of a line, if the list is there and some
    /// of it doesn't show.
    pub fn mark(&self, at: usize, line: String) -> String {
        let hidden = self.all.saturating_sub(self.visible);
        let Some(at) = at.checked_sub(self.from).filter(|a| *a < self.visible) else {
            return line;
        };
        if hidden == 0 || self.visible < 2 {
            return line;
        }
        let long = (self.visible * self.visible / self.all).max(1);
        let space = self.visible - long;
        // It only touches an end if the list does.
        let top = match self.first.min(hidden) {
            0 => 0,
            first if first == hidden => space,
            first => (first * space / hidden)
                .min(space.saturating_sub(1))
                .max(1)
                .min(space),
        };
        let here = (top..top + long).contains(&at);
        let piece = if here {
            "\x1b[38;5;250m┃"
        } else {
            "\x1b[38;5;240m│"
        };
        // The last column is blank, but for what comes after it in colour codes.
        let mut in_code = false;
        let mut last = None;
        for (i, c) in line.char_indices() {
            match c {
                '\x1b' => in_code = true,
                'm' if in_code => in_code = false,
                _ if !in_code => last = Some((i, c.len_utf8())),
                _ => {}
            }
        }
        match last {
            Some((i, size)) => format!("{}{piece}{}", &line[..i], &line[i + size..]),
            None => line,
        }
    }
}

impl Rack {
    #[cfg(test)]
    fn rows(&self, rows: u16) -> Vec<Row> {
        self.lay_out_rows(rows).0
    }

    /// What each line shows, and the lists that may not show all of theirs.
    fn lay_out_rows(&self, rows: u16) -> (Vec<Row>, [Scroll; 2]) {
        let rows = rows as usize;
        let mut lines = vec![Row::Title];
        let (items, at, help): (Vec<Row>, _, &[&'static str]) = match self.menu {
            Menu::Closed => {
                let list = (0..self.own().len()).map(Row::Knob).collect();
                (list, self.knob, &[])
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
        let space = rows.saturating_sub(3 + items.len().min(4)).max(1);
        let slots = columns(self.column(true), self.column(false), Row::Slots);
        let here = |r: &Row| matches!(r, Row::Slots(two) if two.contains(&Some(self.selected)));
        let at_slot = slots.iter().position(here).unwrap_or(0);
        let from = (at_slot + 1).saturating_sub(space);
        let above = Scroll {
            from: lines.len(),
            visible: slots.len().min(space),
            first: from,
            all: slots.len(),
        };
        lines.extend(slots.into_iter().skip(from).take(space));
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
        let below = Scroll {
            from: lines.len(),
            visible: items.len().min(visible),
            first,
            all: items.len(),
        };
        lines.extend(items.into_iter().skip(first).take(visible));
        let spare = rows.saturating_sub(1 + help.len() + lines.len());
        lines.extend(vec![Row::Blank; spare]);
        lines.push(Row::Info);
        lines.extend(help.iter().map(|h| Row::Help(h)));
        lines.truncate(rows);
        (lines, [above, below])
    }

    /// Draws the sidebar as `rows` lines, each exactly `WIDTH` columns wide.
    pub fn draw(&self, rows: u16) -> Vec<String> {
        const W: usize = WIDTH as usize;
        let line = |row| match row {
            Row::Title => {
                let playing = self.slots.iter().filter(|s| s.on).count();
                let staying = self.slots.iter().filter(|s| self.is_shown(s)).count();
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
                // In a menu, the arrows are for that.
                let arrows = if self.menu_closed() { SELECT } else { "" };
                let w = HALF - 1 - arrows.chars().count();
                kind("Sources", sources, HALF)
                    + &kind("Operators", !sources, w)
                    + &format!("{DIM}{arrows}{BASE} ")
            }
            Row::Slots(two) => self.pair(two, |i| self.draw_slot(i)),
            Row::Heading if self.menu_closed() && self.here().is_some() => {
                columns_heading(&self.slots[self.selected].title)
            }
            Row::Heading => {
                let text = match &self.menu {
                    Menu::Add(_) => "Add:",
                    Menu::Patches { .. } => "Patches",
                    Menu::Name {
                        renaming: Some(_), ..
                    } => "New name:",
                    Menu::Name { .. } => "Save this rack as:",
                    _ => "Empty. Press a to add something.",
                };
                heading(text)
            }
            Row::Knob(i) => draw_knob(&self.own()[i], i == self.knob),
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
            Row::Info => format!(" {}", fit(&self.info(), W - 1)),
            Row::Help(text) => format!("{DIM}{text:<W$.W$}"),
            Row::Blank => " ".repeat(W),
        };
        let (rows, [above, below]) = self.lay_out_rows(rows);
        let marked = |(i, row)| below.mark(i, above.mark(i, line(row)));
        rows.into_iter()
            .enumerate()
            .map(|r| format!("{BASE}{}\x1b[0m", marked(r)))
            .collect()
    }

    /// Two cells side by side, each `HALF` columns wide.
    fn pair(&self, two: [Option<usize>; 2], draw: impl Fn(usize) -> String) -> String {
        two.map(|i| i.map_or(" ".repeat(HALF), &draw)).concat()
    }

    fn draw_slot(&self, i: usize) -> String {
        let s = &self.slots[i];
        let chosen = i == self.selected;
        let back = if chosen { "\x1b[48;5;238m" } else { "" };
        let (shade, light) = match (s.locked, s.on) {
            (false, true) => ("\x1b[38;5;120m", "●"),
            (false, false) => ("\x1b[38;5;240m", "○"),
            (true, true) => (YELLOW, "◆"),
            (true, false) => (YELLOW, "◇"),
        };
        let name = if s.on { BRIGHT } else { DIM };
        let w = HALF - 3;
        format!("{back} {shade}{light}{name} {:<w$.w$}{BASE}", s.title)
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

    /// The line at the bottom, in its colours. If the slider isn't at its default and
    /// there is room, it says how to make it that.
    fn info(&self) -> Vec<(&'static str, String)> {
        let mut line = self.about_selected();
        let free = self.message.is_empty() && !self.choosing() && self.picking.is_none();
        if free && self.chosen().is_some_and(|k| !k.is_as_it_came()) {
            say_how_to_keep(&mut line);
        }
        line
    }

    fn about_selected(&self) -> Vec<(&'static str, String)> {
        let plain = |text: &str| vec![(PLAIN, text.to_owned())];
        if !self.message.is_empty() || self.choosing() {
            return plain(&self.message);
        }
        let (Some(slot), Some(k)) = (self.slots.get(self.selected), self.chosen()) else {
            return Vec::new();
        };
        if let Some(kind) = self.picking {
            return choices(k, kind);
        }
        if k.links == [None; 2] {
            if slot.locked {
                return plain("locked: g and m leave this one alone");
            }
            return vec![
                (VIOLET, "c: follow a clock  ".into()),
                (ORANGE, "v: follow a signal".into()),
            ];
        }
        let mut line = plain(&format!("{}:", k.param.label));
        for kind in Kind::ALL {
            if let Some(l) = k.link(kind) {
                let keys = match kind {
                    Kind::Clock => "<>",
                    Kind::Heard => ",.",
                };
                line.push((
                    colour(kind),
                    format!(" {} {:+.1}", l.signal.name(), l.depth),
                ));
                line.push((DIM, format!(" {keys} ")));
            }
        }
        line
    }

    /// Handles the mouse. `x` is relative to the sidebar, which has so many `rows`.
    pub fn mouse(&mut self, mouse: Mouse, x: i32, y: u16, rows: u16) {
        match mouse {
            Mouse::Drag => {
                if let Some(i) = self.dragging {
                    self.slide(i, x);
                }
                return;
            }
            Mouse::Up => {
                self.dragging = None;
                return;
            }
            _ => {}
        }
        let row = self.lay_out_rows(rows).0.get(y as usize).copied();
        let Some(row) = row.filter(|_| x >= 0) else {
            return;
        };
        let left = mouse == Mouse::Down(MouseButton::Left);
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
                Some(i) if mouse == Mouse::Down(MouseButton::Right) => self.lock(i),
                _ => {}
            },
            Row::Picks(two) if left => {
                if let Some(i) = one(two) {
                    self.add(i);
                }
            }
            Row::Patch(i) if left => self.choose(i),
            Row::Patch(_) => {
                let last = self.entries.len() - 1;
                if let Menu::Patches { at, deleting } = &mut self.menu {
                    match mouse {
                        Mouse::ScrollUp => *at = at.saturating_sub(1),
                        Mouse::ScrollDown => *at = (*at + 1).min(last),
                        _ => return,
                    }
                    *deleting = false;
                }
            }
            Row::Knob(i) => {
                let start = TRACK_START as i32;
                let track = start - 1..=start + TRACK as i32;
                self.knob = i;
                // In the columns for it, everything is about what it follows.
                let follows = match x as usize {
                    HEARD_START.. => Some(Kind::Heard),
                    TAG_START.. => Some(Kind::Clock),
                    _ => None,
                };
                self.picking = None;
                self.zero = None;
                self.message.clear();
                match mouse {
                    Mouse::Down(MouseButton::Left) if let Some(kind) = follows => {
                        self.connect_selected(kind);
                    }
                    Mouse::Down(MouseButton::Right) if let Some(kind) = follows => {
                        let usual = self.config.connect;
                        self.by_hand(i, |k| k.disconnect(kind, usual));
                    }
                    Mouse::ScrollUp if let Some(kind) = follows => {
                        self.by_hand(i, |k| k.deepen(kind, 0.1));
                    }
                    Mouse::ScrollDown if let Some(kind) = follows => {
                        self.by_hand(i, |k| k.deepen(kind, -0.1));
                    }
                    Mouse::Down(MouseButton::Left) if track.contains(&x) => {
                        self.dragging = Some(i);
                        self.slide(i, x);
                    }
                    Mouse::Down(MouseButton::Left) => {}
                    Mouse::Down(MouseButton::Right) => self.reset(),
                    Mouse::ScrollUp => self.nudge(1.0),
                    Mouse::ScrollDown => self.nudge(-1.0),
                    Mouse::Drag | Mouse::Up => {} // see above
                }
                self.select_knob(i);
            }
            _ => {}
        }
    }

    fn slide(&mut self, i: usize, x: i32) {
        self.by_hand(i, |k| k.param.slide(along_track(x, TRACK_START)));
    }
}

/// How far along a track is that starts here, from 0 to 1.
pub fn along_track(x: i32, start: usize) -> f32 {
    (x - start as i32) as f32 / (TRACK - 1) as f32
}

/// If there is room.
pub fn say_how_to_keep(line: &mut Vec<(&'static str, String)>) {
    const KEEP: &str = "  D: keep";
    let taken: usize = line.iter().map(|(_, text)| text.chars().count()).sum();
    if taken + KEEP.len() < WIDTH as usize {
        line.push((DIM, KEEP.into()));
    }
}

/// Lists the sources beside the operators, under a heading.
fn columns(left: Vec<usize>, right: Vec<usize>, row: fn([Option<usize>; 2]) -> Row) -> Vec<Row> {
    let rows = left.len().max(right.len());
    let heading = (rows > 0).then_some(Row::Kinds);
    let pairs = (0..rows).map(|i| row([left.get(i).copied(), right.get(i).copied()]));
    heading.into_iter().chain(pairs).collect()
}

/// The name above a list.
pub fn heading(text: &str) -> String {
    format!("{TEAL} ── {text:<w$.w$} ", w = WIDTH as usize - 5)
}

/// The same for a component, with the names of the columns for what its sliders
/// follow. A long name takes the place of the arrows.
fn columns_heading(title: &str) -> String {
    let short = title.chars().count() + 5 <= SET_START;
    let (end, arrows) = if short {
        (SET_START, SET)
    } else {
        (TAG_START - 1, "")
    };
    let w = TAG_START - end;
    format!(
        "{TEAL} ── {title:<name$.name$}{DIM}{arrows:<w$}{VIOLET}{:<CLOCK$} {ORANGE}{:<HEARD$} ",
        "clock",
        "signal",
        name = end - 4,
    )
}

/// Everything of a kind, with the one that a slider follows marked.
fn choices(k: &Knob, kind: Kind) -> Vec<(&'static str, String)> {
    let now = k.link(kind);
    let names = kind.signals().iter().map(|s| s.name()).chain(["none"]);
    let chosen = now.map_or("none", |l| l.signal.name());
    let mut line = Vec::new();
    let mut before = ' ';
    for name in names {
        let here = name == chosen;
        line.push((PLAIN, if here { '‹' } else { before }.to_string()));
        line.push((if here { colour(kind) } else { DIM }, name.to_owned()));
        before = if here { '›' } else { ' ' };
    }
    line.push((PLAIN, before.to_string()));
    if let Some(l) = now {
        line.push((colour(kind), format!(" {:+.1}", l.depth)));
    }
    line
}

/// Puts some texts in a row that is exactly so wide.
pub fn fit(texts: &[(&str, String)], width: usize) -> String {
    let (mut line, mut left) = (String::new(), width);
    for (style, text) in texts {
        let text: String = text.chars().take(left).collect();
        left -= text.chars().count();
        line += &format!("{style}{text}");
    }
    line + &" ".repeat(left)
}

/// The name of a kind of thing, brighter if one of them is selected.
pub fn kind(text: &str, here: bool, width: usize) -> String {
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

/// The name of a slider in so many columns. One of your own defaults has a dot.
pub fn label(p: &Param, width: usize) -> String {
    let name = if p.is_yours() {
        let short: String = p.label.chars().take(width - 2).collect();
        format!("{short} •")
    } else {
        p.label.clone()
    };
    format!("{name:<width$.width$}")
}

/// The dot is where you set the slider. When it follows something, a thick line
/// shows where that has taken it, in the colour of what did it: first the clock, then
/// what is heard. If that takes back some of what the clock did, a thin line shows
/// how much.
fn draw_knob(k: &Knob, selected: bool) -> String {
    let p = &k.param;
    // What is outside the range shows at the end.
    let cell = |value: f32| cell(p, value);
    let (set, live) = (cell(p.value), cell(k.live));
    let clocked = match k.links {
        [None, _] => set,
        [_, None] => live,
        _ => cell(k.clocked),
    };
    let within = |i: usize, to: usize| (set.min(to)..=set.max(to)).contains(&i);
    let track: String = (0..TRACK)
        .map(|i| match i {
            _ if i == set => format!("{BRIGHT}●{BASE}"),
            _ if k.links == [None; 2] && i < set => format!("{TEAL}━"),
            _ if within(i, live) && within(i, clocked) => format!("{VIOLET}━"),
            _ if within(i, live) => format!("{ORANGE}━"),
            _ if within(i, clocked) => format!("{ORANGE}─"),
            _ => "\x1b[38;5;240m─".to_owned(),
        })
        .collect();
    let (mark, style) = if selected { (">", BRIGHT) } else { (" ", "") };
    let name = label(p, LABEL);
    let value_style = if p.changed() { BRIGHT } else { "" };
    let value = p.shows(k.live);
    let [clock, heard] = k.links.map(|l| l.map_or("", |l| l.signal.name()));
    format!(
        "{style} {mark} {name}{BASE}{track}{BASE}{value_style}{value:>6.6} {BASE}{VIOLET}{clock:<CLOCK$} {ORANGE}{heard:<HEARD$} "
    )
}

/// The place on a track where a value is.
pub fn cell(p: &Param, value: f32) -> usize {
    (p.share(value) * (TRACK - 1) as f32).round() as usize
}

#[cfg(test)]
mod tests {
    use super::super::{Link, Signal};
    use super::*;
    use crate::input::{KeyCode, KeyEvent, KeyModifiers};

    fn rack() -> Rack {
        let mut r = Rack::fixed();
        r.compile(&mut crate::render::Renderer::new(16, 16).unwrap());
        r.fill("hexagons,cube,kaleidoscope,trails").unwrap();
        r.slots[2].on = false;
        r
    }

    fn mouse(r: &mut Rack, kind: Mouse, x: i32, row: u16) {
        r.mouse(kind, x, row, 40);
    }

    /// What is on screen, without colour codes.
    fn text(line: &str) -> String {
        let mut parts = line.split('\x1b');
        let first = parts.next().unwrap_or_default().to_owned();
        first
            + &parts
                .map(|s| s.split_once('m').unwrap().1)
                .collect::<String>()
    }

    fn width(line: &str) -> usize {
        text(line).chars().count()
    }

    /// The track of a slider from 0 to 1.1, whose cells are 0.1 apart. Clocks are
    /// `c`, signals `s`, and what those take back from the clock `-`.
    fn track(set: f32, clock: Option<f32>, heard: Option<f32>) -> String {
        let mut k = Knob::new(crate::slider::Param {
            max: 1.1,
            step: 0.1,
            decimals: 1,
            ..crate::slider::Param::choice("a", "A", 2, 0)
        });
        k.param.value = set;
        let link = |signal| {
            move |push: f32| Link {
                signal,
                depth: push / 1.1,
            }
        };
        k.links = [
            clock.map(link(Signal::Pulse)),
            heard.map(link(Signal::Beat)),
        ];
        let levels = crate::audio::Levels {
            pulse: 1.0,
            beat: 1.0,
            ..Default::default()
        };
        k.update(&levels, crate::settings::Settings::fixed().pace(), 0.0, 0.0);
        let line = draw_knob(&k, false);
        let mut cells = String::new();
        for part in line.split('\x1b').skip(1) {
            let (code, rest) = part.split_once('m').unwrap();
            let Some(c) = rest.chars().next().filter(|c| "●━─".contains(*c)) else {
                continue;
            };
            cells.push(match (format!("\x1b{code}m").as_str(), c) {
                (_, '●') => 'o',
                (TEAL, _) => '=',
                (VIOLET, '━') => 'c',
                (ORANGE, '━') => 's',
                (ORANGE, _) => '-',
                _ => '.',
            });
        }
        cells
    }

    #[test]
    fn the_line_shows_what_moves_a_slider() {
        for (set, clock, heard, expected) in [
            (0.3, None, None, "===o........"),
            (0.3, Some(0.3), None, "...occc....."),
            (0.3, None, Some(0.2), "...oss......"),
            (0.3, Some(0.3), Some(0.2), "...occcss..."),
            (0.3, Some(0.3), Some(-0.2), "...oc--....."),
            (0.3, Some(0.3), Some(-0.3), "...o---....."),
            (0.3, Some(0.2), Some(-0.4), ".sso--......"),
            (0.9, Some(0.5), Some(0.5), ".........occ"),
        ] {
            assert_eq!(track(set, clock, heard), expected);
        }
    }

    #[test]
    fn the_columns_line_up_with_their_names() {
        let mut r = rack();
        let links = [(Signal::Pulse, 1.0), (Signal::Treble, -1.0)];
        r.slots[1].knobs[1].links = links.map(|(signal, depth)| Some(Link { signal, depth }));
        for (i, title) in [(1, "Cube"), (2, "Kaleidoscope")] {
            r.select(i, true);
            r.knob = 1;
            let lines: Vec<Vec<char>> = r
                .draw(40)
                .iter()
                .map(|l| text(l).chars().collect())
                .collect();
            let at = |row: usize, from: usize, n: usize| -> String {
                lines[row][from..from + n].iter().collect()
            };
            let head = lines
                .iter()
                .position(|l| l.starts_with(&[' ', '─', '─']))
                .unwrap();
            assert_eq!(at(head, 4, title.len() + 1), format!("{title} "));
            assert_eq!(at(head, TAG_START, CLOCK + 1 + HEARD), "clock signal");
            if i == 1 {
                assert_eq!(at(head + 2, TAG_START, CLOCK + 1 + HEARD), "pulse treble");
                assert!(text(&r.draw(40)[39]).contains("Size: pulse +1.0 <>  treble -1.0 ,."));
            }
        }
    }

    #[test]
    fn the_longest_texts_fit_at_the_bottom() {
        let r = rack();
        let size =
            |texts: &[(&str, String)]| -> usize { texts.iter().map(|t| t.1.chars().count()).sum() };
        let mut k = r.slots[1].knobs[1].clone();
        k.param.label = "W".repeat(LABEL);
        for s in Signal::ALL {
            k.links[s.kind() as usize] = Some(Link {
                signal: s,
                depth: -1.0,
            });
            assert!(size(&choices(&k, s.kind())) < WIDTH as usize, "{s:?}");
        }
        let mut r = rack();
        for s in [Signal::Pulse, Signal::Treble] {
            k.links[s.kind() as usize] = Some(Link {
                signal: s,
                depth: -1.0,
            });
        }
        r.slots[1].knobs[1] = k;
        r.select(1, true);
        r.knob = 1;
        assert!(size(&r.info()) < WIDTH as usize);
        r.knob = 0;
        assert!(size(&r.info()) < WIDTH as usize);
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
            for rows in [1, 2, 6, 9, 14, 23, 60] {
                for knob in 0..r.own().len() {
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
        let empty = Rack::fixed().draw(20);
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
            mouse(&mut r, Mouse::ScrollDown, 9, row);
        }
        assert_eq!((at(&r), shown(&r).1), (count, 1));
        for _ in 0..5 {
            mouse(&mut r, Mouse::ScrollUp, 9, row);
        }
        assert_eq!((at(&r), shown(&r).1), (count - 5, 1));
        for _ in 0..99 {
            mouse(&mut r, Mouse::ScrollDown, 9, row);
        }
        assert_eq!((at(&r), shown(&r).1), (39, 40 - count));
    }

    #[test]
    fn a_bar_shows_where_a_list_is() {
        let bar = |first, visible, all| {
            let scroll = Scroll {
                from: 1,
                visible,
                first,
                all,
            };
            let line = |i| scroll.mark(i, "ab\x1b[1m \x1b[0m".into());
            assert!(line(0).ends_with("m \x1b[0m") && line(visible + 1) == line(0));
            assert!((0..=visible).all(|i| text(&line(i)).chars().count() == 3));
            let ends = (1..=visible).map(|i| text(&line(i)).pop().unwrap());
            ends.collect::<String>()
        };
        assert_eq!(bar(0, 4, 4), "    ");
        assert_eq!(bar(0, 4, 8), "┃┃││");
        assert_eq!(bar(1, 4, 8), "│┃┃│");
        assert_eq!(bar(4, 4, 8), "││┃┃");
        // It only touches an end when the list does, if it has the space for that.
        assert_eq!(bar(1, 5, 90), "│┃│││");
        assert_eq!(bar(84, 5, 90), "│││┃│");
        assert_eq!(bar(85, 5, 90), "││││┃");
        for (visible, all) in [(1, 9), (2, 3), (2, 90), (3, 4)] {
            for first in 0..=all - visible {
                bar(first, visible, all);
            }
        }
        // The rack has one when it is too tall.
        let mut r = Rack::fixed();
        r.starter();
        let long = |r: &Rack, rows| r.draw(rows).iter().any(|l| l.contains('┃'));
        assert!(long(&r, 14) && !long(&r, 60));
    }

    #[test]
    fn mouse_switches_drags_and_connects() {
        let mut r = rack();
        let left = Mouse::Down(MouseButton::Left);
        let right = Mouse::Down(MouseButton::Right);
        let other = HALF as i32;
        mouse(&mut r, left, other + 1, 2); // the kaleidoscope's light
        assert!(r.slots[2].on && r.selected == 2);
        mouse(&mut r, right, other + 9, 3); // the trails
        assert!(r.slots[3].locked && r.selected == 3);
        r.key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        assert!(!r.slots[3].locked && r.message == "unlocked Zoom trails");
        mouse(&mut r, left, 12, 2); // the cube's name
        assert!(r.slots[1].on && r.selected == 1);
        // Title, column names, two rows, heading, amount, then the cube's own sliders.
        mouse(&mut r, left, TRACK_START as i32, 6);
        mouse(&mut r, Mouse::Drag, 500, 20);
        assert_eq!(r.slots[1].knobs[1].param.value, 2.0);
        mouse(&mut r, Mouse::Up, 500, 20);
        let (clock, heard) = (TAG_START as i32 + 1, HEARD_START as i32);
        let follows = |r: &Rack| {
            let links = r.slots[1].knobs[2]
                .links
                .map(|l| l.map(|l| (l.signal, l.depth)));
            (links[0], links[1])
        };
        let value = r.slots[1].knobs[2].param.value;
        mouse(&mut r, left, heard, 7);
        mouse(&mut r, left, clock, 7);
        mouse(&mut r, left, clock, 7);
        assert!(text(&r.draw(40)[39]).contains("pulse‹bar›wave slow none"));
        mouse(&mut r, Mouse::ScrollUp, clock, 7);
        mouse(&mut r, Mouse::ScrollDown, heard, 7);
        let both = (Some((Signal::Bar, 0.3)), Some((Signal::Bass, 0.4)));
        assert_eq!(follows(&r), both);
        assert!(text(&r.draw(40)[39]).contains("bar +0.3 <>  bass +0.4 ,."));
        mouse(&mut r, right, heard, 7);
        assert_eq!(follows(&r), (both.0, None));
        // Nothing to make stronger or to stop, so the slider is left alone too.
        mouse(&mut r, Mouse::ScrollUp, heard, 7);
        mouse(&mut r, right, heard, 7);
        assert_eq!(follows(&r), (both.0, None));
        mouse(&mut r, right, 5, 7);
        assert_eq!(follows(&r), (None, None));
        assert_eq!(r.slots[1].knobs[2].param.value, value);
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
    }
}
