//! Which components are in the rack, and in what order they are listed: `h`, and the
//! Components page of Settings. Unlike other settings these go to your file at once,
//! as there is little use in hiding something only for now.

use super::options::mark;
use super::sidebar::{BASE, DIM, HALF, PLAIN, SWITCH, TEAL, kind};
use super::{Rack, across, along};
use crate::input::{KeyCode, Mouse, MouseButton};
use crate::yours::Mine;

pub const KEYS: &str = "↑↓ ←→  space show/hide  [ ] move  r as shipped";
/// The names of the lists in the file, in the order of `Settings::listed`.
const LISTS: [&str; 2] = ["sources", "operators"];

/// What the page shows, and what you are doing on it.
#[derive(Default)]
pub struct Listing {
    /// All sources and all operators as they are on the page. What you hide stays in
    /// its place until you come back, so that the rest doesn't move about.
    names: [Vec<String>; 2],
    selected: String,
    /// Whether the next `r` throws your own lists away.
    sure: bool,
}

impl Listing {
    /// For when the page opens.
    pub fn begin(&mut self) {
        self.names = Default::default();
        self.sure = false;
    }

    /// Another key than the one that was asked for.
    pub fn forget(&mut self, key: KeyCode) {
        self.sure &= key == KeyCode::Char('r');
    }
}

fn quoted(names: &[String]) -> String {
    let lines = names.iter().map(|n| format!("    {n:?},\n"));
    match names.is_empty() {
        true => "[]".into(),
        false => format!("[\n{}]", lines.collect::<String>()),
    }
}

impl Rack {
    /// Every component in the order of the page: sources, then operators. What is
    /// hidden comes last, if it was so already when the page opened.
    pub(super) fn listing(&self) -> [Vec<usize>; 2] {
        [true, false].map(|is_source| {
            let shown = self.choices(is_source);
            let all = 0..self.components.len();
            let all = all.filter(|i| self.components[*i].is_source == is_source);
            let mut hidden: Vec<usize> = all.filter(|i| !shown.contains(i)).collect();
            hidden.sort_by_key(|i| self.components[*i].title.to_lowercase());
            let names = self.panel.listing.names[usize::from(!is_source)].iter();
            let find = |n: &String| self.components.iter().position(|c| c.name == *n);
            let before: Vec<usize> = names.filter_map(find).collect();
            // Your file may say something else since.
            let same = before.iter().filter(|i| !hidden.contains(i)).eq(&shown)
                && before.len() == shown.len() + hidden.len();
            match same {
                true => before,
                false => [shown, hidden].concat(),
            }
        })
    }

    pub(super) fn selected_component(&self) -> Option<usize> {
        let all = self.listing().concat();
        let selected = &self.panel.listing.selected;
        let here = all.iter().find(|i| self.components[**i].name == *selected);
        here.or(all.first()).copied()
    }

    fn select_component(&mut self, i: usize) {
        self.panel.listing.selected = self.components[i].name.clone();
    }

    /// How many are on the lists, of how many there are.
    pub(super) fn count_listed(&self) -> String {
        let shown = self.choices(true).len() + self.choices(false).len();
        format!("{shown} of {} shown", self.components.len())
    }

    /// How many of the two lists are your own.
    pub(super) fn own_lists(&self) -> usize {
        let (now, shipped) = (&self.config.listed, &self.config.shipped_lists);
        now.iter().zip(shipped).filter(|(a, b)| a != b).count()
    }

    /// Puts these lists in your file, which the rack then follows. One that is as it
    /// ships goes from there, to follow that again.
    fn keep_lists(&mut self, lists: [Vec<String>; 2]) -> Result<(), String> {
        let mut mine = Vec::new();
        for (i, list) in lists.into_iter().enumerate() {
            if list != self.config.listed[i] {
                let differs = list != self.config.shipped_lists[i];
                mine.push(Mine {
                    path: vec!["rack".into(), LISTS[i].into()],
                    value: differs.then(|| quoted(&list)),
                    follows: None,
                });
            }
        }
        match mine.is_empty() {
            true => Ok(()),
            false => self.write_settings(&mine),
        }
    }

