//! The Settings sidebar: everything that isn't part of a patch. It has a page for the
//! clocks, and one for which components there are.

use std::cell::Cell;

use super::Rack;
use super::auto::TRIGGERS;
use super::components::{KEYS, Listing};
use super::defaults::{Target, Zero, kept, kept_all, same, went_to};
use super::evolve::Step;
use super::sidebar::{
    BASE, BRIGHT, DIM, HALF, ORANGE, PLAIN, SET, Scroll, TEAL, TRACK, VIOLET, WIDTH, YELLOW,
    along_track, cell, fit, label, say_how_to_keep,
};
use crate::audio::Source;
use crate::input::{KeyCode, KeyEvent, Mouse, MouseButton};
use crate::settings::{Name, Settings};
use crate::signals::Signal;
use crate::slider::Param;
use crate::timeline::MARKS;
use crate::yours::Mine;

const W: usize = WIDTH as usize;
/// Columns: " > label            ━━━●────────   0.50 sec "
const LABEL: usize = 17;
/// On the page for the clocks, which also shows how each one moves.
const SHORT: usize = 9;
const METER: usize = 10;
/// The most lines for what is wrong with your files.
const MISTAKES: usize = 3;
const NO_MIC: &str = "i, or a click on mic, switches it on";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Page {
    Main,
    Components,
    Clocks,
}

/// Something you can select.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Setting(Name),
    /// Opens it.
    Page(Page),
}

struct Group {
    title: &'static str,
    trigger: Option<usize>,
    items: Vec<Item>,
}

/// What one line of the sidebar shows.
#[derive(Clone, PartialEq, Debug)]
enum Row {
    Title,
    /// The name of a group.
    Heading(usize),
    Item(Item),
    /// The clock that there is nothing to set about.
    Pulse,
    /// The names of the two columns of components, and a line of those.
    Kinds,
    Components([Option<usize>; 2]),
    Blank,
    Mistake(String),
    Info,
}

/// What the sidebar shows, and what you are doing in it.
pub struct Panel {
    page: Page,
    /// The selected one on each page.
    main: Item,
    clock: Item,
    pub(super) listing: Listing,
    /// The first line that there was space for. Drawing keeps this up to date.
    top: Cell<usize>,
    dragging: Option<Name>,
    /// Whether the next enter switches the microphone on.
    offers_mic: bool,
    /// Whether the next `D` or `R` keeps it on for every start.
    sure: bool,
    /// Whether the terminal shows real pixels, which some settings are about.
    kitty: bool,
}

impl Panel {
    pub fn new() -> Self {
        Self {
            page: Page::Main,
            main: Item::Setting(Name::Input),
            clock: Item::Setting(Name::Bar),
            listing: Listing::default(),
            top: Cell::new(0),
            dragging: None,
            offers_mic: false,
            sure: false,
            kitty: true,
        }
    }

    /// Another key than the one that was asked for.
    pub fn forget(&mut self, key: KeyCode) {
        self.offers_mic &= key == KeyCode::Enter;
        self.sure &= matches!(key, KeyCode::Char('D' | 'R'));
        self.listing.forget(key);
    }

    fn groups(&self) -> Vec<Group> {
        use Name::*;
        let group = |title, names: &[Name]| Group {
            title,
            trigger: None,
            items: names.iter().copied().map(Item::Setting).collect(),
        };
        if self.page == Page::Clocks {
            return vec![
                group("With the music", &[Bar]),
                group("By themselves", &[Wave, Slow]),
            ];
        }
        let mut groups = vec![
            group("Sound", &[Input, Sensitivity, BeatThreshold]),
            group("Changes", &[Auto, PatchFade, ComponentFade, Hold]),
        ];
        groups.extend((0..TRIGGERS.len()).map(|i| Group {
            trigger: Some(i),
            ..group(TRIGGERS[i].0, &Name::TRIGGERS[i])
        }));
        groups.push(group("Surprises", &[MostPlaying]));
        groups.push(match self.kitty {
            true => group("Screen", &[LongestSide, FpsKitty, Timeline]),
            false => group("Screen", &[FpsBlocks]),
        });
        groups.push(Group {
            title: "Pages",
            trigger: None,
            items: [Page::Components, Page::Clocks].map(Item::Page).into(),
        });
        groups
    }

    /// The selected one, and the group that it is in. The page for the components has
    /// its own.
    fn selected(&self) -> (Item, Group) {
        let item = match self.page {
            Page::Main | Page::Components => self.main,
            Page::Clocks => self.clock,
        };
        let mut groups = self.groups();
        // Another terminal may not have it.
        let has = |g: &Group| g.items.contains(&item);
        match groups.iter().position(has) {
            Some(i) => (item, groups.swap_remove(i)),
            None => (groups[0].items[0], groups.swap_remove(0)),
        }
    }

    fn select(&mut self, item: Item) {
        match self.page {
            Page::Main | Page::Components => self.main = item,
            Page::Clocks => self.clock = item,
        }
    }

    /// Selects the next one, or the first one of the next group.
    fn step(&mut self, forward: bool, by_group: bool) {
        let here = self.selected().0;
        let mut groups: Vec<Vec<Item>> = self.groups().into_iter().map(|g| g.items).collect();
        if !by_group {
            groups = groups.concat().into_iter().map(|i| vec![i]).collect();
        }
        let at = groups.iter().position(|g| g.contains(&here)).unwrap_or(0);
        let by = if forward { 1 } else { groups.len() - 1 };
        self.select(groups[(at + by) % groups.len()][0]);
    }

    pub(super) fn open(&mut self, page: Page) {
        self.page = page;
        self.top.set(0);
        self.listing.begin();
    }

    /// The width of a name, and where the value starts.
    fn columns(&self) -> (usize, usize) {
        let label = match self.page {
            Page::Main | Page::Components => LABEL,
            Page::Clocks => SHORT,
        };
        (label, 3 + label)
    }
}

/// A value as it is called.
fn shows(name: Name, p: &Param, value: f32) -> String {
    match name.choices().get(value as usize) {
        Some(choice) => (*choice).to_owned(),
        None => p.shows(value),
    }
}

