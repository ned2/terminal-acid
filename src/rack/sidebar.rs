//! Draws the rack's sidebar and handles the mouse in it.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::auto::MODES;
use super::{AUTO, Entry, Kind, Knob, Menu, Rack, THRESHOLD};
use crate::settings::DOES;
use crate::timeline::{MARKS, Mark};

pub const WIDTH: u16 = 48;

// Columns: " > label        ━━━●────────  0.50 pulse treble "
const LABEL: usize = 13;
const TRACK_START: usize = 3 + LABEL;
const TRACK: usize = 12;
const TAG_START: usize = TRACK_START + TRACK + 7;
/// The clock that a slider follows, and after it what it hears.
const CLOCK: usize = 5;
const HEARD: usize = 6;
const HEARD_START: usize = TAG_START + CLOCK + 1;
const TAGS: usize = CLOCK + 1 + HEARD;
/// The shared sliders have longer names, but follow nothing.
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
/// Where that goes beside the name of a component: above the sliders.
const SET_START: usize = TRACK_START + 3;
/// This many of a list go before the help.
const ENOUGH: usize = 6;
/// How wide most names of patches are.
const NAME: usize = 12;

const BASE: &str = "\x1b[0;48;5;235;38;5;250m";
const BRIGHT: &str = "\x1b[1;38;5;231m";
const DIM: &str = "\x1b[38;5;244m";
const PLAIN: &str = "\x1b[38;5;253m";
const TEAL: &str = "\x1b[38;5;80m";
/// Clocks are violet and what is heard is orange, wherever they show. Nothing else
/// on a slider has these colours. They are far apart for the colour-blind too.
const VIOLET: &str = "\x1b[38;5;141m";
const ORANGE: &str = "\x1b[38;5;215m";
/// For what is locked.
const YELLOW: &str = "\x1b[38;5;228m";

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
            Row::Heading if self.menu_closed() && !self.slots.is_empty() => {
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
                heading(text, false)
            }
            Row::Global => format!("{TEAL} ── {:<w$}", "Global", w = W - 4),
            Row::Knob(i) if self.shared_at(i).is_some() => {
                let (names, tag): (&[&str], _) = match self.shared_at(i) {
                    Some(THRESHOLD) if self.beat_light => (&[], (BRIGHT, "●")),
                    Some(THRESHOLD) => (&[], (DIM, "·")),
                    Some(AUTO) => (&MODES, (DIM, "")),
                    _ => (&[], (DIM, self.knob_at(i).param.unit.as_str())),
                };
                let knob = self.knob_at(i);
                draw_knob(knob, i == self.knob, LABEL + WIDER, names, Some(tag))
            }
            Row::Knob(i) if self.trigger.is_some() => {
                let k = self.knob_at(i);
                let names: &[&str] = match k.param.name.as_str() {
                    "does" => &DOES,
                    _ => &[],
                };
                let unit = Some((DIM, k.param.unit.as_str()));
                draw_knob(k, i == self.knob, LABEL, names, unit)
            }
            Row::Knob(i) => draw_knob(self.knob_at(i), i == self.knob, LABEL, &[], None),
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

    fn draw_trigger(&self, i: usize) -> String {
        let t = &self.triggers[i];
        let back = if self.just_fired(i) {
            "\x1b[48;5;130m" // it has just changed the patch
        } else if self.trigger == Some(i) {
            "\x1b[48;5;238m"
        } else {
            ""
        };
        // The same as on the timeline.
        let Mark { symbol, colour } = MARKS[i];
        let [r, g, b] = colour;
        let (light, name) = if t.on {
            (format!("\x1b[38;2;{r};{g};{b}m"), BRIGHT)
        } else {
            ("\x1b[38;5;240m".into(), DIM)
        };
        let w = THIRD - 3;
        format!("{back} {light}{symbol}{name} {:<w$.w$}{BASE}", t.name)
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

    /// The line at the bottom, in its colours.
    fn info(&self) -> Vec<(&'static str, String)> {
        let plain = |text: &str| vec![(PLAIN, text.to_owned())];
        if !self.message.is_empty() || self.choosing() {
            return plain(&self.message);
        }
        let k = self.knob_at(self.knob);
        match self.shared_at(self.knob) {
            Some(THRESHOLD) => return plain("higher: fewer beats. Shared by everything"),
            Some(AUTO) => return plain("changes the patch by itself. Key: A"),
            Some(_) => return plain("for g, m, undo and loading. 0: at once"),
            None => {}
        }
        if let Some(t) = self.trigger {
            return plain(&self.trigger_status(t));
        }
        let Some(slot) = self.slots.get(self.selected) else {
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
                (VIOLET, "c: follow a clock   ".into()),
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
                // In the columns for it, everything is about what it follows.
                let follows = match x as usize {
                    _ if !self.can_follow() => None,
                    HEARD_START.. => Some(Kind::Heard),
                    TAG_START.. => Some(Kind::Clock),
                    _ => None,
                };
                if event.kind != MouseEventKind::Moved {
                    self.picking = None;
                    self.message.clear();
                }
                match event.kind {
                    MouseEventKind::Down(MouseButton::Left) if let Some(kind) = follows => {
                        self.connect_selected(kind);
                    }
                    MouseEventKind::Down(MouseButton::Right) if let Some(kind) = follows => {
                        let usual = self.config.connect;
                        self.by_hand(i, |k| k.disconnect(kind, usual));
                    }
                    MouseEventKind::ScrollUp if let Some(kind) = follows => {
                        self.by_hand(i, |k| k.deepen(kind, 0.1));
                    }
                    MouseEventKind::ScrollDown if let Some(kind) = follows => {
                        self.by_hand(i, |k| k.deepen(kind, -0.1));
                    }
                    MouseEventKind::Down(MouseButton::Left) if track.contains(&x) => {
                        self.dragging = Some(i);
                        self.slide(i, x);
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
        self.by_hand(i, |k| {
            let p = &mut k.param;
            p.set(p.min + fraction.clamp(0.0, 1.0) * (p.max - p.min));
        });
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
        return format!("{TEAL} ── {text:<start$}{DIM}{SET} ");
    }
    format!("{TEAL} ── {text:<w$.w$} ")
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
fn fit(texts: &[(&str, String)], width: usize) -> String {
    let (mut line, mut left) = (String::new(), width);
    for (style, text) in texts {
        let text: String = text.chars().take(left).collect();
        left -= text.chars().count();
        line += &format!("{style}{text}");
    }
    line + &" ".repeat(left)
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

/// The dot is where you set the slider. When it follows something, a thick line
/// shows where that has taken it, in the colour of what did it: first the clock, then
/// what is heard. If that takes back some of what the clock did, a thin line shows
/// how much.
/// `names` are for the positions, if they mean something other than a number.
/// `tag` goes at the end, with its style. Without one, there is what it follows.
fn draw_knob(
    k: &Knob,
    selected: bool,
    label: usize,
    names: &[&str],
    tag: Option<(&str, &str)>,
) -> String {
    let p = &k.param;
    // What is outside the range shows at the end.
    let cell = |value: f32| {
        let at = (value - p.min) / (p.max - p.min);
        (at.clamp(0.0, 1.0) * (TRACK - 1) as f32).round() as usize
    };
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
    let value_style = if p.changed() { BRIGHT } else { "" };
    let end = LABEL + TAGS - label;
    let value = match names.get(k.live as usize) {
        Some(name) => format!("{value_style}  {name:<w$}{BASE}", w = 5 + end),
        None => {
            let value = format!("{:.*}", p.decimals, k.live);
            let tags = match tag {
                Some((style, tag)) => format!("{style}{tag:<end$}"),
                None => {
                    let [clock, heard] = k.links.map(|l| l.map_or("", |l| l.signal.name()));
                    format!("{VIOLET}{clock:<CLOCK$} {ORANGE}{heard:<HEARD$}")
                }
            };
            format!("{value_style}{value:>6.6} {BASE}{tags}")
        }
    };
    format!(
        "{style} {mark} {:<label$.label$}{BASE}{track}{BASE}{value} ",
        p.label,
    )
}

#[cfg(test)]
mod tests {
    use super::super::{Link, Signal};
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn rack() -> Rack {
        let mut r = Rack::fixed();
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
        let line = draw_knob(&k, false, LABEL, &[], None);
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
            assert_eq!(at(head, TAG_START, TAGS), "clock signal");
            if i == 1 {
                assert_eq!(at(head + 2, TAG_START, TAGS), "pulse treble");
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
        let (clock, heard) = (TAG_START as i32 + 1, HEARD_START as i32);
        let follows = |r: &Rack| {
            let links = r.slots[1].knobs[2]
                .links
                .map(|l| l.map(|l| (l.signal, l.depth)));
            (links[0], links[1])
        };
        let value = r.slots[1].knobs[2].param.value;
        mouse(&mut r, left, heard, 9);
        mouse(&mut r, left, clock, 9);
        mouse(&mut r, left, clock, 9);
        assert!(text(&r.draw(40)[39]).contains("pulse‹bar›wave slow none"));
        mouse(&mut r, MouseEventKind::ScrollUp, clock, 9);
        mouse(&mut r, MouseEventKind::ScrollDown, heard, 9);
        let both = (Some((Signal::Bar, 0.3)), Some((Signal::Bass, 0.4)));
        assert_eq!(follows(&r), both);
        assert!(text(&r.draw(40)[39]).contains("bar +0.3 <>  bass +0.4 ,."));
        mouse(&mut r, right, heard, 9);
        assert_eq!(follows(&r), (both.0, None));
        // Nothing to make stronger or to stop, so the slider is left alone too.
        mouse(&mut r, MouseEventKind::ScrollUp, heard, 9);
        mouse(&mut r, right, heard, 9);
        assert_eq!(follows(&r), (both.0, None));
        mouse(&mut r, right, 5, 9);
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