    /// Takes a component off its list, and out of the rack. If it plays, it fades out.
    fn hide(&mut self, i: usize) -> Result<(), String> {
        let c = &self.components[i];
        let (name, is_source) = (c.name.clone(), c.is_source);
        let mut lists = self.config.listed.clone();
        lists[usize::from(!is_source)].retain(|n| *n != name);
        let (kind, row) = self.row();
        let was_here = self.here() == Some(name.as_str());
        self.keep_lists(lists)?;
        let gone = |s: &&mut super::Slot| s.component == name;
        for slot in self.slots.iter_mut().filter(gone) {
            (slot.on, slot.guest, slot.locked) = (false, false, false);
        }
        if was_here {
            self.select_row(kind, row);
        }
        Ok(())
    }

    /// `h`: hides the selected component.
    pub(super) fn hide_selected(&mut self) {
        let here = self.here().map(str::to_owned);
        let find = |name: &String| self.components.iter().position(|c| c.name == *name);
        let Some(i) = here.as_ref().and_then(find) else {
            self.message = "nothing is selected".into();
            return;
        };
        let title = self.components[i].title.clone();
        self.message = match self.hide(i) {
            Ok(()) => format!("hid {title}; o, Components brings it back"),
            Err(e) => e,
        };
    }

    /// Shows or hides a component, on the page.
    fn switch_listed(&mut self, i: usize) {
        let (is_source, name) = (self.components[i].is_source, &self.components[i].name);
        let title = self.components[i].title.clone();
        let side = usize::from(!is_source);
        let mut listing = self.listing();
        let was_shown = self.config.lists(name, is_source);
        let result = if was_shown {
            self.hide(i)
        } else {
            let shown = self.choices(is_source);
            let column = &mut listing[side];
            let at = column.iter().position(|j| *j == i).unwrap_or(0);
            if !column[at..].iter().any(|j| shown.contains(j)) {
                // It is among the hidden ones at the end, so it goes where the
                // alphabet has it.
                column.remove(at);
                let title = |j: &usize| self.components[*j].title.to_lowercase();
                let later = |j: &usize| shown.contains(j) && title(j) > title(&i);
                let last = column.iter().rposition(|j| shown.contains(j));
                let end = last.map_or(0, |l| l + 1);
                let to = column.iter().position(later).unwrap_or(end);
                column.insert(to, i);
            }
            let now = column.iter().filter(|j| **j == i || shown.contains(j));
            let now = now.map(|j| self.components[*j].name.clone()).collect();
            let mut lists = self.config.listed.clone();
            lists[side] = now;
            self.keep_lists(lists)
        };
        self.message = match result {
            Ok(()) => {
                self.keep_places(&listing);
                format!("{title}: {}", if was_shown { "hidden" } else { "shown" })
            }
            Err(e) => e,
        };
    }

    fn keep_places(&mut self, listing: &[Vec<usize>; 2]) {
        let name = |i: &usize| self.components[*i].name.clone();
        let names = [0, 1].map(|side| listing[side].iter().map(name).collect());
        self.panel.listing.names = names;
    }

    /// Moves a component up or down its list.
    fn move_listed(&mut self, i: usize, down: bool) {
        let (is_source, title) = (self.components[i].is_source, &self.components[i].title);
        let side = usize::from(!is_source);
        let shown = self.choices(is_source);
        let Some(at) = shown.iter().position(|j| *j == i) else {
            self.message = format!("{title} is hidden; space shows it");
            return;
        };
        let to = if down { at + 1 } else { at.wrapping_sub(1) };
        let Some(other) = shown.get(to) else {
            let end = if down { "last" } else { "first" };
            self.message = format!("{title} is the {end} one");
            return;
        };
        let mut listing = self.listing();
        let place = |j: usize| listing[side].iter().position(|k| *k == j);
        if let (Some(a), Some(b)) = (place(i), place(*other)) {
            listing[side].swap(a, b);
        }
        let now = listing[side].iter().filter(|j| shown.contains(j));
        let now = now.map(|j| self.components[*j].name.clone()).collect();
        let mut lists = self.config.listed.clone();
        lists[side] = now;
        match self.keep_lists(lists) {
            Ok(()) => self.keep_places(&listing),
            Err(e) => self.message = e,
        }
    }