/// What it is called outside its group.
fn full(name: Name, config: &Settings) -> String {
    let label = &config[name].label;
    let trigger = Name::TRIGGERS.iter().position(|t| t.contains(&name));
    match trigger {
        Some(i) => format!("{} {}", TRIGGERS[i].0, label.to_lowercase()),
        None => label.clone(),
    }
}

/// What a setting does, and its key if it has one.
fn about(name: Name) -> &'static str {
    use Name::*;
    match name {
        Input => "what it listens to. i: the microphone",
        Sensitivity => "how loud it takes the sound to be. + -",
        BeatThreshold => "how clear a beat has to be",
        Auto => "changes the patch by itself. A",
        PatchFade => "from one patch to the next",
        ComponentFade => "one coming in or going out",
        Hold => "triggers wait after you change it",
        MostPlaying => "components in a surprise",
        LongestSide => "pixels; fewer are faster",
        FpsKitty | FpsBlocks => "pictures a second, at most",
        Timeline => "how much of the music t shows",
        Bar => "beats in a bar",
        Wave | Slow => "up and down, whatever the music does",
        // These say what they wait for instead.
        Amount | DropOn | DropDoes | Break | HitOn | HitDoes | HitRest | BeatOn | BeatDoes
        | BeatRest => "",
    }
}

/// Breaks a text into lines that are at most so wide, and no more than so many.
fn wrap(text: &str, width: usize, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is one");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_owned());
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if lines.len() > most {
        lines.truncate(most);
        let last = lines.last_mut().expect("there is one");
        *last = last.chars().take(width - 1).collect::<String>() + "…";
    }
    lines
}

/// The places of the words for some choices, and how long each is. There is a space
/// on both sides, for the mark around the chosen one.
fn words(names: &[&'static str], start: usize) -> Vec<(usize, &'static str)> {
    let mut at = start;
    let place = |name: &&'static str| {
        let here = at;
        at += name.len() + 2;
        (here, *name)
    };
    names.iter().map(place).collect()
}

fn mic() -> f32 {
    let mut all = Source::ALL.iter();
    all.position(|s| *s == Source::Mic).unwrap_or(0) as f32
}

impl Rack {
    /// Call while Settings are closed: nothing is left that only shows there.
    pub fn settings_closed(&mut self) {
        self.panel.dragging = None;
        self.panel.offers_mic = false;
        self.panel.sure = false;
        self.panel.listing.begin();
    }

    /// Whether the terminal shows real pixels.
    pub fn set_kitty(&mut self, kitty: bool) {
        self.panel.kitty = kitty;
    }

    /// From a page of Settings to the first one. Returns whether there was one open.
    pub fn leave_page(&mut self) -> bool {
        let was = self.panel.page != Page::Main;
        if was {
            self.panel.open(Page::Main);
        }
        was
    }

    /// The microphone, or back to what the computer plays.
    pub fn switch_input(&mut self) {
        let source = match self.config.input() {
            Source::Mic => Source::System,
            _ => Source::Mic,
        };
        self.set_input(source);
        self.message = format!("listening to: {}", source.label());
    }

    /// Only for what you have asked for, as it can switch the microphone on.
    pub fn set_input(&mut self, source: Source) {
        let at = Source::ALL.iter().position(|s| *s == source);
        self.config[Name::Input].value = at.unwrap_or(0) as f32;
    }

    pub fn louder(&mut self, steps: f32) {
        self.adjust(Name::Sensitivity, |p| p.nudge(steps));
        let p = &self.config[Name::Sensitivity];
        self.message = format!("{}: {}", p.label, p.shows_now());
    }

    pub(super) fn switch(&mut self, name: Name) {
        self.adjust(name, |p| p.value = 1.0 - p.value);
    }

    /// Changes a setting. This never switches the microphone on. Returns whether
    /// anything changed.
    fn adjust(&mut self, name: Name, change: impl FnOnce(&mut Param)) -> bool {
        let before = self.config[name].value;
        change(&mut self.config[name]);
        let now = self.config[name].value;
        if name == Name::Input && now == mic() && before != now {
            self.config[name].value = before;
            return false;
        }
        if name == Name::MostPlaying && now != before {
            self.ideas.start_over(); // they may have more, or could do with more
        }
        now != before
    }

    /// Sets some settings as they were. Returns how they are now, and what to say.
    pub(super) fn swap_settings(&mut self, were: &[(Name, f32)]) -> (Vec<(Name, f32)>, String) {
        let now = were.iter().map(|(n, _)| (*n, self.config[*n].value));
        let now = now.collect();
        for (name, value) in were {
            self.adjust(*name, |p| p.value = value.clamp(p.min, p.max));
        }
        let shown = match were {
            [(name, _)] => {
                let p = &self.config[*name];
                format!(
                    "{}: {}",
                    full(*name, &self.config),
                    shows(*name, p, p.value)
                )
            }
            _ => format!("{} settings", were.len()),
        };
        (now, shown)
    }

    /// Goes some steps up or down. The microphone has to be confirmed.
    fn nudge_setting(&mut self, name: Name, steps: f32) {
        let p = &self.config[name];
        if name == Name::Input && steps > 0.0 && p.value != mic() {
            if p.value == mic() - 1.0 {
                self.panel.offers_mic = true;
                self.message = "enter switches the microphone on".into();
            } else {
                self.adjust(name, |p| p.value = (p.value + steps).min(mic() - 1.0));
            }
            return;
        }
        self.adjust(name, |p| p.nudge(steps));
    }

    /// Goes to your default, and straight after that to the one that ships, in turn.
    fn zero_setting(&mut self, name: Name) {
        let target = Target::Setting(name);
        let p = self.config[name].clone();
        let at = |shipped| match shipped {
            true => p.shipped.0,
            false => p.default,
        };
        let last = self.zero.take().filter(|z| z.target == target);
        let last = last.filter(|z| same(&p, p.value, at(z.shipped)));
        let shipped = p.is_yours() && last.as_ref().is_some_and(|z| !z.shipped);
        let to = at(shipped);
        let changed = self.adjust(name, |p| p.value = to);
        if !changed && p.value != to {
            self.message = NO_MIC.into();
            return;
        }
        let known = last.is_some_and(|z| z.undoable);
        if changed && !known {
            self.remember_step(Step::Settings(vec![(name, p.value)]));
        }
        let (value, name) = (shows(name, &p, to), full(name, &self.config));
        self.message = format!("{name}: {value}, {}", went_to(shipped, p.is_yours()));
        self.zero = Some(Zero {
            target,
            shipped,
            undoable: known || changed,
        });
    }