    /// Goes back to the lists that ship. It asks first, as yours are gone then.
    fn reset_lists(&mut self) {
        if self.own_lists() == 0 {
            self.message = "these are the lists that ship".into();
        } else if !std::mem::replace(&mut self.panel.listing.sure, true) {
            self.message = "r again: your own lists go".into();
        } else {
            self.panel.listing.begin();
            let result = self.keep_lists(self.config.shipped_lists.clone());
            self.message = result.err().unwrap_or("as they ship again".into());
        }
    }

    pub(super) fn components_key(&mut self, code: KeyCode) -> bool {
        let Some(at) = self.selected_component() else {
            return false;
        };
        let columns = self.listing();
        let is_source = self.components[at].is_source;
        let go = match code {
            KeyCode::Up | KeyCode::Down => {
                let column = &columns[usize::from(!is_source)];
                along(column, at, code == KeyCode::Down)
            }
            KeyCode::Left if is_source => None,
            KeyCode::Right if !is_source => None,
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => across(columns, at),
            KeyCode::Char(' ') | KeyCode::Enter => {
                self.select_component(at);
                self.switch_listed(at);
                None
            }
            KeyCode::Char('[' | ']') => {
                self.select_component(at);
                self.move_listed(at, code == KeyCode::Char(']'));
                None
            }
            KeyCode::Char('r') => {
                self.reset_lists();
                None
            }
            KeyCode::Char('0' | 'D' | 'R') | KeyCode::Backspace => {
                self.message = "these are kept at once; r: as they ship".into();
                None
            }
            _ => return false,
        };
        if let Some(next) = go {
            self.select_component(next);
        }
        true
    }

    /// The mouse on a line with these two. `x` is relative to the sidebar.
    pub(super) fn components_mouse(&mut self, mouse: Mouse, x: usize, two: [Option<usize>; 2]) {
        let hit = two.get(x / HALF).copied().flatten();
        match (mouse, hit) {
            (Mouse::Down(MouseButton::Left), Some(i)) => {
                self.select_component(i);
                if x % HALF < 2 + SWITCH as usize {
                    self.switch_listed(i);
                }
            }
            (Mouse::ScrollUp, _) => _ = self.components_key(KeyCode::Up),
            (Mouse::ScrollDown, _) => _ = self.components_key(KeyCode::Down),
            _ => {}
        }
    }

    /// The names of the two columns.
    pub(super) fn draw_kinds(&self) -> String {
        let here = self.selected_component();
        let source = here.is_none_or(|i| self.components[i].is_source);
        kind("Sources", source, HALF) + &kind("Operators", !source, HALF)
    }

    pub(super) fn draw_component(&self, i: usize, chosen: bool) -> String {
        let c = &self.components[i];
        let (mark, style) = mark(chosen);
        let (light, name) = match self.config.lists(&c.name, c.is_source) {
            true => (format!("{TEAL}●"), PLAIN),
            false => (format!("{DIM}○"), DIM),
        };
        let name = if style.is_empty() { name } else { style };
        let w = HALF - 5;
        format!("{style} {mark} {light}{name} {:<w$.w$}{BASE}", c.title)
    }
}

#[cfg(test)]
mod tests {
    use super::super::defaults::tests::Test;
    use super::super::evolve::Step;
    use super::super::options::Page;
    use super::super::patches::patch_of;
    use super::super::{BUILT_IN, MAX_SLOTS, Slot, Wish};
    use super::*;
    use crate::render::Renderer;
    use crate::settings::Settings;

    const FILE: &str = "settings.toml";

    /// Opens the page with this component selected.
    fn open(r: &mut Rack, name: &str) {
        r.panel.open(Page::Components);
        select(r, name);
    }

    fn select(r: &mut Rack, name: &str) {
        r.panel.listing.selected = name.into();
    }

    fn press(r: &mut Rack, keys: &str) {
        for key in keys.chars() {
            let code = match key {
                '↓' => KeyCode::Down,
                '↑' => KeyCode::Up,
                '←' => KeyCode::Left,
                '→' => KeyCode::Right,
                c => KeyCode::Char(c),
            };
            assert!(r.settings_key(code.into()), "{key}");
        }
    }

    fn hide(r: &mut Rack, name: &str) {
        let at = r.components.iter().position(|c| c.name == name);
        r.hide(at.unwrap()).unwrap();
    }

    fn names(r: &Rack, all: &[usize]) -> Vec<String> {
        all.iter().map(|i| r.components[*i].name.clone()).collect()
    }