    fn reset_settings(&mut self, title: &str, names: &[Name]) {
        let mut were = Vec::new();
        for name in names {
            let before = self.config[*name].value;
            if self.adjust(*name, |p| p.value = p.default) {
                were.push((*name, before));
            }
        }
        if were.is_empty() {
            self.message = format!("{title} is at its defaults");
            return;
        }
        self.remember_step(Step::Settings(were));
        self.message = format!("reset {title}; u undoes it");
    }

    /// Makes these your defaults: one setting, or those of a group that differ.
    fn keep_settings(&mut self, names: &[Name], group: Option<&str>) {
        let differs = |n: &Name| {
            let p = &self.config[*n];
            !same(p, p.value, p.default)
        };
        let chosen = names.iter().copied();
        let chosen: Vec<Name> = chosen.filter(|n| group.is_none() || differs(n)).collect();
        let keeps_mic = chosen.contains(&Name::Input) && self.config.input() == Source::Mic;
        if keeps_mic && differs(&Name::Input) && !std::mem::take(&mut self.panel.sure) {
            self.panel.sure = true;
            self.message = "the microphone at every start? Again: yes".into();
            return;
        }
        let before: Vec<Param> = chosen.iter().map(|n| self.config[*n].clone()).collect();
        let mine = chosen.iter().zip(&before).map(|(name, p)| Mine {
            path: name.path().split('.').map(str::to_owned).collect(),
            value: (!same(p, p.value, p.shipped.0)).then(|| name.write(p.value)),
            follows: None,
        });
        let mine: Vec<Mine> = mine.collect();
        if !mine.is_empty()
            && let Err(e) = self.write_settings(&mine)
        {
            self.message = e;
            return;
        }
        self.message = match (group, chosen.as_slice()) {
            (None, [name]) => {
                let (old, now) = (&before[0], &self.config[*name]);
                let was_it = same(old, old.value, old.default);
                let new = shows(*name, now, now.default);
                let old = shows(*name, old, old.default);
                kept(
                    &full(*name, &self.config),
                    was_it,
                    now.is_yours(),
                    &new,
                    &old,
                )
            }
            _ => kept_all(group.unwrap_or_default(), chosen.len(), ""),
        };
    }

    /// The keys, while Settings are open.
    pub fn settings_key(&mut self, key: KeyEvent) -> bool {
        self.note_key(key);
        if self.panel.page == Page::Components {
            return self.components_key(key.code);
        }
        let (item, group) = self.panel.selected();
        let faster = if key.modifiers.control { 5.0 } else { 1.0 };
        let in_group = |i: &Item| match i {
            Item::Setting(name) => Some(*name),
            Item::Page(_) => None,
        };
        let names: Vec<Name> = group.items.iter().filter_map(in_group).collect();
        match (key.code, item) {
            (KeyCode::Up | KeyCode::Down, _) => {
                self.panel.step(key.code == KeyCode::Down, false);
            }
            (KeyCode::Tab | KeyCode::BackTab, _) => {
                self.panel.step(key.code == KeyCode::Tab, true);
            }
            (KeyCode::Enter | KeyCode::Right | KeyCode::Char(' '), Item::Page(page)) => {
                self.panel.open(page);
            }
            (KeyCode::Left, Item::Page(_)) => {}
            (KeyCode::Char('0' | 'r' | 'D' | 'R') | KeyCode::Backspace, Item::Page(_)) => {
                self.message = "enter opens this page".into();
            }
            (KeyCode::Left, Item::Setting(name)) => self.nudge_setting(name, -faster),
            (KeyCode::Right, Item::Setting(name)) => self.nudge_setting(name, faster),
            (KeyCode::Enter, Item::Setting(Name::Input))
                if std::mem::take(&mut self.panel.offers_mic) =>
            {
                self.set_input(Source::Mic);
            }
            (KeyCode::Char(' ') | KeyCode::Enter, _) => {
                // Any setting of a trigger is about the same one.
                match names.iter().find(|n| n.is_switch()) {
                    Some(name) if group.trigger.is_some() || item == Item::Setting(*name) => {
                        self.switch(*name);
                    }
                    _ => self.message = "← → change this one".into(),
                }
            }
            (KeyCode::Char('0') | KeyCode::Backspace, Item::Setting(name)) => {
                self.zero_setting(name);
            }
            (KeyCode::Char('D'), Item::Setting(name)) => self.keep_settings(&[name], None),
            (KeyCode::Char('r'), _) => self.reset_settings(group.title, &names),
            (KeyCode::Char('R'), _) => self.keep_settings(&names, Some(group.title)),
            _ => return false,
        }
        true
    }