    /// What is in the two columns of the rack.
    fn rack(r: &Rack) -> Vec<&str> {
        let all = [r.column(true), r.column(false)].concat();
        let name = |i: usize| r.slots[i].component.as_str();
        all.into_iter().map(name).collect()
    }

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

    #[test]
    fn what_ships_has_its_place() {
        let r = Rack::new();
        assert!(r.mistakes().is_empty(), "{:?}", r.mistakes());
        assert!(r.components.iter().all(|c| c.layer.is_finite()));
        // Backdrops and solid things go first, or they would hide the others.
        let order = Rack::fixed().in_order();
        let want = "starfield matrix terrain orb hexagons cube glyphs waveform equaliser shockwave seraph tesseract lasers jellyfish omen murmuration city tile glitch slitscan kaleidoscope elsewhere shaft twist hologram trails colour edges relief flood polar mosaic";
        assert_eq!(order.join(" "), want);
    }

    #[test]
    fn every_line_is_as_wide_as_the_sidebar() {
        let mut t = Test::new("lists-width");
        let r = &mut t.0;
        open(r, "city");
        hide(r, "omen");
        for name in ["city", "waveform", "omen", "colour", "trails"] {
            select(r, name);
            for rows in [1, 2, 3, 5, 9, 14, 23, 60] {
                let lines = lines(r, rows);
                assert_eq!(lines.len(), rows as usize);
                let wide = |l: &String| l.chars().count() == 2 * HALF;
                assert!(lines.iter().all(wide), "{lines:#?}");
                let marked = lines.iter().filter(|l| l.contains(" > ")).count();
                assert_eq!(marked, usize::from(rows > 2), "{name} {rows}");
                // A bar says that there is more.
                let bar = lines.iter().filter(|l| l.ends_with(['┃', '│'])).count();
                let some = (5..20).contains(&rows);
                assert_eq!(bar > 0, some, "{rows}: {lines:#?}");
            }
        }
        assert!(KEYS.chars().count() < 2 * HALF);
        // Every message about a component fits too.
        for c in &r.components {
            let text = format!("hid {}; o, Components brings it back", c.title);
            assert!(text.chars().count() < 2 * HALF, "{text}");
        }
    }

    #[test]
    fn the_page_shows_hides_and_moves() {
        let mut t = Test::new("lists-page");
        let r = &mut t.0;
        open(r, "cube");
        press(r, "→");
        assert_eq!(r.panel.listing.selected, "edges"); // beside it
        press(r, "→←↓");
        assert_eq!(r.panel.listing.selected, "equaliser");
        // What you hide stays where it is for now.
        let before = r.listing();
        press(r, " ");
        assert!(r.message == "Equaliser: hidden" && r.listing() == before);
        assert!(!rack(r).contains(&"equaliser"));
        assert!(lines(r, 40)[0].contains("31 of 32 shown"));
        let text = t.read(FILE).unwrap();
        assert!(
            text.starts_with(
                "[rack]\nsources = [\n    \"city\",\n    \"cube\",\n    \"glyphs\",\n"
            )
        );
        assert!(!text.contains("operators"));
        // Once it is as it ships again, your file has nothing to say.
        let r = &mut t.0;
        press(r, " ");
        assert!(r.own_lists() == 0 && r.listing() == before);
        assert!(rack(r).contains(&"equaliser"));
        assert_eq!(t.read(FILE), None);

        // The next time, it is at the end, and comes back by the alphabet.
        let r = &mut t.0;
        press(r, " ");
        open(r, "equaliser");
        assert_eq!(names(r, &r.listing()[0]).last().unwrap(), "equaliser");
        press(r, "[");
        assert!(r.message.contains("space shows it"));
        press(r, " ");
        assert_eq!(r.listing(), before);

        press(r, "[[[");
        assert_eq!(r.message, "Equaliser is the first one");
        let shown = names(r, &r.choices(true));
        assert_eq!(shown[..3], ["equaliser", "city", "cube"]);
        assert_eq!(rack(r)[..3], ["equaliser", "city", "cube"]);
        press(r, "]");
        assert_eq!(names(r, &r.choices(true))[..2], ["city", "equaliser"]);
        // That is only the order of the list.
        assert_eq!(r.in_order(), Rack::fixed().in_order());

        // Going back to what ships asks first.
        press(r, "r");
        assert_eq!(r.own_lists(), 1);
        press(r, "↓r");
        assert_eq!(r.own_lists(), 1);
        press(r, "r");
        assert!(r.own_lists() == 0 && r.listing() == before);
        assert_eq!(t.read(FILE), None);
    }