    /// Handles the mouse. `x` is relative to the sidebar, which has so many `rows`.
    pub fn settings_mouse(&mut self, mouse: Mouse, x: i32, y: u16, rows: u16) {
        let start = self.panel.columns().1;
        match mouse {
            Mouse::Drag => {
                if let Some(name) = self.panel.dragging {
                    self.adjust(name, |p| p.slide(along_track(x, start)));
                }
                return;
            }
            Mouse::Up => {
                self.panel.dragging = None;
                return;
            }
            _ => {}
        }
        let row = self.setting_rows(rows).0.into_iter().nth(y as usize);
        let Some(row) = row.filter(|_| x >= 0) else {
            return;
        };
        self.message.clear();
        self.zero = None;
        self.panel.offers_mic = false;
        self.panel.sure = false;
        self.panel.listing.forget(KeyCode::Esc);
        let left = mouse == Mouse::Down(MouseButton::Left);
        let item = match row {
            Row::Item(item) => item,
            Row::Title if left => {
                self.leave_page();
                return;
            }
            Row::Components(two) => return self.components_mouse(mouse, x as usize, two),
            _ if self.panel.page == Page::Components => return,
            // Away from the sliders, the wheel goes through them.
            _ => {
                match mouse {
                    Mouse::ScrollUp => self.panel.step(false, false),
                    Mouse::ScrollDown => self.panel.step(true, false),
                    _ => {}
                }
                return;
            }
        };
        self.panel.select(item);
        let name = match item {
            Item::Setting(name) => name,
            Item::Page(page) => {
                if left {
                    self.panel.open(page);
                }
                return;
            }
        };
        let (at, first) = (x as usize, start - 1);
        let choices = name.choices();
        match mouse {
            Mouse::Down(MouseButton::Left) if name == Name::Input => {
                let mut words = words(choices, first).into_iter();
                let hit = words.position(|(from, w)| (from..from + w.len() + 2).contains(&at));
                if let Some(i) = hit {
                    self.set_input(Source::ALL[i]);
                }
            }
            Mouse::Down(MouseButton::Left) if !choices.is_empty() => {
                let now = self.config[name].value as usize;
                if (first..first + choices[now].len() + 2).contains(&at) {
                    let next = (now + 1) % choices.len();
                    self.adjust(name, |p| p.value = next as f32);
                }
            }
            Mouse::Down(MouseButton::Left) if (first..=start + TRACK).contains(&at) => {
                self.panel.dragging = Some(name);
                self.adjust(name, |p| p.slide(along_track(x, start)));
            }
            Mouse::Down(MouseButton::Right) => {
                let p = self.config[name].clone();
                if !self.adjust(name, |p| p.value = p.default) && p.changed() {
                    self.message = NO_MIC.into();
                }
            }
            Mouse::ScrollUp | Mouse::ScrollDown => {
                let up = mouse == Mouse::ScrollUp;
                self.nudge_setting(name, if up { 1.0 } else { -1.0 });
                self.panel.offers_mic = false; // that is for the keys
                self.message.clear();
            }
            _ => {}
        }
    }

    /// The two columns of the page for the components, and the line with the
    /// selected one.
    fn component_rows(&self) -> (Vec<Row>, usize) {
        let [left, right] = self.listing();
        let here = self.selected_component();
        let pair = |i| [left.get(i).copied(), right.get(i).copied()];
        let pairs = (0..left.len().max(right.len())).map(pair);
        let at = pairs.clone().position(|two| two.contains(&here));
        (pairs.map(Row::Components).collect(), at.unwrap_or(0))
    }

    /// What each line shows, and the list that may not show all of its own.
    fn setting_rows(&self, rows: u16) -> (Vec<Row>, Scroll) {
        let rows = rows as usize;
        let here = self.panel.selected().0;
        let mut list = Vec::new();
        // Where the selected one is, and the name of its group.
        let (mut at, mut above) = (0, 0);
        let mut lines = vec![Row::Title];
        let groups = match self.panel.page {
            Page::Components => {
                (list, at) = self.component_rows();
                above = at;
                lines.push(Row::Kinds);
                Vec::new()
            }
            _ => self.panel.groups(),
        };
        let head = lines.len();
        for (i, group) in groups.into_iter().enumerate() {
            let heading = list.len();
            list.push(Row::Heading(i));
            if self.panel.page == Page::Clocks && i == 0 {
                list.push(Row::Pulse);
            }
            for item in group.items {
                if item == here {
                    (at, above) = (list.len(), heading);
                }
                list.push(Row::Item(item));
            }
        }
        let mistakes = match self.mistakes().as_slice() {
            [] => Vec::new(),
            [one] => wrap(one, W - 2, MISTAKES),
            all => {
                let text = format!("{} mistakes: {}", all.len(), all[0]);
                wrap(&text, W - 2, MISTAKES)
            }
        };
        // They only take the place of settings if there is enough of it.
        let fits = rows > head + mistakes.len() + 4;
        let mistakes = if fits { mistakes } else { Vec::new() };
        let visible = rows.saturating_sub(head + 1 + mistakes.len()).max(1);
        let lowest = (at + 1).saturating_sub(visible);
        let highest = if at - above < visible { above } else { at };
        let most = list.len().saturating_sub(visible);
        let first = self.panel.top.get().clamp(lowest, highest).min(most);
        self.panel.top.set(first);
        let scroll = Scroll {
            from: head,
            visible: list.len().min(visible),
            first,
            all: list.len(),
        };
        lines.extend(list.into_iter().skip(first).take(visible));
        let end = rows.saturating_sub(1 + mistakes.len());
        lines.resize(lines.len().max(end), Row::Blank);
        lines.extend(mistakes.into_iter().map(Row::Mistake));
        lines.push(Row::Info);
        lines.truncate(rows);
        (lines, scroll)
    }

    /// Draws the sidebar as `rows` lines, each exactly `WIDTH` columns wide.
    pub fn draw_settings(&self, rows: u16) -> Vec<String> {
        let groups = self.panel.groups();
        let here = self.panel.selected().0;
        let component = self.selected_component();
        let line = |row| match row {
            Row::Title => {
                let mine = Name::ALL.iter().filter(|n| **n != Name::Amount);
                let mine = mine.filter(|n| self.config[**n].is_yours()).count();
                let count = match mine + self.own_lists() {
                    _ if self.panel.page == Page::Components => self.count_listed(),
                    0 => String::new(),
                    n => format!("{n} of your own"),
                };
                let name = match self.panel.page {
                    Page::Main => "Settings",
                    Page::Components => "Settings › Components",
                    Page::Clocks => "Settings › Clocks",
                };
                let w = W - 2 - count.len();
                format!("{BRIGHT}\x1b[48;5;238m {name:<w$.w$}{count} ")
            }
            Row::Heading(i) => self.draw_heading(&groups[i], i == 0),
            Row::Item(Item::Page(page)) => self.draw_page_row(page, here == Item::Page(page)),
            Row::Kinds => self.draw_kinds(),
            Row::Components(two) => {
                let cell = |i| self.draw_component(i, component == Some(i));
                two.map(|i| i.map_or(" ".repeat(HALF), cell)).concat()
            }
            Row::Item(Item::Setting(name)) => self.draw_setting(name, here == Item::Setting(name)),
            Row::Pulse => {
                let text = format!("{PLAIN}   {:<SHORT$}{DIM}", "Pulse");
                self.with_meter(text, "every beat", Signal::Pulse)
            }
            Row::Blank => " ".repeat(W),
            Row::Mistake(text) => format!("{YELLOW} {text:<w$}", w = W - 1),
            Row::Info => format!(" {}", fit(&self.about_setting(here), W - 1)),
        };
        let (rows, scroll) = self.setting_rows(rows);
        rows.into_iter()
            .enumerate()
            .map(|(i, r)| format!("{BASE}{}\x1b[0m", scroll.mark(i, line(r))))
            .collect()
    }