    #[test]
    fn a_click_on_the_light_shows_or_hides() {
        let mut t = Test::new("lists-click");
        let r = &mut t.0;
        open(r, "city");
        let left = Mouse::Down(MouseButton::Left);
        let row = lines(r, 40)
            .iter()
            .position(|l| l.contains("Cube"))
            .unwrap() as u16;
        r.settings_mouse(left, 9, row, 40);
        assert!(r.panel.listing.selected == "cube" && r.own_lists() == 0);
        r.settings_mouse(left, 3, row, 40);
        assert!(!r.config.lists("cube", true));
        r.settings_mouse(left, HALF as i32 + 3, row, 40);
        assert!(!r.config.lists("edges", false) && r.own_lists() == 2);
        r.settings_mouse(Mouse::ScrollDown, 9, row, 40);
        assert_eq!(r.panel.listing.selected, "elsewhere");
        r.settings_mouse(left, 9, 0, 40);
        assert!(!r.leave_page());
    }

    #[test]
    fn h_takes_it_out_and_surprises_leave_it_alone() {
        let mut t = Test::new("lists-h");
        let r = &mut t.0;
        let works = |c: &mut super::super::Component| c.working = Some(String::new());
        r.components.iter_mut().for_each(works);
        r.lock(r.selected);
        assert!(r.key(KeyCode::Char('h').into()));
        assert_eq!(r.message, "hid Cube; o, Components brings it back");
        let here = r.here().unwrap().to_owned();
        assert_eq!(here, "equaliser"); // the one that takes its place
        let cube = |r: &Rack| r.slots.iter().find(|s| s.component == "cube").cloned();
        assert!(cube(r).is_some_and(|s| !s.on && !s.locked && s.fade == 0.0));
        assert!(!rack(r).contains(&"cube") && !r.in_order().contains(&"cube".into()));
        for name in ["twist", "tile", "orb"] {
            hide(r, name);
        }
        let hidden = ["cube", "twist", "tile", "orb"];
        let plays = |slots: &[Slot]| {
            let mut on = slots.iter().filter(|s| s.on);
            on.any(|s| hidden.contains(&s.component.as_str()))
        };
        for _ in 0..200 {
            let slots = r.surprise();
            assert!(!plays(&slots));
            r.slots = slots;
            for wish in [Wish::Mutate, Wish::Swap, Wish::Tweak] {
                assert!(r.mutate(wish).is_none_or(|(slots, _)| !plays(&slots)));
            }
        }
        let choices = [r.choices(true), r.choices(false)].concat();
        assert!(
            !names(r, &choices)
                .iter()
                .any(|n| hidden.contains(&n.as_str()))
        );
    }

    #[test]
    fn patches_play_what_is_hidden() {
        let mut t = Test::new("lists-patch");
        let r = &mut t.0;
        for name in ["orb", "twist", "tile"] {
            hide(r, name);
        }
        r.change_to_text(&patch_of("orb, twist, tile size=3 out"), None)
            .unwrap();
        let text = r.to_text();
        assert!(rack(r).contains(&"orb") && !rack(r).contains(&"tile"));
        assert!(text.contains("tile") && text.contains("size = 3"));
        assert!(!r.is_changed());
        // What you take out can be brought in again, until the patch changes.
        r.go_to(r.slots.iter().position(|s| s.component == "orb"));
        r.toggle(r.selected);
        assert!(rack(r).contains(&"orb"));
        assert_eq!(rack(r).iter().position(|n| *n == "orb"), Some(16)); // at the end
        r.change_to_text(&patch_of("cube"), None).unwrap();
        assert!(!rack(r).contains(&"orb") && !rack(r).contains(&"twist"));
        r.go_back();
        assert!(!rack(r).contains(&"orb") && rack(r).contains(&"twist"));
        // `h` takes such a guest out as well.
        r.go_to(r.slots.iter().position(|s| s.component == "twist"));
        r.hide_selected();
        assert!(!rack(r).contains(&"twist") && r.own_lists() == 2);
    }

    #[test]
    fn the_rack_follows_your_file() {
        let mut t = Test::new("lists-file");
        t.0.change_to_text(&patch_of("cube, orb"), None).unwrap();
        t.write(
            FILE,
            "rack.sources = [\"orb\", \"cub\", \"tile\", \"city\", \"orb\"]",
        );
        // The cube plays, so it stays for now.
        assert_eq!(rack(&t.0)[..3], ["orb", "city", "cube"]);
        let mistakes = t.0.mistakes();
        let start = "your settings.toml rack.sources: ";
        let want = ["no component is called cub", "tile is an operator"];
        assert_eq!(mistakes, want.map(|m| format!("{start}{m}")));
        // What is new joins it, also where undo goes back to.
        t.write(FILE, "rack.sources = [\"orb\", \"lasers\"]");
        assert_eq!(rack(&t.0)[..3], ["orb", "lasers", "cube"]);
        assert!(t.0.undo.iter().any(|s| matches!(s, Step::Patch(_))));
        t.write(FILE, "rack.operators = []");
        t.0.go_back();
        assert_eq!(rack(&t.0).len(), 17);
        // A list has to be one.
        t.write(FILE, "rack.sources = \"orb\"");
        assert!(t.0.mistakes()[0].contains("a list of names"));
    }

    #[test]
    fn nothing_at_all_does_no_harm() {
        let mut t = Test::new("lists-none");
        t.write(FILE, "rack = { sources = [], operators = [] }");
        t.0.hide_selected();
        assert!(rack(&t.0).is_empty() && t.0.here().is_none());
        for code in "ahk[]0rDRcv ".chars().map(KeyCode::Char) {
            t.0.key(code.into());
            t.0.play(code.into());
        }
        for code in [KeyCode::Up, KeyCode::Right, KeyCode::Tab, KeyCode::Delete] {
            t.0.key(code.into());
        }
        t.0.key(KeyCode::Char('a').into());
        assert!(t.0.message.contains("all are hidden"));
        assert!(t.0.draw(20).len() == 20 && !t.0.surprise().iter().any(|s| s.on));
        t.0.start(None).unwrap();
        open(&mut t.0, "cube");
        press(&mut t.0, " ");
        assert_eq!(rack(&t.0), ["cube", "hexagons", "trails"]);
    }

    #[test]
    fn the_starting_rack_leaves_out_what_is_hidden() {
        let mut t = Test::new("lists-start");
        let playing = |r: &mut Rack| {
            r.start(None).unwrap();
            let on = r.slots.iter().filter(|s| s.on);
            on.map(|s| s.component.clone())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(playing(&mut t.0), "hexagons cube trails");
        hide(&mut t.0, "hexagons");
        assert_eq!(playing(&mut t.0), "cube trails");
        hide(&mut t.0, "cube");
        assert_eq!(playing(&mut t.0), "city trails");
    }

    #[test]
    fn only_what_shows_counts_as_full() {
        let mut t = Test::new("lists-full");
        let r = &mut t.0;
        hide(r, "orb");
        r.apply(&(patch_of("orb out").repeat(60) + &patch_of("cube")))
            .unwrap();
        assert!(r.slots.len() > MAX_SLOTS && !r.is_full(&r.slots));
        assert_eq!(rack(r).len(), BUILT_IN.len() - 1);
        r.apply(&patch_of("orb").repeat(60)).unwrap();
        assert!(r.slots.len() == MAX_SLOTS && r.is_full(&r.slots));
    }

    /// Needs a GPU, or a software Vulkan driver.
    #[test]
    fn a_new_component_is_hidden() {
        let mut r = Rack::fixed();
        let (_, source, spec) = BUILT_IN[2];
        let amount = &r.config[crate::settings::Name::Amount];
        let new = super::super::Component::new("new".into(), source.into(), spec.into(), amount);
        r.components.push(new);
        r.compile(&mut Renderer::new(16, 16).unwrap());
        r.starter();
        assert!(!rack(&r).contains(&"new") && r.count_listed() == "32 of 33 shown");
        assert!(r.start(Some("new")).is_ok() || r.fill("new").is_ok());
        assert!(rack(&r).contains(&"new"));
        assert!(Settings::shipped().lists("cube", true));
    }
}