    fn draw_heading(&self, group: &Group, first: bool) -> String {
        let Some(i) = group.trigger else {
            let end = match self.panel.page {
                Page::Clocks if first => match self.bpm {
                    Some(bpm) => format!("{bpm:.0} bpm"),
                    None => "no steady beat".into(),
                },
                Page::Main if first => SET.into(),
                _ => String::new(),
            };
            let w = W - 5 - end.chars().count();
            return format!("{TEAL} ── {:<w$.w$}{DIM}{end} ", group.title);
        };
        // The same symbols and colours as on the timeline.
        let [r, g, b] = MARKS[i].colour;
        let own = format!("\x1b[38;2;{r};{g};{b}m");
        let light = match self.just_fired(i) {
            true => format!("{own}●"),
            false => format!("{DIM}○"),
        };
        let on = self.config.is_on(Name::TRIGGERS[i][0]);
        let symbol = if on { own } else { DIM.into() };
        let text = format!("{}: {}", group.title, TRIGGERS[i].1);
        let w = W - 8;
        format!(
            "{TEAL} ── {symbol}{} {TEAL}{text:<w$.w$}{light} ",
            MARKS[i].symbol
        )
    }

    /// The name of a page, and the most important of what is on it.
    fn draw_page_row(&self, page: Page, chosen: bool) -> String {
        use Name::{Bar, Slow, Wave};
        let value = |name| self.config[name].shows_now();
        let (name, mine, text) = match page {
            Page::Components => ("Components", self.own_lists() > 0, self.count_listed()),
            _ => {
                let mine = [Bar, Wave, Slow].iter().any(|n| self.config[*n].is_yours());
                let (bar, wave, slow) = (value(Bar), value(Wave), value(Slow));
                let text = format!("bar {bar}, wave {wave}, slow {slow}");
                ("Clocks", mine, text)
            }
        };
        let name = if mine {
            format!("{name} •")
        } else {
            name.into()
        };
        let (mark, style) = mark(chosen);
        let w = W - 5 - 13;
        format!("{style} {mark} {name:<13}{BASE}{text:<w$.w$}{style}› ")
    }

    fn draw_setting(&self, name: Name, chosen: bool) -> String {
        let p = &self.config[name];
        let (width, _) = self.panel.columns();
        let (mark, style) = mark(chosen);
        let label = label(p, width);
        let bright = if p.changed() { BRIGHT } else { "" };
        let choices = name.choices();
        let value = p.value as usize;
        let rest = match name {
            Name::Input => {
                let words = choices.iter().enumerate().map(|(i, word)| {
                    let offered = self.panel.offers_mic && i as f32 == mic();
                    match i == value {
                        true => format!("{PLAIN}‹{BASE}{bright}{word}{BASE}{PLAIN}›"),
                        false if offered => format!("{ORANGE} {word}?"),
                        false => format!("{DIM} {word} "),
                    }
                });
                let taken: usize = choices.iter().map(|w| w.len() + 2).sum();
                let space = " ".repeat(W - 2 - width - taken);
                // The first mark goes in the space before the values.
                return format!(
                    "{style} {mark} {}{BASE}{}{BASE}{space}",
                    &label[..label.len() - 1],
                    words.collect::<String>(),
                );
            }
            _ if name.is_switch() => format!("{bright}{}", choices[value]),
            _ if !choices.is_empty() => {
                // So that it lines up with the others.
                let space = W - 4 - width - choices[value].len();
                return format!(
                    "{style} {mark} {}{BASE}‹{bright}{}{BASE}›{}",
                    &label[..label.len() - 1],
                    choices[value],
                    " ".repeat(space),
                );
            }
            _ => {
                let track = track(p);
                let value = p.shows_now();
                format!(
                    "{track}{BASE}{bright}{value:>6.6} {BASE}{DIM}{:<5.5}",
                    p.unit
                )
            }
        };
        let signal = match name {
            Name::Bar => Some(Signal::Bar),
            Name::Wave => Some(Signal::Wave),
            Name::Slow => Some(Signal::Slow),
            _ => None,
        };
        let start = format!("{style} {mark} {label}{BASE}");
        if let Some(signal) = signal {
            return self.with_meter(start, &rest, signal);
        }
        let light = match name {
            Name::BeatThreshold if self.beat_light => format!("{BRIGHT}●"),
            Name::BeatThreshold => format!("{DIM}·"),
            _ => " ".into(),
        };
        let space = (W - 2 - 3 - width).saturating_sub(plain(&rest));
        format!("{start}{rest}{}{light} ", " ".repeat(space))
    }

    /// Ends a line with where a clock is right now.
    fn with_meter(&self, start: String, text: &str, signal: Signal) -> String {
        let at = Signal::ALL.iter().position(|s| *s == signal);
        let level = at.and_then(|i| self.clocks.get(i)).copied();
        let full = (level.unwrap_or(0.0) * METER as f32).round() as usize;
        let full = full.min(METER);
        let space = (W - 1 - 3 - SHORT - METER).saturating_sub(plain(text));
        format!(
            "{start}{text}{}{VIOLET}{}\x1b[38;5;240m{} ",
            " ".repeat(space),
            "━".repeat(full),
            "─".repeat(METER - full),
        )
    }

    /// The line at the bottom, in its colours.
    fn about_setting(&self, item: Item) -> Vec<(&'static str, String)> {
        // What is wrong with your files is above this already.
        let mistakes = self.mistakes();
        let again = mistakes.iter().any(|m| self.message.ends_with(m.as_str()));
        if !self.message.is_empty() && !again {
            return vec![(PLAIN, self.message.clone())];
        }
        let name = match item {
            _ if self.panel.page == Page::Components => return vec![(DIM, KEYS.into())],
            Item::Page(Page::Components) => {
                return vec![(PLAIN, "enter: what is in the rack".into())];
            }
            Item::Page(_) => return vec![(PLAIN, "enter: how fast they go".into())],
            Item::Setting(name) => name,
        };
        let trigger = Name::TRIGGERS.iter().position(|t| t.contains(&name));
        let text = match trigger {
            Some(i) => self.trigger_status(i),
            None => about(name).to_owned(),
        };
        let mut line = vec![(PLAIN, text)];
        if self.config[name].changed() {
            say_how_to_keep(&mut line);
        }
        line
    }
}

pub fn mark(chosen: bool) -> (&'static str, &'static str) {
    if chosen { (">", BRIGHT) } else { (" ", "") }
}

fn track(p: &Param) -> String {
    let at = cell(p, p.value);
    let cell = |i: usize| match i {
        _ if i == at => format!("{BRIGHT}●{BASE}"),
        _ if i < at => format!("{TEAL}━"),
        _ => "\x1b[38;5;240m─".to_owned(),
    };
    (0..TRACK).map(cell).collect()
}

/// How many columns a text takes without its colours.
fn plain(text: &str) -> usize {
    let mut parts = text.split('\x1b');
    let first = parts.next().map_or(0, |t| t.chars().count());
    let rest = parts.filter_map(|p| p.split_once('m'));
    first + rest.map(|(_, t)| t.chars().count()).sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::super::defaults::tests::Test;
    use super::super::patches::patch_of;
    use super::*;
    use crate::audio::Levels;
    use crate::input::KeyModifiers;

    fn rack() -> Rack {
        let mut r = Rack::fixed();
        r.apply(&patch_of("cube")).unwrap();
        r
    }

    /// Keys as they come while Settings are open.
    fn press(r: &mut Rack, keys: &str) {
        for key in keys.chars() {
            let (code, control) = match key {
                '↓' => (KeyCode::Down, false),
                '↑' => (KeyCode::Up, false),
                '←' => (KeyCode::Left, false),
                '→' => (KeyCode::Right, false),
                '»' => (KeyCode::Right, true),
                '\t' => (KeyCode::Tab, false),
                '\n' => (KeyCode::Enter, false),
                c => (KeyCode::Char(c), false),
            };
            let key = KeyEvent::new(
                code,
                KeyModifiers {
                    control,
                    ..KeyModifiers::NONE
                },
            );
            let taken = code != KeyCode::Char(' ') && r.play(key);
            assert!(taken || r.settings_key(key), "{key:?}");
        }
    }

    fn go_to(r: &mut Rack, name: Name) {
        let clocks = matches!(name, Name::Bar | Name::Wave | Name::Slow);
        r.panel.open(if clocks { Page::Clocks } else { Page::Main });
        r.panel.select(Item::Setting(name));
    }

    /// The lines on the screen, without colours.
    fn lines(r: &Rack, rows: u16) -> Vec<String> {
        let strip = |line: &String| {
            let mut parts = line.split('\x1b');
            let first = parts.next().unwrap_or_default().to_owned();
            first
                + &parts
                    .map(|p| p.split_once('m').unwrap().1)
                    .collect::<String>()
        };
        r.draw_settings(rows).iter().map(strip).collect()
    }

    /// Where a text is: the column, and the line.
    fn find(r: &Rack, text: &str) -> (i32, u16) {
        let lines = lines(r, 40);
        let found = lines.iter().enumerate().find_map(|(y, line)| {
            let (before, _) = line.split_once(text)?;
            Some((before.chars().count() as i32, y as u16))
        });
        found.unwrap_or_else(|| panic!("no {text} in {lines:#?}"))
    }

    fn mouse(r: &mut Rack, mouse: Mouse, (x, y): (i32, u16)) {
        r.settings_mouse(mouse, x, y, 40);
    }

    const LEFT: Mouse = Mouse::Down(MouseButton::Left);
    const RIGHT: Mouse = Mouse::Down(MouseButton::Right);

    #[test]
    fn every_line_is_exactly_as_wide_as_the_sidebar() {
        let mut r = rack();
        r.config[Name::BeatThreshold].default = 0.3; // as if it was yours
        for (kitty, page) in [
            (true, Page::Main),
            (false, Page::Main),
            (true, Page::Clocks),
        ] {
            r.set_kitty(kitty);
            r.panel.open(page);
            let all = r.panel.groups().into_iter().flat_map(|g| g.items);
            for item in all.collect::<Vec<_>>() {
                r.panel.select(item);
                for rows in [1, 2, 3, 6, 9, 14, 23, 60] {
                    for offers in [false, true] {
                        r.panel.offers_mic = offers;
                        let lines = lines(&r, rows);
                        assert_eq!(lines.len(), rows as usize);
                        for line in &lines {
                            assert_eq!(line.chars().count(), W, "{line:?}");
                        }
                        // The selected one can always be seen.
                        let marked = lines.iter().filter(|l| l.starts_with(" >")).count();
                        assert_eq!(marked, usize::from(rows > 1), "{item:?} {rows}");
                    }
                }
            }
        }
    }

    #[test]
    fn short_windows_keep_the_heading_in_view() {
        let mut r = rack();
        for _ in 0..50 {
            press(&mut r, "↓");
            let lines = lines(&r, 12);
            let at = lines.iter().position(|l| l.starts_with(" >")).unwrap();
            let above = lines[1..at].iter().any(|l| l.starts_with(" ──"));
            assert!(above, "{lines:#?}");
        }
    }

    #[test]
    fn every_setting_says_what_it_does() {
        let mut r = rack();
        for name in Name::ALL.into_iter().filter(|n| *n != Name::Amount) {
            r.set_kitty(name != Name::FpsBlocks);
            go_to(&mut r, name);
            assert_eq!(r.panel.selected().0, Item::Setting(name));
            let text = &r.about_setting(Item::Setting(name))[0].1;
            // With a space before it.
            assert!((1..W).contains(&text.chars().count()), "{name:?}: {text}");
        }
    }

    #[test]
    fn arrows_go_through_all_of_them() {
        let mut r = rack();
        let begin = r.panel.main;
        let count = |r: &Rack| {
            r.panel
                .groups()
                .iter()
                .map(|g| g.items.len())
                .sum::<usize>()
        };
        for _ in 0..count(&r) {
            press(&mut r, "↓");
        }
        assert_eq!(r.panel.main, begin);
        press(&mut r, "↑");
        assert_eq!(r.panel.main, Item::Page(Page::Clocks));
        press(&mut r, "\t\t");
        assert_eq!(r.panel.main, Item::Setting(Name::Auto));
        r.settings_key(KeyCode::BackTab.into());
        assert_eq!(r.panel.main, begin);
        // One that only makes sense in another terminal isn't there.
        go_to(&mut r, Name::LongestSide);
        r.set_kitty(false);
        assert_eq!(r.panel.selected().0, begin);
        assert!(!lines(&r, 40).iter().any(|l| l.contains("Longest side")));
    }

    #[test]
    fn keys_change_what_is_selected() {
        let mut r = rack();
        go_to(&mut r, Name::PatchFade);
        press(&mut r, "→");
        assert_eq!(r.patch_fade(), 3.25);
        press(&mut r, "»");
        assert_eq!(r.patch_fade(), 4.5);
        press(&mut r, "r");
        assert!(r.patch_fade() == 3.0 && r.message == "reset Changes; u undoes it");
        press(&mut r, "u");
        assert!(r.patch_fade() == 4.5 && r.message == "Patch fade: 4.50 again; 0 more");
        press(&mut r, "U");
        assert_eq!(r.patch_fade(), 3.0);
        // Space is for the whole trigger, and never for a component here.
        let patch = r.to_text();
        go_to(&mut r, Name::HitRest);
        press(&mut r, " ");
        assert!(!r.config.is_on(Name::HitOn));
        go_to(&mut r, Name::Auto);
        press(&mut r, " ");
        assert_eq!(r.auto_status(), "auto off");
        press(&mut r, "A→");
        assert_eq!(r.auto_status(), "auto on");
        go_to(&mut r, Name::Hold);
        press(&mut r, " ");
        assert!(r.config[Name::Hold].value == 5.0 && r.to_text() == patch);
        go_to(&mut r, Name::DropDoes);
        press(&mut r, "→→→→→→");
        assert_eq!(r.config[Name::DropDoes].value, 4.0);
    }

    #[test]
    fn zero_takes_turns_here_too() {
        let mut r = rack();
        go_to(&mut r, Name::PatchFade);
        r.config[Name::PatchFade].default = 2.0; // as if it was yours
        for (key, value) in [("0", 2.0), ("0", 3.0), ("0", 2.0)] {
            press(&mut r, key);
            assert_eq!(r.patch_fade(), value);
        }
        press(&mut r, "u0→0");
        assert!(r.patch_fade() == 2.0 && r.message.contains("your default"));
    }

    #[test]
    fn nothing_in_passing_switches_the_microphone_on() {
        let mut r = rack();
        let quiet = |r: &Rack| r.config.input() != Source::Mic;
        for _ in 0..9 {
            press(&mut r, "→");
            assert!(quiet(&r));
        }
        press(&mut r, "←»»");
        let word = find(&r, "system");
        (0..9).for_each(|_| mouse(&mut r, Mouse::ScrollUp, word));
        press(&mut r, "\n");
        assert!(quiet(&r) && r.config.input() == Source::Demo);
        // Not even if it is your default, or was on before.
        r.config[Name::Input].default = mic();
        for key in ["0", "0", "r", "0", "u", "u", "U"] {
            press(&mut r, key);
            assert!(quiet(&r), "{key}");
        }
        mouse(&mut r, RIGHT, word);
        assert!(quiet(&r) && r.message == NO_MIC);
        // Another key in between, and it isn't offered any more.
        press(&mut r, "→↓↑\n");
        assert!(quiet(&r));
        press(&mut r, "→");
        find(&r, "‹demo› mic? ");
        press(&mut r, "\n");
        assert!(!quiet(&r));
        press(&mut r, "←");
        assert_eq!(r.config.input(), Source::Demo);
    }

    #[test]
    fn a_click_or_its_key_switches_the_microphone_on() {
        let mut r = rack();
        for (word, source) in [
            ("mic", Source::Mic),
            ("demo", Source::Demo),
            ("system", Source::System),
        ] {
            let at = find(&r, word);
            mouse(&mut r, LEFT, at);
            assert_eq!(r.config.input(), source);
        }
        let at = find(&r, "Input");
        mouse(&mut r, LEFT, at);
        assert_eq!(r.config.input(), Source::System);
        r.switch_input();
        assert_eq!(r.config.input(), Source::Mic);
        r.switch_input();
        assert_eq!(r.config.input(), Source::System);
    }

    #[test]
    fn keeping_the_microphone_on_takes_two_presses() {
        for key in ["D", "R"] {
            let mut t = Test::new(&format!("mic-{key}"));
            let file = |t: &Test| t.read("settings.toml");
            t.0.set_input(Source::Mic);
            press(&mut t.0, key);
            assert!(file(&t).is_none() && t.says().contains("at every start"));
            press(&mut t.0, "↓↑");
            press(&mut t.0, key);
            assert!(file(&t).is_none());
            press(&mut t.0, key);
            assert_eq!(file(&t).unwrap(), "[sound]\ninput = \"mic\"\n");
        }
    }

    #[test]
    fn a_file_switches_the_microphone_on_only_at_the_start() {
        let mut t = Test::new("mic-file");
        t.write("settings.toml", "sound.input = \"mic\"");
        assert_eq!(t.0.config.input(), Source::Mic);
        let mut t = Test::new("mic-edit");
        t.0.checked = Some(std::time::Instant::now());
        t.write("settings.toml", "sound.input = \"demo\"");
        assert_eq!(t.0.config.input(), Source::Demo);
        t.write("settings.toml", "sound.input = \"mic\"");
        assert_eq!(t.0.config.input(), Source::Demo);
        // Nor does any other edit, later on.
        t.write("settings.toml", "sound.input = \"mic\"\nclocks.bar = 3");
        assert_eq!(t.0.config.input(), Source::Demo);
    }

    #[test]
    fn what_you_keep_is_written_down() {
        let mut t = Test::new("settings");
        go_to(&mut t.0, Name::PatchFade);
        press(&mut t.0, "→D");
        assert_eq!(t.says(), "Patch fade: default now 3.25, was 3.00");
        go_to(&mut t.0, Name::HitDoes);
        press(&mut t.0, "→ R");
        assert_eq!(t.says(), "Hit: 2 new defaults");
        let text = t.read("settings.toml").unwrap();
        let want = "[change]\npatch_fade = 3.25\n\n[triggers.hit]\non = false\ndoes = \"swap\"\n";
        assert_eq!(text, want);
        assert!(lines(&t.0, 40)[0].ends_with("3 of your own "));
        press(&mut t.0, "00");
        assert_eq!(t.says(), "Hit does: mutate, as it ships. D keeps that");
        press(&mut t.0, "u");
        assert_eq!(t.0.config[Name::HitDoes].value, 2.0);
        assert!(t.0.mistakes().is_empty());
        // What you have moved stays, and the rest goes along.
        press(&mut t.0, "↓→");
        let text = "triggers.hit.rest = 30\nchange = { patch_fade = 1, auto = false }\n\
                    connect.first = 0.3\nevery_component.amount = 0.8\n";
        t.write("settings.toml", text);
        assert!(t.0.config.is_on(Name::HitOn) && t.0.config[Name::HitRest].value == 11.0);
        assert_eq!(t.0.patch_fade(), 1.0);
        assert!(t.0.auto_status() == "auto off" && t.0.config.connect.first == 0.3);
        assert_eq!(t.cube()[0].param.value, 0.8);
        // The file of a component goes before that.
        t.write("components/cube.toml", "sliders.amount = 0.5");
        assert_eq!(t.cube()[0].param.value, 0.5);
        // One that makes no sense changes nothing, and is mentioned until it does.
        t.write("settings.toml", "[change\n");
        assert_eq!(t.0.patch_fade(), 1.0);
        t.0.report_mistakes();
        let shown = lines(&t.0, 40).concat();
        assert_eq!(shown.matches("your settings.toml line 1:").count(), 1);
        t.write("settings.toml", "clocks.bar = 3");
        t.0.report_mistakes();
        assert!(!lines(&t.0, 40).concat().contains("settings.toml"));
    }

    #[test]
    fn forgetting_one_goes_back_to_what_ships() {
        let mut t = Test::new("forget");
        go_to(&mut t.0, Name::Sensitivity);
        press(&mut t.0, "→D");
        let text = t.read("settings.toml").unwrap();
        assert_eq!(text, "[sound]\nsensitivity = 1.25\n");
        press(&mut t.0, "00D");
        assert_eq!(t.says(), "Sensitivity: default as it ships again, 1.00");
        assert!(t.read("settings.toml").is_none());
    }

    #[test]
    fn the_mouse_changes_what_it_is_on() {
        let mut r = rack();
        let (_, row) = find(&r, "Patch fade");
        let start = r.panel.columns().1 as i32;
        mouse(&mut r, LEFT, (start, row));
        assert_eq!(r.patch_fade(), 0.0);
        // Triggers go on in the meantime.
        assert!(r.panel.dragging.is_some() && r.auto_status() == "auto on");
        mouse(&mut r, Mouse::Drag, (start + 99, 0));
        assert_eq!(r.patch_fade(), 8.0);
        mouse(&mut r, Mouse::Up, (start, row));
        mouse(&mut r, Mouse::Drag, (start, row));
        mouse(&mut r, Mouse::ScrollDown, (start, row));
        assert_eq!(r.patch_fade(), 7.75);
        mouse(&mut r, RIGHT, (start, row));
        assert_eq!(r.patch_fade(), 3.0);
        // A name only selects. A click on the value goes to the next.
        let (_, row) = find(&r, "Auto");
        mouse(&mut r, LEFT, (4, row));
        assert!(r.panel.main == Item::Setting(Name::Auto) && r.auto_status() == "auto on");
        mouse(&mut r, LEFT, (start, row));
        assert_eq!(r.auto_status(), "auto off");
        let does = find(&r, "mutate");
        for next in [2.0, 3.0, 4.0, 0.0] {
            mouse(&mut r, LEFT, does);
            assert_eq!(r.config[Name::HitDoes].value, next);
        }
        let at = find(&r, "Clocks");
        mouse(&mut r, LEFT, at);
        assert_eq!(r.panel.page, Page::Clocks);
        mouse(&mut r, LEFT, (3, 0));
        assert_eq!(r.panel.page, Page::Main);
    }

    #[test]
    fn the_page_for_the_clocks_shows_them_move() {
        let mut r = rack();
        r.panel.select(Item::Page(Page::Clocks));
        press(&mut r, "D");
        assert!(r.panel.page == Page::Main);
        press(&mut r, "\n");
        let full = |r: &Rack, name: &str| {
            let lines = lines(r, 20);
            let line = lines.iter().find(|l| l.contains(name)).unwrap();
            line.chars()
                .skip(W - 1 - METER)
                .filter(|c| *c == '━')
                .count()
        };
        for (time, wave) in [(0.0, 0), (4.0, METER), (8.0, 0)] {
            let bpm = Some(124.4);
            let levels = Levels {
                pulse: 0.5,
                bpm,
                ..Levels::default()
            };
            r.update(&levels, time, 0.0);
            assert_eq!((full(&r, "Wave"), full(&r, "Pulse")), (wave, METER / 2));
        }
        find(&r, "124 bpm");
        // There is nothing to set for the pulse.
        press(&mut r, "↓↓↓→");
        assert_eq!(r.config[Name::Bar].value, 5.0);
        assert!(r.leave_page() && !r.leave_page());
        find(&r, "bar 5, wave 8, slow 30");
    }

    #[test]
    fn triggers_have_the_same_symbols_as_on_the_timeline() {
        let mut r = rack();
        for (mark, (name, hears)) in MARKS.iter().zip(TRIGGERS) {
            find(&r, &format!("── {} {name}: {hears}", mark.symbol));
        }
        r.auto_changes_to("orb");
        let (_, row) = find(&r, "▲ Hit");
        assert!(lines(&r, 40)[row as usize].ends_with("● "));
        let (_, row) = find(&r, "■ Beat");
        assert!(lines(&r, 40)[row as usize].ends_with("○ "));
    }

    #[test]
    fn long_messages_are_wrapped() {
        assert_eq!(wrap("one two three", 7, 3), ["one two", "three"]);
        assert_eq!(wrap("one two three four", 7, 2), ["one two", "three…"]);
    }
}
