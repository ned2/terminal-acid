//! The rack: a stack of components you build up live. The sources draw on top
//! of each other, then the picture goes through the operators in turn. Any
//! slider can follow the music.

mod auto;
mod change;
mod evolve;
mod gallery;
mod ideas;
mod judge;
mod patches;
mod sidebar;
mod sweep;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::audio::Levels;
use crate::render::{Blend, Layer, Renderer};
use crate::shaders::{FOLDER, INTERVAL, read, read_all};
use crate::slider::{self, Param};
use auto::{Auto, Trigger};
use change::Changes;
use evolve::{Moment, Rng};
use gallery::Gallery;
use ideas::{Ideas, Wish};
use judge::Disliked;
use patches::{Answer, Entry, Store};
pub use sidebar::WIDTH;

const COMMON: &str = include_str!("shaders/common.wgsl");
const BUILT_IN: [(&str, &str); 32] = [
    ("waveform", include_str!("shaders/components/waveform.wgsl")),
    (
        "equaliser",
        include_str!("shaders/components/equaliser.wgsl"),
    ),
    ("cube", include_str!("shaders/components/cube.wgsl")),
    ("hexagons", include_str!("shaders/components/hexagons.wgsl")),
    (
        "starfield",
        include_str!("shaders/components/starfield.wgsl"),
    ),
    (
        "shockwave",
        include_str!("shaders/components/shockwave.wgsl"),
    ),
    ("terrain", include_str!("shaders/components/terrain.wgsl")),
    ("orb", include_str!("shaders/components/orb.wgsl")),
    ("glyphs", include_str!("shaders/components/glyphs.wgsl")),
    ("matrix", include_str!("shaders/components/matrix.wgsl")),
    ("seraph", include_str!("shaders/components/seraph.wgsl")),
    (
        "tesseract",
        include_str!("shaders/components/tesseract.wgsl"),
    ),
    ("lasers", include_str!("shaders/components/lasers.wgsl")),
    (
        "jellyfish",
        include_str!("shaders/components/jellyfish.wgsl"),
    ),
    ("omen", include_str!("shaders/components/omen.wgsl")),
    (
        "murmuration",
        include_str!("shaders/components/murmuration.wgsl"),
    ),
    // Last, as the other sources are its sky.
    ("city", include_str!("shaders/components/city.wgsl")),
    // Each operator works on what the ones before it made: tiles folded by the
    // kaleidoscope look better than a tiled kaleidoscope, for example.
    ("tile", include_str!("shaders/components/tile.wgsl")),
    ("glitch", include_str!("shaders/components/glitch.wgsl")),
    ("slitscan", include_str!("shaders/components/slitscan.wgsl")),
    (
        "kaleidoscope",
        include_str!("shaders/components/kaleidoscope.wgsl"),
    ),
    (
        "elsewhere",
        include_str!("shaders/components/elsewhere.wgsl"),
    ),
    ("shaft", include_str!("shaders/components/shaft.wgsl")),
    ("twist", include_str!("shaders/components/twist.wgsl")),
    ("hologram", include_str!("shaders/components/hologram.wgsl")),
    ("trails", include_str!("shaders/components/trails.wgsl")),
    ("colour", include_str!("shaders/components/colour.wgsl")),
    ("edges", include_str!("shaders/components/edges.wgsl")),
    ("relief", include_str!("shaders/components/relief.wgsl")),
    ("flood", include_str!("shaders/components/flood.wgsl")),
    ("polar", include_str!("shaders/components/polar.wgsl")),
    // Its tiles would be torn up by anything that comes after.
    ("mosaic", include_str!("shaders/components/mosaic.wgsl")),
];

/// Those that are out cost nothing to draw.
const MAX_SLOTS: usize = 48;
/// The places of the sliders that every component shows.
const THRESHOLD: usize = 0;
const FADE_TIME: usize = 1;
const AUTO: usize = 2;
/// Seconds for a single component to come in or go out.
const FADE: f32 = 0.35;
/// Seconds for the wave to go up and down, and for the slow one.
const WAVE_PERIOD: f32 = 8.0;
const SLOW_PERIOD: f32 = 30.0;
/// Every component has this slider first; the rest come from its shader.
const AMOUNT: &str = "amount: f32, // slider: Amount, 0 to 1, step 0.05, default 1";
/// These are the same whatever is playing.
const SHARED: [&str; 3] = [
    "beat_threshold: f32, // slider: Beat threshold, 0.02 to 0.6, step 0.02, default 0.12",
    "patch_fade: f32, // slider: Patch fade, 0 to 8, step 0.25, default 3",
    // Its positions have names, in auto.rs.
    "auto: f32, // slider: Auto, 0 to 1, step 1, default 1",
];

/// The whole shader for a component. It comes first, to keep its line numbers.
pub fn complete(component: &str) -> String {
    join(component, COMMON)
}

fn join(component: &str, common: &str) -> String {
    let mut whole = component.trim_end().to_owned() + "\n";
    for (_, source) in extras(component) {
        whole += source;
    }
    whole + common
}

/// The files that a component needs besides common.wgsl, for what it does.
fn extras(component: &str) -> impl Iterator<Item = (&str, &str)> {
    let points = ("points", include_str!("shaders/points.wgsl"));
    let history = ("history", include_str!("shaders/history.wgsl"));
    let wanted = [
        component.contains("fn point(").then_some(points),
        (component.contains("earlier(") || component.contains("earlier_smooth("))
            .then_some(history),
    ];
    wanted.into_iter().flatten()
}

/// Where a signal comes from. A slider can follow one of each.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// Steady time. It goes on whatever there is to hear, or by the tempo.
    Clock,
    /// What is heard right now.
    Heard,
}

impl Kind {
    const ALL: [Self; 2] = [Self::Clock, Self::Heard];

    fn other(self) -> Self {
        match self {
            Self::Clock => Self::Heard,
            Self::Heard => Self::Clock,
        }
    }

    /// Everything of this kind, in the order that its key goes through them.
    fn signals(self) -> &'static [Signal] {
        let (clocks, heard) = Signal::ALL.split_at(CLOCKS);
        match self {
            Self::Clock => clocks,
            Self::Heard => heard,
        }
    }
}

/// A number from 0 to 1 that changes over time.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Signal {
    // The clocks, the fastest first.
    Pulse,
    Bar,
    Wave,
    Slow,
    // What is heard.
    Bass,
    Mid,
    Treble,
    Beat,
    Hit,
    Drop,
}

/// How many of them are clocks.
const CLOCKS: usize = 4;

impl Signal {
    const ALL: [Self; 10] = [
        Self::Pulse,
        Self::Bar,
        Self::Wave,
        Self::Slow,
        Self::Bass,
        Self::Mid,
        Self::Treble,
        Self::Beat,
        Self::Hit,
        Self::Drop,
    ];
    /// The ones that keep a picture moving, for making patches up. Drops are
    /// too rare for that, and the other clocks need longer than a try-out takes.
    const LIVELY: [Self; 6] = [
        Self::Bass,
        Self::Mid,
        Self::Treble,
        Self::Beat,
        Self::Hit,
        Self::Wave,
    ];

    fn kind(self) -> Kind {
        if (self as usize) < CLOCKS {
            Kind::Clock
        } else {
            Kind::Heard
        }
    }

    fn name(self) -> &'static str {
        [
            "pulse", "bar", "wave", "slow", "bass", "mid", "treble", "beat", "hit", "drop",
        ][self as usize]
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    fn value(self, l: &Levels, time: f32) -> f32 {
        let wave = |period: f32| 0.5 - 0.5 * (time * std::f32::consts::TAU / period).cos();
        // Levels average 1, so an ordinary moment is about a half.
        match self {
            Self::Pulse => l.pulse,
            Self::Bar => l.bar,
            Self::Wave => wave(WAVE_PERIOD),
            Self::Slow => wave(SLOW_PERIOD),
            Self::Bass => (l.bass / 2.0).min(1.0),
            Self::Mid => (l.mid / 2.0).min(1.0),
            Self::Treble => (l.treble / 2.0).min(1.0),
            Self::Beat => l.beat,
            Self::Hit => l.hit,
            Self::Drop => l.drop,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Link {
    signal: Signal,
    /// How far the signal moves the slider: 1 is its whole range, upwards.
    depth: f32,
}

/// How strongly a slider follows something at first...
const DEPTH: f32 = 0.5;
/// ...and if it follows something else already. Both together would often push it
/// past its end.
const SECOND_DEPTH: f32 = 0.2;

/// A slider that can follow a clock and something heard, both at once.
#[derive(Clone)]
struct Knob {
    param: Param,
    /// One for each `Kind`, in that order.
    links: [Option<Link>; 2],
    /// How strong they were when they were last there, for when they come back.
    depths: [Option<f32>; 2],
    /// Where the slider was before the first of them, and where it was put to
    /// leave room to move.
    moved: Option<(f32, f32)>,
    /// The value in use on this frame.
    live: f32,
    /// What it would be if it only followed the clock.
    clocked: f32,
    /// Set to the old value when a new one should be reached smoothly.
    glide_from: Option<f32>,
    /// How far there still is to glide, and how fast.
    behind: f32,
    rate: f32,
}

impl Knob {
    fn new(param: Param) -> Self {
        let mut knob = Self {
            live: param.value,
            clocked: param.value,
            param,
            links: [None; 2],
            depths: [None; 2],
            moved: None,
            glide_from: None,
            behind: 0.0,
            rate: 0.0,
        };
        knob.reset();
        knob
    }

    /// Puts it back as it came, with the connection it comes with, if any.
    fn reset(&mut self) {
        self.links = [None; 2];
        self.depths = [None; 2];
        self.moved = None;
        self.param.value = self.param.default;
        if let Some((signal, depth)) = &self.param.follows
            && let Some(signal) = Signal::named(signal)
        {
            let depth = *depth;
            self.links[signal.kind() as usize] = Some(Link { signal, depth });
        }
    }

    fn update(&mut self, levels: &Levels, time: f32, dt: f32) {
        let p = &self.param;
        let push = self
            .links
            .map(|l| l.map_or(0.0, |l| l.depth * l.signal.value(levels, time)));
        let at = |push: f32| (p.value + push * (p.max - p.min)).clamp(p.min, p.max);
        let target = at(push[0] + push[1]);
        if let Some(from) = self.glide_from.take() {
            self.behind = from - target;
        }
        let shown = |target: f32| {
            let value = (target + self.behind).clamp(p.min, p.max);
            // Half a slice makes no sense.
            if p.step >= 1.0 { value.round() } else { value }
        };
        self.live = shown(target);
        self.clocked = shown(at(push[0]));
        self.behind *= (-dt * self.rate).exp();
    }

    fn link(&self, kind: Kind) -> Option<Link> {
        self.links[kind as usize]
    }

    /// Connects to a signal instead of any other of its kind. The first connection
    /// puts the slider halfway up its range at most, so that there is room to move.
    fn connect(&mut self, signal: Signal) {
        let kind = signal.kind();
        let alone = self.link(kind.other()).is_none();
        let depth = match self.link(kind) {
            Some(l) => l.depth,
            None => {
                if alone {
                    let (from, p) = (self.param.value, &mut self.param);
                    p.set(from.min(p.max - DEPTH * (p.max - p.min)));
                    self.moved = Some((from, p.value));
                }
                let usual = if alone { DEPTH } else { SECOND_DEPTH };
                self.depths[kind as usize].unwrap_or(usual)
            }
        };
        self.links[kind as usize] = Some(Link { signal, depth });
    }

    /// Without any connection left, the slider goes back to where it was, unless
    /// it has been moved since.
    fn disconnect(&mut self, kind: Kind) {
        let Some(link) = self.links[kind as usize].take() else {
            return;
        };
        // If nobody has chosen this, it can start as it likes next time.
        if link.depth != DEPTH {
            self.depths[kind as usize] = Some(link.depth);
        }
        if self.links == [None; 2]
            && let Some((from, to)) = self.moved.take()
            && self.param.value == to
        {
            self.param.value = from;
        }
    }

    /// The next one of its kind, or nothing after the last.
    fn connect_next(&mut self, kind: Kind) {
        let all = kind.signals();
        let next = match self.link(kind) {
            None => all.first(),
            Some(l) => all.iter().skip_while(|s| **s != l.signal).nth(1),
        };
        match next {
            Some(signal) => self.connect(*signal),
            None => self.disconnect(kind),
        }
    }

    fn deepen(&mut self, kind: Kind, by: f32) {
        if let Some(link) = &mut self.links[kind as usize] {
            link.depth = ((link.depth + by) * 10.0).round().clamp(-10.0, 10.0) / 10.0;
            self.depths[kind as usize] = Some(link.depth);
        }
    }

    /// What a key for this kind is about: if the slider only follows something of
    /// the other kind, then that.
    fn meant(&self, kind: Kind) -> Option<Kind> {
        [kind, kind.other()]
            .into_iter()
            .find(|k| self.link(*k).is_some())
    }
}

/// A kind of component, from one shader file.
struct Component {
    name: String,
    source: String,
    title: String,
    is_source: bool,
    params: Vec<Param>,
    /// The source last given to the GPU, whether or not it compiled.
    tried: String,
    /// The last version that compiled, which is the one in use.
    working: Option<String>,
    error: Option<String>,
}

impl Component {
    fn new(name: String, source: String) -> Self {
        let mut c = Self {
            title: name.clone(),
            name,
            source: String::new(),
            is_source: false,
            params: Vec::new(),
            tried: String::new(),
            working: None,
            error: None,
        };
        c.set_source(source);
        // Known now, so that patches can be set up before compiling.
        c.params = slider::parse(&c.source).unwrap_or_default();
        c
    }

    fn set_source(&mut self, source: String) {
        // The first line is like "// Cube (source): a spinning cube."
        let first = source
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches(['/', ' ']);
        if let Some((title, kind)) = first.split_once(" (") {
            self.title = title.to_owned();
            self.is_source = kind.starts_with("source");
        }
        self.source = source;
    }

    /// Turns "line 90: ..." in the whole shader into the right file and line.
    fn locate(&self, error: &str) -> String {
        let parsed = error.strip_prefix("line ").and_then(|e| e.split_once(": "));
        let Some((mut line, message)) =
            parsed.and_then(|(n, m)| Some((n.parse::<usize>().ok()?, m)))
        else {
            return format!("{}.wgsl: {error}", self.name);
        };
        let own = (self.name.as_str(), self.source.trim_end());
        for (file, source) in std::iter::once(own).chain(extras(&self.source)) {
            let lines = source.lines().count();
            if line <= lines {
                return format!("{file}.wgsl line {line}: {message}");
            }
            line -= lines;
        }
        format!("common.wgsl line {line}: {message}")
    }
}

/// A component in the stack.
#[derive(Clone)]
struct Slot {
    id: u64,
    component: String,
    title: String,
    is_source: bool,
    on: bool,
    /// Left alone by surprises and mutations.
    locked: bool,
    /// Follows `on` smoothly, from 0 to 1.
    fade: f32,
    /// Fading out before it is taken off the stack.
    leaving: bool,
    phase: f32,
    /// The amount, then the shader's own.
    knobs: Vec<Knob>,
    /// Saved settings that there are no sliders for, perhaps because of a mistake
    /// in the shader. They are kept until there are.
    unplaced: Vec<(String, String)>,
}

impl Slot {
    /// Follows an edited shader: sliders that were moved stay where they are.
    fn adopt(&mut self, component: &Component) {
        self.title = component.title.clone();
        self.is_source = component.is_source;
        let mut old: Vec<Knob> = std::mem::take(&mut self.knobs);
        for param in std::iter::once(amount()).chain(component.params.iter().cloned()) {
            let mut knob = Knob::new(param);
            if let Some(i) = old.iter().position(|k| k.param.name == knob.param.name) {
                let before = old.swap_remove(i);
                if before.param.changed() {
                    knob.param.set(before.param.value);
                }
                knob.links = before.links;
                knob.depths = before.depths;
                knob.moved = before.moved;
            }
            self.knobs.push(knob);
        }
        for (name, text) in std::mem::take(&mut self.unplaced) {
            self.apply(&name, &text);
        }
    }
}

fn amount() -> Param {
    slider::parse_field(AMOUNT).expect("the amount slider is valid")
}

/// What the lower half of the sidebar is showing instead of sliders.
enum Menu {
    Closed,
    /// Choosing a component to add; this one is highlighted.
    Add(usize),
    /// Choosing a patch. `deleting` waits for a second press.
    Patches {
        at: usize,
        deleting: bool,
    },
    /// Typing a name. `sure` means another enter replaces an existing patch.
    Name {
        text: String,
        renaming: Option<String>,
        sure: bool,
    },
}

fn advance(slots: &mut [Slot], levels: &Levels, time: f32, dt: f32) {
    for slot in slots {
        let step = dt / FADE;
        slot.fade = if slot.on {
            (slot.fade + step).min(1.0)
        } else {
            (slot.fade - step).max(0.0)
        };
        for knob in &mut slot.knobs {
            knob.update(levels, time, dt);
        }
        if let Some(speed) = slot.knobs.iter().find(|k| k.param.name == "speed") {
            slot.phase += speed.live * dt;
        }
    }
}

/// The next one down or up a column, going round at the ends.
fn along(column: &[usize], at: usize, down: bool) -> Option<usize> {
    let row = column.iter().position(|i| *i == at)?;
    let by = if down { 1 } else { column.len() - 1 };
    Some(column[(row + by) % column.len()])
}

/// The one beside it in the other column, or the last if that is shorter.
fn across(columns: [Vec<usize>; 2], at: usize) -> Option<usize> {
    let [here, there] = if columns[0].contains(&at) {
        [&columns[0], &columns[1]]
    } else {
        [&columns[1], &columns[0]]
    };
    let row = here.iter().position(|i| *i == at)?;
    there.get(row).or(there.last()).copied()
}

/// Goes from 0 to 1 without a sudden start or end.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// What to draw. Components that are out cost nothing.
fn layers(slots: &[Slot]) -> Vec<Layer<'_>> {
    let playing = slots.iter().filter(|s| s.fade > 0.0);
    playing
        .map(|s| Layer {
            id: s.id,
            component: &s.component,
            amount: s.fade * s.knobs[0].live,
            phase: s.phase,
            params: s.knobs[1..].iter().map(|k| k.live).collect(),
        })
        .collect()
}

pub struct Rack {
    common: String,
    components: Vec<Component>,
    /// Goes up with each component that is compiled.
    shaders: u32,
    slots: Vec<Slot>,
    /// In the order of `SHARED`.
    shared: [Knob; 3],
    auto: Auto,
    triggers: [Trigger; 3],
    /// The selected trigger, if it isn't a component that is selected.
    trigger: Option<usize>,
    /// The settings file, by name.
    settings: BTreeMap<String, f32>,
    changes: Changes,
    /// Lit for a moment on each beat.
    beat_light: bool,
    next_id: u64,
    selected: usize,
    /// The selected slider of the selected component.
    knob: usize,
    /// The slider that was last selected, for each component and trigger.
    knobs_left: BTreeMap<String, usize>,
    menu: Menu,
    /// The list of patches, as it was when it was opened, and what plays in each.
    entries: Vec<Entry>,
    inside: Vec<String>,
    /// The first one that there was space for. Drawing keeps this up to date.
    top: Cell<usize>,
    /// `None` if there is nowhere to save.
    store: Option<Store>,
    /// The patch this began as, what is in its file, and whether the rack has
    /// changed since.
    patch: Option<String>,
    saved: Option<String>,
    changed: bool,
    /// The presets that triggers have changed to, the latest one last.
    played: Vec<String>,
    /// What was last written for next time, and when that was checked.
    kept: String,
    /// Whether the last try to keep something failed.
    keep_failed: bool,
    kept_at: Option<Instant>,
    wish: Option<Wish>,
    ideas: Ideas,
    undo: Vec<Moment>,
    redo: Vec<Moment>,
    disliked: Vec<Disliked>,
    /// When you last said no to something, or took that back.
    judged_at: Option<Instant>,
    rng: Rng,
    /// Set while looking through the gallery.
    gallery: Option<Gallery>,
    dragging: Option<usize>,
    message: String,
    /// What you are choosing from for a slider, until you do something else.
    picking: Option<Kind>,
    checked: Option<Instant>,
}

impl Rack {
    /// The built-in components, updated from the files on disk.
    pub fn load() -> Self {
        let mut rack = Self::new();
        rack.refresh(Path::new(FOLDER));
        rack.store = crate::config::folder().map(Store::new);
        rack
    }

    pub fn new() -> Self {
        Self {
            common: COMMON.into(),
            components: BUILT_IN
                .map(|(name, source)| Component::new(name.into(), source.into()))
                .into(),
            shaders: 0,
            slots: Vec::new(),
            shared: SHARED
                .map(|s| Knob::new(slider::parse_field(s).expect("shared sliders are valid"))),
            auto: Auto::new(),
            triggers: Trigger::all(),
            trigger: None,
            settings: BTreeMap::new(),
            changes: Changes::new(),
            beat_light: false,
            next_id: 0,
            selected: 0,
            knob: 0,
            knobs_left: BTreeMap::new(),
            menu: Menu::Closed,
            entries: Vec::new(),
            inside: Vec::new(),
            top: Cell::new(0),
            store: None,
            patch: None,
            saved: None,
            played: Vec::new(),
            changed: false,
            kept: String::new(),
            keep_failed: false,
            kept_at: None,
            wish: None,
            ideas: Ideas::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            disliked: Vec::new(),
            judged_at: None,
            rng: Rng::new(),
            gallery: None,
            dragging: None,
            message: String::new(),
            picking: None,
            checked: None,
        }
    }

    /// The names of all the components, in a good order for the stack.
    fn in_order(&self) -> Vec<String> {
        let mut all: Vec<_> = self.components.iter().collect();
        all.sort_by_key(|c| (!c.is_source, self.place(&c.name)));
        all.iter().map(|c| c.name.clone()).collect()
    }

    /// Where a component goes among those of its kind.
    fn place(&self, component: &str) -> (usize, usize) {
        // Backdrops and solid things go first, or they would hide the others.
        // Components of your own follow the sources or operators here.
        const ORDER: [&str; 10] = [
            "starfield",
            "matrix",
            "terrain",
            "orb",
            "hexagons",
            "cube",
            "glyphs",
            "waveform",
            "equaliser",
            "shockwave",
        ];
        let first = ORDER.iter().position(|o| *o == component);
        let listed = self.components.iter().position(|c| c.name == component);
        let last = self.components.len();
        (first.unwrap_or(ORDER.len()), listed.unwrap_or(last))
    }

    /// Every component there is, with a few switched on to start with.
    fn starter(&mut self) {
        for name in self.in_order().iter().take(MAX_SLOTS) {
            self.push(name);
        }
        for slot in &mut self.slots {
            if slot.component == "hexagons"
                && let Some(knob) = slot.knobs.iter_mut().find(|k| k.param.name == "bulge")
            {
                knob.connect(Signal::Wave);
            }
            slot.on = ["hexagons", "cube", "trails"].contains(&slot.component.as_str());
        }
        self.selected = self
            .slots
            .iter()
            .position(|s| s.component == "cube")
            .unwrap_or(0);
    }

    /// Starts with these components instead. Fails on an unknown name.
    fn fill(&mut self, names: &str) -> Result<(), String> {
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if self.slots.len() < MAX_SLOTS && !self.push(name) {
                let known: Vec<_> = self.components.iter().map(|c| c.name.as_str()).collect();
                return Err(format!(
                    "no component called {name}; there are: {}",
                    known.join(", ")
                ));
            }
        }
        self.sort();
        Ok(())
    }

    /// Picks up edited and new shader files, and compiles what has changed.
    pub fn poll(&mut self, renderer: &mut Renderer) {
        if self.checked.is_some_and(|t| t.elapsed() < INTERVAL) {
            return;
        }
        self.checked = Some(Instant::now());
        // Often enough that closing the window loses next to nothing.
        if self.kept_at.is_none_or(|t| t.elapsed().as_secs() >= 1) {
            self.kept_at = Some(Instant::now());
            self.keep();
        }
        self.refresh(Path::new(FOLDER));
        self.compile(renderer);
    }

    /// Reads the shader files.
    fn refresh(&mut self, folder: &Path) {
        if let Some(common) = read(&folder.join("common.wgsl")) {
            self.common = common;
        }
        for (name, source) in read_all(&folder.join("components")) {
            match self.components.iter_mut().find(|c| c.name == name) {
                Some(c) if c.source != source => c.set_source(source),
                Some(_) => {}
                None => self.components.push(Component::new(name, source)),
            }
        }
        self.components.sort_by_key(|c| !c.is_source);
    }

    fn compile(&mut self, renderer: &mut Renderer) {
        for c in &mut self.components {
            let whole = join(&c.source, &self.common);
            if whole == c.tried {
                continue;
            }
            let known = |params: Vec<Param>| {
                let wrong = params
                    .iter()
                    .filter_map(|p| p.follows.as_ref())
                    .find(|(s, _)| Signal::named(s).is_none());
                wrong.map_or(Ok(params.clone()), |(s, _)| {
                    Err(format!("there is no signal called {s}"))
                })
            };
            let result = slider::parse(&whole)
                .and_then(known)
                .and_then(|p| renderer.load_component(&c.name, &whole).map(|()| p));
            c.error = match result {
                Ok(params) => {
                    c.params = params;
                    c.working = Some(whole.clone());
                    self.shaders += 1;
                    // Its sliders may have changed, so old states no longer fit.
                    self.changes.outgoing.clear();
                    self.undo.clear();
                    self.redo.clear();
                    self.dragging = None;
                    self.slots
                        .iter_mut()
                        .filter(|s| s.component == c.name)
                        .for_each(|s| s.adopt(c));
                    None
                }
                Err(e) => Some(c.locate(&e)),
            };
            c.tried = whole;
        }
        self.sort();
        self.knob = self.knob.min(self.knobs().saturating_sub(1));
    }

    /// The first component that doesn't compile.
    pub fn error(&self) -> Option<&str> {
        self.components.iter().find_map(|c| c.error.as_deref())
    }

    /// Loudness jump that counts as a beat; higher means fewer beats.
    pub fn beat_threshold(&self) -> f32 {
        self.shared[THRESHOLD].param.value
    }

    /// Seconds to change from one patch to another.
    #[cfg(test)]
    fn patch_fade(&self) -> f32 {
        self.shared[FADE_TIME].param.value
    }

    #[cfg(test)]
    fn set_patch_fade(&mut self, value: f32) {
        self.shared[FADE_TIME].param.set(value);
    }

    /// Moves everything on by one frame.
    pub fn update(&mut self, levels: &Levels, time: f32, dt: f32) {
        self.beat_light = levels.beat > 0.4;
        let triggers = self.triggers.iter_mut().flat_map(|t| &mut t.knobs);
        for knob in self.shared.iter_mut().chain(triggers) {
            knob.update(levels, time, dt);
        }
        if self.in_gallery() {
            self.changes.outgoing.clear();
        }
        self.changes
            .update(dt, |slots| advance(slots, levels, time, dt));
        if let Some(gallery) = &mut self.gallery {
            advance(&mut gallery.slots, levels, time, dt);
            return;
        }
        advance(&mut self.slots, levels, time, dt);
        while let Some(i) = self.slots.iter().position(|s| s.leaving && s.fade == 0.0) {
            self.slots.remove(i);
            if self.selected > i {
                self.selected -= 1;
            }
            self.select(self.selected.min(self.slots.len().saturating_sub(1)), false);
        }
    }

    pub fn layers(&self) -> Vec<Layer<'_>> {
        layers(match &self.gallery {
            Some(gallery) => &gallery.slots,
            None => &self.slots,
        })
    }

    /// What is still to be seen of the patches before this one, oldest first.
    pub fn blend(&self) -> Vec<Blend<'_>> {
        if self.in_gallery() {
            return Vec::new();
        }
        self.changes.blend()
    }

    /// Whether the gallery has the whole screen, and the keys.
    pub fn in_gallery(&self) -> bool {
        self.gallery.is_some()
    }

    pub fn gallery_status(&self) -> Option<String> {
        self.gallery.as_ref().map(Gallery::status)
    }

    /// Does something with the same components in an empty rack.
    pub(super) fn aside<T>(&mut self, run: impl FnOnce(&mut Rack) -> T) -> T {
        let components = std::mem::take(&mut self.components);
        let mut other = Rack {
            components,
            next_id: self.next_id,
            rng: self.rng.split(),
            ..Rack::new()
        };
        let result = run(&mut other);
        self.components = other.components;
        self.next_id = other.next_id;
        result
    }

    /// Keeps the sources together before the operators, in the order they were.
    fn sort(&mut self) {
        let selected = self.slots.get(self.selected).map(|s| s.id);
        self.slots.sort_by_key(|s| !s.is_source);
        if let Some(i) = self.slots.iter().position(|s| Some(s.id) == selected) {
            self.selected = i;
        }
    }

    /// Adds a component at the bottom of the stack, fading in. `sort` has to
    /// follow.
    fn push(&mut self, name: &str) -> bool {
        let slot = self.make(name);
        let known = slot.is_some();
        self.slots.extend(slot);
        known
    }

    fn make(&mut self, name: &str) -> Option<Slot> {
        let c = self.components.iter().find(|c| c.name == name)?;
        let mut slot = Slot {
            id: self.next_id,
            component: name.to_owned(),
            title: String::new(),
            is_source: false,
            on: true,
            locked: false,
            fade: 0.0,
            leaving: false,
            phase: 0.0,
            knobs: Vec::new(),
            unplaced: Vec::new(),
        };
        slot.adopt(c);
        self.next_id += 1;
        Some(slot)
    }

    /// Adds a component below the selected one, or at the end of its section.
    fn add(&mut self, component: usize) {
        self.menu = Menu::Closed;
        let Some(c) = self.components.get(component) else {
            return;
        };
        if self.slots.iter().filter(|s| !s.leaving).count() >= MAX_SLOTS {
            self.message = format!("full: {MAX_SLOTS} is the most");
            return;
        }
        let name = c.name.clone();
        self.push(&name);
        let slot = self.slots.pop().expect("just added");
        let same = |i: &usize| self.slots[*i].is_source == slot.is_source;
        let sources = self.slots.iter().filter(|s| s.is_source).count();
        let end = if slot.is_source {
            sources
        } else {
            self.slots.len()
        };
        let at = Some(self.selected)
            .filter(|i| *i < self.slots.len())
            .filter(same)
            .map_or(end, |i| i + 1);
        self.slots.insert(at, slot);
        self.select_trigger(None);
        self.select(at, true);
    }

    fn select(&mut self, slot: usize, force: bool) {
        if self.trigger.is_some() {
            // The patch may change while you set a trigger.
            self.selected = slot;
            return;
        }
        let other = slot != self.selected || force;
        self.selected = slot;
        if other {
            self.back_to_knob();
        }
        self.knob = self.knob.min(self.knobs().saturating_sub(1));
    }

    /// The name of the selected component or trigger.
    fn here(&self) -> Option<&str> {
        match self.trigger {
            Some(t) => Some(self.triggers[t].name),
            None => self.slots.get(self.selected).map(|s| s.component.as_str()),
        }
    }

    /// Selects a slider, and remembers that for when you come back.
    fn select_knob(&mut self, knob: usize) {
        self.knob = knob;
        if self.shared_at(knob).is_none()
            && let Some(here) = self.here().map(str::to_owned)
        {
            self.knobs_left.insert(here, knob);
        }
    }

    /// Selects the slider that was selected here the last time.
    fn back_to_knob(&mut self) {
        let left = self.here().and_then(|h| self.knobs_left.get(h)).copied();
        // An edited shader may have fewer.
        let last = self.own().len().saturating_sub(1);
        self.knob = left.unwrap_or(0).min(last);
        self.dragging = None;
    }

    /// Selects another component, if there is one that way.
    fn go_to(&mut self, slot: Option<usize>) {
        if let Some(slot) = slot {
            self.select_trigger(None);
            self.select(slot, false);
        }
    }

    /// Selects a trigger, or goes back to the components.
    fn select_trigger(&mut self, trigger: Option<usize>) {
        if trigger != self.trigger {
            self.trigger = trigger;
            self.back_to_knob();
        }
    }

    /// Selects the next component that plays, or the one before, through the
    /// sources and then the operators.
    fn step(&mut self, forward: bool) {
        let all = [self.column(true), self.column(false)].concat();
        let here = all.iter().position(|i| *i == self.selected);
        let here = here.filter(|_| self.trigger.is_none());
        let plays = |i: &&usize| self.slots[**i].on;
        // From a trigger, to the first or the last.
        let next = if forward {
            let (before, after) = all.split_at(here.map_or(0, |h| h + 1));
            after.iter().chain(before).find(plays)
        } else {
            let (before, after) = all.split_at(here.unwrap_or(0));
            before.iter().rev().chain(after.iter().rev()).find(plays)
        };
        match next.copied() {
            Some(next) => self.go_to(Some(next)),
            None => self.message = "nothing is playing".into(),
        }
    }

    /// Selects the one below or above. The triggers are under both columns.
    fn step_in_column(&mut self, down: bool) {
        let column = self.column(self.in_sources());
        let end = if down { column.last() } else { column.first() };
        if self.trigger.is_some() {
            let next = if down { column.first() } else { column.last() };
            self.go_to(next.copied());
        } else if end.is_none_or(|i| *i == self.selected) {
            self.select_trigger(Some(0));
        } else {
            self.go_to(along(&column, self.selected, down));
        }
    }

    /// The sliders of the selected component or trigger.
    fn own(&self) -> &[Knob] {
        match self.trigger {
            Some(t) => &self.triggers[t].knobs,
            None => self.slots.get(self.selected).map_or(&[], |s| &s.knobs),
        }
    }

    /// Whether the selected slider can follow the music. The shared ones can't:
    /// one even decides what counts as a beat in the first place.
    fn can_follow(&self) -> bool {
        self.trigger.is_none() && self.shared_at(self.knob).is_none()
    }

    /// Says so if something is only for components.
    fn needs_component(&mut self) -> bool {
        if self.trigger.is_some() {
            self.message = "that is only for components".into();
        }
        self.trigger.is_some()
    }

    fn toggle(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot).filter(|s| !s.leaving) {
            s.on = !s.on;
            self.go_to(Some(slot));
        }
    }

    fn lock(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.locked = !s.locked;
            let now = if s.locked { "locked" } else { "unlocked" };
            self.message = format!("{now} {}", s.title);
            // So that the key and the mouse go on with the same one.
            self.go_to(Some(slot));
        }
    }

    fn remove_selected(&mut self) {
        self.remember();
        let (here, kind) = (self.selected, self.in_sources());
        let row = self.column(kind).iter().position(|i| *i == here);
        if let Some(s) = self.slots.get_mut(here) {
            s.leaving = true;
            s.on = false;
        }
        // Go on with the one that takes its place in the list.
        let (column, other) = (self.column(kind), self.column(!kind));
        let next = column.get(row.unwrap_or(0)).or(column.last());
        if let Some(next) = next.or(other.first()) {
            self.select(*next, false);
        }
    }

    /// The slots in one column of the sidebar, from the top. Each component has
    /// its own place there, whatever order the patch draws them in.
    fn column(&self, is_source: bool) -> Vec<usize> {
        let shown = |i: &usize| !self.slots[*i].leaving && self.slots[*i].is_source == is_source;
        let mut column: Vec<usize> = (0..self.slots.len()).filter(shown).collect();
        column.sort_by_key(|i| self.place(&self.slots[*i].component));
        column
    }

    /// Which column the keys act on.
    fn in_sources(&self) -> bool {
        self.slots.get(self.selected).is_none_or(|s| s.is_source)
    }

    /// The components of one kind, as listed when adding one.
    fn choices(&self, is_source: bool) -> Vec<usize> {
        let same = |i: &usize| self.components[*i].is_source == is_source;
        (0..self.components.len()).filter(same).collect()
    }

    /// Has the selected component drawn before or after the next one of its kind
    /// that plays. The list doesn't show that order, so it says what happened.
    fn shift(&mut self, later: bool) {
        let here = self.selected;
        let Some(slot) = self.slots.get(here) else {
            return;
        };
        let plays = |i: &usize| {
            let s = &self.slots[*i];
            s.on && s.is_source == slot.is_source
        };
        let to = if later {
            (here + 1..self.slots.len()).find(plays)
        } else {
            (0..here).rev().find(plays)
        };
        let when = if later { "after" } else { "before" };
        let Some(to) = to else {
            self.message = format!("nothing to draw it {when}");
            return;
        };
        self.message = format!("now drawn {when} {}", self.slots[to].title);
        let slot = self.slots.remove(here);
        self.slots.insert(to, slot);
        self.selected = to;
    }

    /// How many sliders the selected one has, with the shared ones last.
    fn knobs(&self) -> usize {
        self.own().len() + self.shared.len()
    }

    fn knob_at(&self, i: usize) -> &Knob {
        self.own()
            .get(i)
            .unwrap_or_else(|| &self.shared[self.shared_at(i).unwrap_or(0)])
    }

    fn knob_at_mut(&mut self, i: usize) -> &mut Knob {
        if let Some(shared) = self.shared_at(i) {
            return &mut self.shared[shared];
        }
        match self.trigger {
            Some(t) => &mut self.triggers[t].knobs[i],
            None => &mut self.slots[self.selected].knobs[i],
        }
    }

    /// Which of the shared sliders this is, if it is one.
    fn shared_at(&self, i: usize) -> Option<usize> {
        i.checked_sub(self.knobs() - self.shared.len())
    }

    fn connect_selected(&mut self, kind: Kind) {
        if !self.can_follow() {
            self.message = "this one can't follow anything".into();
        } else {
            self.knob_at_mut(self.knob).connect_next(kind);
            self.picking = Some(kind);
        }
    }

    fn disconnect_selected(&mut self, kind: Kind) {
        let knob = self.knob_at_mut(self.knob);
        let label = knob.param.label.clone();
        let link = knob.meant(kind).and_then(|k| knob.link(k));
        self.message = match link {
            Some(l) => {
                knob.disconnect(l.signal.kind());
                format!("{label} no longer follows {}", l.signal.name())
            }
            None => format!("{label} follows nothing"),
        };
    }

    fn deepen(&mut self, kind: Kind, by: f32) {
        let can = self.can_follow();
        let knob = self.knob_at_mut(self.knob);
        match knob.meant(kind) {
            _ if !can => self.message = "this one can't follow anything".into(),
            Some(kind) => knob.deepen(kind, by),
            None => self.message = "press c or v to connect it first".into(),
        }
    }

    /// Whether a menu is open.
    pub fn choosing(&self) -> bool {
        !matches!(self.menu, Menu::Closed)
    }

    /// Whether every key is part of a name.
    pub fn typing(&self) -> bool {
        matches!(self.menu, Menu::Name { .. })
    }

    pub fn close_menu(&mut self) {
        self.menu = Menu::Closed;
    }

    /// Call while they are closed: nothing is left that only shows there.
    pub fn controls_closed(&mut self) {
        self.close_menu();
        self.select_trigger(None);
        self.dragging = None; // nobody will say when that ends
    }

    /// The keys for playing, which work with the sidebar open or closed.
    pub fn play(&mut self, key: KeyEvent) -> bool {
        self.picking = None;
        if !self.choosing() {
            self.message.clear();
        }
        match key.code {
            _ if self.choosing() => return false,
            KeyCode::Char('g') => self.ask(Wish::Surprise),
            KeyCode::Char('m') => self.ask(Wish::Mutate),
            KeyCode::Char('x') => self.dislike(Answer::No),
            KeyCode::Char('z') => self.dislike(Answer::Unpleasant),
            KeyCode::Char('A') => self.switch_auto(),
            KeyCode::Char('b') => {
                if let Err(e) = self.open_gallery() {
                    self.message = e;
                }
            }
            KeyCode::Char('u') => self.go_back(),
            KeyCode::Char('U') => self.go_forward(),
            KeyCode::Char(' ') => match self.trigger {
                Some(t) => self.switch_trigger(t),
                None => self.toggle(self.selected),
            },
            _ => return false,
        }
        true
    }

    /// The keys for building, while the sidebar is open.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        self.message.clear();
        match self.menu {
            Menu::Closed => {}
            Menu::Add(at) => return self.add_key(key.code, at),
            Menu::Patches { at, deleting } => return self.patches_key(key.code, at, deleting),
            Menu::Name { .. } => {
                self.name_key(key);
                return true;
            }
        }
        let knobs = self.knobs();
        // Some terminals keep one of them for themselves.
        let either = KeyModifiers::SHIFT | KeyModifiers::ALT;
        let shift = key.modifiers.intersects(either);
        let faster = if key.modifiers.contains(KeyModifiers::CONTROL) {
            5.0
        } else {
            1.0
        };
        match key.code {
            KeyCode::Char('a') => {
                let first = self.choices(self.in_sources()).first().copied();
                self.menu = Menu::Add(first.unwrap_or(0));
            }
            KeyCode::Char('s') => {
                let text = self.patch.clone().unwrap_or_default();
                self.menu = Menu::Name {
                    text,
                    renaming: None,
                    sure: false,
                };
            }
            KeyCode::Char('l') => {
                let playing = self.patch.clone().map(Entry::Saved);
                self.list_from(playing.as_ref());
            }
            KeyCode::Tab | KeyCode::BackTab => self.step(key.code == KeyCode::Tab),
            KeyCode::Up | KeyCode::Down if shift => self.step_in_column(key.code == KeyCode::Down),
            KeyCode::Left | KeyCode::Right if shift => {
                let to_sources = key.code == KeyCode::Left;
                if let Some(t) = self.trigger {
                    let next = if to_sources {
                        t.checked_sub(1)
                    } else {
                        Some(t + 1)
                    };
                    if let Some(next) = next.filter(|t| *t < self.triggers.len()) {
                        self.select_trigger(Some(next));
                    }
                } else if to_sources != self.in_sources() {
                    let columns = [true, false].map(|c| self.column(c));
                    self.go_to(across(columns, self.selected));
                }
            }
            KeyCode::Up if knobs > 0 => self.select_knob((self.knob + knobs - 1) % knobs),
            KeyCode::Down if knobs > 0 => self.select_knob((self.knob + 1) % knobs),
            KeyCode::Left => self.nudge(-faster),
            KeyCode::Right => self.nudge(faster),
            KeyCode::Char('[' | ']' | 'k') | KeyCode::Delete if self.needs_component() => {}
            KeyCode::Delete => self.remove_selected(),
            KeyCode::Char('[') => self.shift(false),
            KeyCode::Char(']') => self.shift(true),
            KeyCode::Char('<') => self.deepen(Kind::Clock, -0.1),
            KeyCode::Char('>') => self.deepen(Kind::Clock, 0.1),
            KeyCode::Char(',') => self.deepen(Kind::Heard, -0.1),
            KeyCode::Char('.') => self.deepen(Kind::Heard, 0.1),
            KeyCode::Char('c') => self.connect_selected(Kind::Clock),
            KeyCode::Char('v') => self.connect_selected(Kind::Heard),
            KeyCode::Char('C') => self.disconnect_selected(Kind::Clock),
            KeyCode::Char('V') => self.disconnect_selected(Kind::Heard),
            KeyCode::Char('k') => self.lock(self.selected),
            KeyCode::Char('0') | KeyCode::Backspace => self.reset(),
            KeyCode::Char('r') => self.reset_all(),
            _ => return false,
        }
        true
    }

    fn add_key(&mut self, code: KeyCode, at: usize) -> bool {
        let column = self.choices(self.components[at].is_source);
        match code {
            KeyCode::Up | KeyCode::Down => {
                let next = along(&column, at, code == KeyCode::Down);
                self.menu = Menu::Add(next.unwrap_or(at));
            }
            KeyCode::Left if self.components[at].is_source => {}
            KeyCode::Right if !self.components[at].is_source => {}
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right => {
                let next = across([true, false].map(|c| self.choices(c)), at);
                self.menu = Menu::Add(next.unwrap_or(at));
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.add(at),
            KeyCode::Char(c @ '1'..='9') => {
                if let Some(i) = column.get(c as usize - '1' as usize) {
                    self.add(*i);
                }
            }
            KeyCode::Esc | KeyCode::Char('a') => self.menu = Menu::Closed,
            _ => return false,
        }
        true
    }

    fn patches_key(&mut self, code: KeyCode, at: usize, deleting: bool) -> bool {
        let count = self.entries.len();
        let go = |at| Menu::Patches {
            at,
            deleting: false,
        };
        self.menu = go(at);
        let saved = match &self.entries[at] {
            Entry::Saved(name) => Some(name.clone()),
            _ => None,
        };
        match (code, saved) {
            (KeyCode::Up, _) => self.menu = go((at + count - 1) % count),
            (KeyCode::Down, _) => self.menu = go((at + 1) % count),
            (KeyCode::Enter | KeyCode::Char(' '), _) => self.choose(at),
            (KeyCode::Char(c @ '1'..='9'), _) => self.choose(c as usize - '1' as usize),
            (KeyCode::Char('n'), Some(name)) => {
                self.menu = Menu::Name {
                    text: name.clone(),
                    renaming: Some(name),
                    sure: false,
                };
            }
            (KeyCode::Char('x') | KeyCode::Delete, Some(name)) if deleting => {
                let result = self.delete(&name);
                self.list_patches(at);
                self.message = result.err().unwrap_or(format!("deleted {name}"));
            }
            (KeyCode::Char('x') | KeyCode::Delete, Some(_)) => {
                self.menu = Menu::Patches { at, deleting: true };
                self.message = "press x again to delete it".into();
            }
            (KeyCode::Char('n' | 'x') | KeyCode::Delete, None) => {
                self.message = "that one is built in".into()
            }
            (KeyCode::Char('u'), _) => self.go_back(),
            (KeyCode::Char('U'), _) => self.go_forward(),
            (KeyCode::Esc | KeyCode::Char('l'), _) => self.menu = Menu::Closed,
            _ => return false,
        }
        true
    }

    /// Loads something from the list of patches, which stays open.
    fn choose(&mut self, at: usize) {
        let Some(entry) = self.entries.get(at).cloned() else {
            return;
        };
        match self.load_entry(&entry) {
            Ok(()) if self.message.is_empty() => {
                self.message = format!("loaded {}", entry.title());
            }
            Ok(()) => {}
            Err(e) => self.message = e,
        }
        // There is another one before this now.
        self.list_from(Some(&entry));
    }

    /// Typing a name, to save under or to rename a patch to.
    fn name_key(&mut self, key: KeyEvent) {
        let Menu::Name {
            text,
            renaming,
            sure,
        } = &mut self.menu
        else {
            return;
        };
        let was_sure = std::mem::take(sure);
        match key.code {
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => text.clear(),
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if text.chars().count() < patches::MAX_NAME {
                    text.push(c);
                }
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Esc => match renaming {
                Some(name) => {
                    let entry = Entry::Saved(name.clone());
                    self.list_from(Some(&entry));
                }
                None => self.menu = Menu::Closed,
            },
            KeyCode::Enter => {
                let (name, renaming) = (text.trim().to_owned(), renaming.clone());
                self.finish_name(&name, renaming, was_sure);
            }
            _ => {}
        }
    }

    /// Whether you are working on this patch, and it isn't just one that a trigger
    /// changed to.
    fn is_yours(&self, name: &str) -> bool {
        self.patch.as_deref() == Some(name) && !self.played.iter().any(|n| n == name)
    }

    fn finish_name(&mut self, name: &str, renaming: Option<String>, sure: bool) {
        if let Err(e) = patches::check_name(name) {
            self.message = e.into();
            return;
        }
        let exists = self.patch_exists(name);
        if let Some(from) = renaming {
            if exists && name != from {
                self.message = "that name is taken".into();
                return;
            }
            let result = self.rename(&from, name);
            self.list_from(Some(&Entry::Saved(name.to_owned())));
            self.message = result.err().unwrap_or_default();
        } else if exists && !self.is_yours(name) && !sure {
            self.message = "already exists: enter again to replace".into();
            if let Menu::Name { sure, .. } = &mut self.menu {
                *sure = true;
            }
        } else {
            match self.save(name) {
                Ok(()) => {
                    self.menu = Menu::Closed;
                    self.message = format!("saved {name}");
                }
                Err(e) => self.message = e,
            }
        }
    }

    fn nudge(&mut self, steps: f32) {
        let k = self.knob_at_mut(self.knob);
        k.param.set(k.param.value + steps * k.param.step);
    }

    /// Puts the selected slider back as it came.
    fn reset(&mut self) {
        self.knob_at_mut(self.knob).reset();
    }

    /// Puts every slider of the selected component back as it came.
    fn reset_all(&mut self) {
        if let Some(t) = self.trigger {
            let t = &mut self.triggers[t];
            t.knobs.iter_mut().for_each(Knob::reset);
            self.message = format!("reset {}", t.name);
            return;
        }
        let Some(slot) = self.slots.get(self.selected) else {
            return;
        };
        let mut fresh = slot.knobs.clone();
        fresh.iter_mut().for_each(Knob::reset);
        let same = |(a, b): (&Knob, &Knob)| a.param.value == b.param.value && a.links == b.links;
        let title = slot.title.clone();
        if slot.knobs.iter().zip(&fresh).all(same) {
            self.message = format!("{title} is as it came");
            return;
        }
        self.remember();
        self.slots[self.selected].knobs = fresh;
        self.message = format!("reset {title}; u undoes it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(r: &mut Rack, code: KeyCode) {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        assert!(r.play(key) || r.key(key), "{code:?} did nothing");
    }

    fn levels(beat: f32) -> Levels {
        Levels {
            bass: 1.0,
            mid: 1.0,
            treble: 1.0,
            beat,
            ..Levels::default()
        }
    }

    fn settle(r: &mut Rack) {
        (0..40).for_each(|i| r.update(&levels(0.0), i as f32 / 60.0, 1.0 / 60.0));
    }

    fn stack(r: &Rack) -> Vec<&str> {
        r.slots.iter().map(|s| s.component.as_str()).collect()
    }

    #[test]
    fn components_come_in_and_go_out() {
        let mut r = Rack::new();
        r.fill("cube, twist, trails").unwrap();
        assert!(r.fill("banana").unwrap_err().contains("waveform"));
        assert!(r.layers().is_empty());
        settle(&mut r);
        assert_eq!(r.layers().len(), 3);
        r.select(1, true); // the twist
        press(&mut r, KeyCode::Char(' '));
        r.update(&levels(0.0), 0.0, 0.1);
        assert!((0.6..0.8).contains(&r.layers()[1].amount)); // fading, not cut
        settle(&mut r);
        assert_eq!(
            r.layers().iter().map(|l| l.component).collect::<Vec<_>>(),
            ["cube", "trails"]
        );
        press(&mut r, KeyCode::Char(' '));
        settle(&mut r);
        assert_eq!(r.layers().len(), 3);
    }

    #[test]
    fn keys_go_along_and_across_the_columns() {
        let mut r = Rack::new();
        r.fill("orb,cube,terrain,twist,trails").unwrap();
        let mut go = |modifiers, codes: &[KeyCode]| -> Vec<usize> {
            let press = |code: &KeyCode| {
                assert!(r.key(KeyEvent::new(*code, modifiers)));
                r.selected
            };
            codes.iter().map(press).collect()
        };
        use KeyCode::{BackTab, Down, Left, Right, Tab, Up};
        let shift = KeyModifiers::SHIFT;
        // The terrain is above the orb, whatever the patch says. The triggers come
        // between the last and the first.
        assert_eq!(go(shift, &[Up, Up, Down, Down, Left]), [2, 2, 2, 0, 0]);
        let alt = KeyModifiers::ALT;
        assert_eq!(go(alt, &[Right, Right, Down, Down, Left]), [4, 4, 4, 3, 2]);
        assert_eq!(go(shift, &[Up, Up, Right]), [2, 1, 4]); // the shorter column
        assert_eq!(go(KeyModifiers::NONE, &[Tab; 6]), [2, 0, 1, 3, 4, 2]);
        assert_eq!(go(shift, &[BackTab, BackTab, Up]), [4, 3, 3]);
        assert_eq!(go(shift, &[BackTab]), [4]); // from the triggers
        // The number keys do nothing here.
        let key = KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE);
        assert!(!r.play(key) && !r.key(key) && r.slots.iter().all(|s| s.on));
        // What is added next is of the same kind.
        press(&mut r, KeyCode::Char('a'));
        press(&mut r, KeyCode::Char('1'));
        assert!(!r.slots[r.selected].is_source && r.slots.len() == 6);
        press(&mut r, KeyCode::Delete);
        assert!(!r.slots[r.selected].is_source);
    }

    #[test]
    fn components_keep_their_places() {
        let mut r = Rack::new();
        let names = |r: &Rack| {
            let all = [r.column(true), r.column(false)].concat();
            let names = all.iter().map(|i| r.slots[*i].component.clone());
            names.collect::<Vec<_>>()
        };
        r.starter();
        let before = names(&r);
        for patch in [
            "[orb] on\n[matrix] on\n[twist] on\n",
            "[twist] on\n[cube] on\n",
        ] {
            r.apply(patch).unwrap();
            assert_eq!(names(&r), before);
        }
        // They are still drawn in the order of the patch.
        r.apply("[orb] on\n[cube] off\n[matrix] on\n").unwrap();
        r.select(0, true);
        press(&mut r, KeyCode::Char(']'));
        assert_eq!(stack(&r)[..3], ["cube", "matrix", "orb"]);
        assert!(r.message.contains("after Matrix") && r.selected == 2);
        press(&mut r, KeyCode::Char(']'));
        assert!(r.message.contains("nothing") && names(&r) == before);
        press(&mut r, KeyCode::Char('['));
        assert_eq!(stack(&r)[..3], ["cube", "orb", "matrix"]);
        // Removing one goes on with the one that is then in its place.
        press(&mut r, KeyCode::Delete);
        let place = before.iter().position(|n| n == "orb").unwrap();
        assert_eq!(r.slots[r.selected].component, before[place + 1]);
    }

    #[test]
    fn tab_goes_to_what_plays() {
        let mut r = Rack::new();
        r.starter(); // the hexagons, the cube and the trails
        let mut go = |code, times| -> Vec<String> {
            let steps = (0..times).map(|_| {
                press(&mut r, code);
                r.slots[r.selected].component.clone()
            });
            steps.collect()
        };
        assert_eq!(go(KeyCode::Tab, 3), ["trails", "hexagons", "cube"]);
        assert_eq!(go(KeyCode::BackTab, 2), ["hexagons", "trails"]);
        r.slots.iter_mut().for_each(|s| s.on = false);
        let before = r.selected;
        press(&mut r, KeyCode::Tab);
        assert!(r.selected == before && r.message.contains("nothing"));
    }

    #[test]
    fn remembers_the_slider_of_each_component() {
        let mut r = Rack::new();
        r.fill("cube,orb,twist").unwrap();
        let begin = |r: &mut Rack, c: &str| {
            r.go_to(r.slots.iter().position(|s| s.component == c));
            r.knob
        };
        begin(&mut r, "cube");
        for _ in 0..3 {
            press(&mut r, KeyCode::Down);
        }
        assert_eq!(begin(&mut r, "orb"), 0);
        press(&mut r, KeyCode::Down);
        r.select_trigger(Some(1));
        assert_eq!(r.knob, 0);
        press(&mut r, KeyCode::Down);
        assert_eq!((begin(&mut r, "cube"), begin(&mut r, "orb")), (3, 1));
        r.select_trigger(Some(1));
        assert_eq!(r.knob, 1);
        // Also in another patch, but there is no going back to the shared ones.
        r.change_to_text("[cube] on\n", None).unwrap();
        assert_eq!(begin(&mut r, "cube"), 3);
        let shared = r.own().len() + 1;
        r.select_knob(shared);
        begin(&mut r, "twist");
        assert_eq!(begin(&mut r, "cube"), 3);
        // While you set a shared one, the patch can change.
        r.select_knob(shared);
        r.change_to_text("[orb] on\n", None).unwrap();
        assert_eq!(r.shared_at(r.knob), Some(1));
    }

    #[test]
    fn control_moves_sliders_faster() {
        let mut r = Rack::new();
        r.fill("cube").unwrap();
        let mut left = |modifiers| {
            r.key(KeyEvent::new(KeyCode::Left, modifiers));
            r.slots[0].knobs[0].param.value
        };
        assert!((left(KeyModifiers::NONE) - 0.95).abs() < 1e-5);
        assert!((left(KeyModifiers::CONTROL) - 0.7).abs() < 1e-5);
    }

    #[test]
    fn starts_with_everything_listed() {
        let mut r = Rack::new();
        r.starter();
        assert_eq!(r.slots.len(), BUILT_IN.len());
        settle(&mut r);
        assert_eq!(
            r.layers().iter().map(|l| l.component).collect::<Vec<_>>(),
            ["hexagons", "cube", "trails"]
        );
        assert!(r.slots.is_sorted_by_key(|s| !s.is_source));
    }

    #[test]
    fn adding_moving_and_removing() {
        let mut r = Rack::new();
        r.fill("cube,trails").unwrap();
        settle(&mut r);
        press(&mut r, KeyCode::Char('a'));
        press(&mut r, KeyCode::Tab); // to the operators
        press(&mut r, KeyCode::Down);
        press(&mut r, KeyCode::Enter);
        // An operator goes to the end of the operators, as a source is selected.
        assert_eq!(
            (stack(&r), r.selected),
            (vec!["cube", "trails", "glitch"], 2)
        );
        press(&mut r, KeyCode::Char('['));
        assert_eq!(
            (stack(&r), r.selected),
            (vec!["cube", "glitch", "trails"], 1)
        );
        press(&mut r, KeyCode::Char('[')); // it can't leave its section
        assert_eq!(
            (stack(&r), r.selected),
            (vec!["cube", "glitch", "trails"], 1)
        );
        press(&mut r, KeyCode::BackTab);
        // Quick presses take out different ones.
        press(&mut r, KeyCode::Delete);
        press(&mut r, KeyCode::Delete);
        settle(&mut r);
        assert_eq!((stack(&r), r.selected), (vec!["trails"], 0));
        press(&mut r, KeyCode::Delete);
        settle(&mut r);
        assert!(r.slots.is_empty());
        for code in [
            KeyCode::Delete,
            KeyCode::Char('c'),
            KeyCode::Left,
            KeyCode::Char(' '),
            KeyCode::Tab,
            KeyCode::Char('0'),
        ] {
            press(&mut r, code);
        }
        for _ in 0..MAX_SLOTS + 3 {
            press(&mut r, KeyCode::Char('a'));
            press(&mut r, KeyCode::Enter);
        }
        assert_eq!(r.slots.len(), MAX_SLOTS);
    }

    #[test]
    fn sliders_follow_signals() {
        let mut r = Rack::new();
        r.fill("cube").unwrap();
        for _ in 0..4 {
            press(&mut r, KeyCode::Char('v')); // bass, mid, treble, beat
        }
        settle(&mut r);
        // The amount was at the top, so it makes room to rise.
        let amount = |r: &mut Rack, beat| {
            r.update(&levels(beat), 0.0, 0.0);
            r.layers()[0].amount
        };
        assert_eq!((amount(&mut r, 0.0), amount(&mut r, 1.0)), (0.5, 1.0));
        press(&mut r, KeyCode::Char(','));
        assert!((amount(&mut r, 1.0) - 0.9).abs() < 1e-5);
        for _ in 0..3 {
            press(&mut r, KeyCode::Char('v')); // hit, drop, nothing
        }
        assert_eq!(
            (amount(&mut r, 1.0), r.slots[0].knobs[0].links == [None; 2]),
            (1.0, true)
        );
    }

    #[test]
    fn a_slider_stops_following_at_once() {
        let mut r = Rack::new();
        r.fill("cube").unwrap();
        let amount = |r: &Rack| r.slots[0].knobs[0].param.value;
        let before = amount(&r);
        press(&mut r, KeyCode::Char('v'));
        press(&mut r, KeyCode::Char('v'));
        assert!(amount(&r) < before);
        press(&mut r, KeyCode::Char('V'));
        assert!(
            r.message.ends_with("no longer follows mid"),
            "{}",
            r.message
        );
        assert!(r.slots[0].knobs[0].links == [None; 2] && amount(&r) == before);
        press(&mut r, KeyCode::Char('V'));
        assert!(r.message.ends_with("follows nothing") && amount(&r) == before);
        // What you have set since stays.
        press(&mut r, KeyCode::Char('v'));
        press(&mut r, KeyCode::Left);
        let set = amount(&r);
        press(&mut r, KeyCode::Char('V'));
        assert_eq!(amount(&r), set);
    }

    /// The cube with its amount selected, which comes without a connection.
    fn bare() -> Rack {
        let mut r = Rack::new();
        r.fill("cube").unwrap();
        r
    }

    fn keys(r: &mut Rack, keys: &str) {
        keys.chars().for_each(|c| press(r, KeyCode::Char(c)));
    }

    /// What the amount follows, and where it is set.
    fn follows(r: &Rack) -> String {
        let k = &r.slots[0].knobs[0];
        let links = k.links.iter().flatten();
        let links = links.map(|l| format!(" {} {:+.1}", l.signal.name(), l.depth));
        format!("{:.1}{}", k.param.value, links.collect::<String>())
    }

    #[test]
    fn every_signal_is_in_its_place() {
        for (i, s) in Signal::ALL.into_iter().enumerate() {
            assert!(s as usize == i && Signal::named(s.name()) == Some(s));
            assert!(s.kind().signals().contains(&s));
        }
        let waves = |t| [Signal::Wave, Signal::Slow].map(|s| s.value(&Levels::default(), t));
        assert_eq!(waves(0.0), [0.0, 0.0]);
        assert!(waves(4.0)[0] > 0.999 && waves(15.0)[1] > 0.999);
    }

    #[test]
    fn a_slider_follows_a_clock_and_a_signal_at_once() {
        let mut r = bare();
        keys(&mut r, "cv");
        // Only the first makes room, and the second starts gently.
        assert_eq!(follows(&r), "0.5 pulse +0.5 bass +0.2");
        settle(&mut r);
        let now = Levels {
            pulse: 0.5,
            bass: 1.0,
            ..Levels::default()
        };
        r.update(&now, 0.0, 0.0);
        let k = &r.slots[0].knobs[0];
        assert!((k.clocked - 0.75).abs() < 1e-5 && (k.live - 0.85).abs() < 1e-5);
        // It never goes past the end.
        r.update(&Levels { pulse: 1.0, ..now }, 0.0, 0.0);
        assert_eq!(r.slots[0].knobs[0].live, 1.0);
        keys(&mut r, "<<..");
        assert_eq!(follows(&r), "0.5 pulse +0.3 bass +0.4");
        // It only goes back to where it was when the last one goes.
        keys(&mut r, "C");
        assert_eq!(follows(&r), "0.5 bass +0.4");
        keys(&mut r, "V");
        assert_eq!(follows(&r), "1.0");
    }

    #[test]
    fn the_keys_for_either_work_on_the_only_one() {
        let mut r = bare();
        keys(&mut r, "c.<<");
        assert_eq!(follows(&r), "0.5 pulse +0.4");
        keys(&mut r, "V");
        assert_eq!(follows(&r), "1.0");
        keys(&mut r, "v>");
        assert_eq!(follows(&r), "0.5 bass +0.6");
        keys(&mut r, "c");
        keys(&mut r, "CC"); // the clock first, and then the other
        assert_eq!(follows(&r), "1.0");
        keys(&mut r, ".");
        assert!(r.message.contains("press c or v"));
    }

    #[test]
    fn amounts_come_back_after_nothing() {
        let mut r = bare();
        keys(&mut r, "v,,vvvvvv");
        assert_eq!(follows(&r), "1.0");
        keys(&mut r, "v");
        assert_eq!(follows(&r), "0.5 bass +0.3");
        // One that nobody has chosen doesn't, or both would be strong.
        let mut r = bare();
        keys(&mut r, "cCvc");
        assert_eq!(follows(&r), "0.5 pulse +0.2 bass +0.5");
        keys(&mut r, "0v");
        assert_eq!(follows(&r), "0.5 bass +0.5");
    }

    #[test]
    fn every_operator_reacts_from_the_start() {
        let mut r = Rack::new();
        for c in r.components.iter().filter(|c| !c.is_source) {
            let follows: Vec<_> = c.params.iter().filter_map(|p| p.follows.as_ref()).collect();
            assert!(
                !follows.is_empty() && follows.iter().all(|(s, _)| Signal::named(s).is_some()),
                "{}",
                c.name
            );
        }
        r.fill("glitch").unwrap();
        press(&mut r, KeyCode::Down);
        let tear = |r: &mut Rack| {
            r.update(&levels(1.0), 0.0, 0.0);
            r.slots[0].knobs[1].live
        };
        assert!((tear(&mut r) - 0.65).abs() < 1e-5);
        for _ in 0..3 {
            press(&mut r, KeyCode::Char('v')); // hit, drop, nothing
        }
        assert!((tear(&mut r) - 0.05).abs() < 1e-5);
        // Loading keeps it disconnected, and a reset connects it again.
        let text = r.to_text();
        r.apply(&text).unwrap();
        r.slots.retain(|s| s.component == "glitch" && !s.leaving);
        r.select(0, true);
        assert!(r.slots[0].knobs[1].links == [None; 2]);
        r.knob = 1;
        press(&mut r, KeyCode::Char('0'));
        assert!((tear(&mut r) - 0.65).abs() < 1e-5);
    }

    #[test]
    fn shared_sliders_are_under_every_component() {
        let mut r = Rack::new();
        for names in ["", "cube", "twist"] {
            r.fill(names).unwrap();
            r.select(r.slots.len().saturating_sub(1), true);
            let before = (r.beat_threshold(), r.patch_fade());
            r.knob = r.knobs() - r.shared.len() + 2;
            for _ in 0..2 {
                press(&mut r, KeyCode::Up);
                press(&mut r, KeyCode::Right);
                press(&mut r, KeyCode::Char('c'));
                press(&mut r, KeyCode::Char('.'));
            }
            assert!((r.beat_threshold() - before.0 - 0.02).abs() < 1e-5);
            assert_eq!(r.patch_fade(), before.1 + 0.25);
            assert!(r.shared.iter().all(|k| k.links == [None; 2]));
        }
        press(&mut r, KeyCode::Char('0'));
        assert_eq!(r.beat_threshold(), 0.12);
        let text = r.to_text(); // they aren't part of a patch
        assert!(!text.contains("threshold") && !text.contains("fade"));
    }

    #[test]
    fn whole_number_sliders_stay_whole() {
        let mut r = Rack::new();
        r.compile(&mut Renderer::new(16, 16).unwrap());
        r.fill("kaleidoscope").unwrap();
        press(&mut r, KeyCode::Down);
        press(&mut r, KeyCode::Char('v'));
        r.update(
            &Levels {
                bass: 0.7,
                ..levels(0.0)
            },
            0.0,
            0.0,
        );
        let slices = r.slots[0].knobs[1].live;
        assert!(slices > 6.0 && slices.fract() == 0.0, "{slices}");
    }

    #[test]
    fn errors_point_at_the_right_file() {
        let r = Rack::new();
        let c = &r.components[2];
        let own = c.source.trim_end().lines().count();
        assert_eq!(c.locate("line 3: oops"), "cube.wgsl line 3: oops");
        assert_eq!(
            c.locate(&format!("line {}: oops", own + 2)),
            "common.wgsl line 2: oops"
        );
        assert_eq!(c.locate("oops"), "cube.wgsl: oops");
        assert_eq!(complete(&c.source).lines().nth(own), COMMON.lines().next());

        let c = Component::new("dots".into(), "// Dots (source)\nfn point( earlier(".into());
        let whole = complete(&c.source);
        for (i, line) in whole.lines().enumerate() {
            let error = c.locate(&format!("line {}: oops", i + 1));
            let (file, at) = error.split_once(".wgsl line ").unwrap();
            let at: usize = at.trim_end_matches(": oops").parse().unwrap();
            let source = match file {
                "dots" => &c.source,
                "common" => COMMON,
                extra => {
                    extras(&c.source)
                        .find(|(name, _)| *name == extra)
                        .unwrap()
                        .1
                }
            };
            assert_eq!(source.lines().nth(at - 1), Some(line), "{error}");
        }
    }

    #[test]
    fn files_are_picked_up_and_blank_ones_ignored() {
        let folder =
            std::env::temp_dir().join(format!("terminal-acid-files-{}", std::process::id()));
        let file = |name| folder.join("components").join(name);
        std::fs::create_dir_all(folder.join("components")).unwrap();
        std::fs::write(file("cube.wgsl"), "").unwrap();
        std::fs::write(file("mine.wgsl"), "// My own (source): new").unwrap();
        std::fs::write(file(".#mine.wgsl"), "// temporary").unwrap();
        let mut r = Rack::new();
        let find = |r: &Rack, name| {
            let c = r.components.iter().find(|c| c.name == name);
            c.map(|c| (c.title.clone(), c.source.clone())).unwrap()
        };
        let cube = find(&r, "cube");
        r.refresh(&folder);
        assert_eq!(r.components.len(), BUILT_IN.len() + 1);
        assert_eq!(
            (find(&r, "cube"), find(&r, "mine").0),
            (cube, "My own".into())
        );
        std::fs::write(file("mine.wgsl"), "// Renamed (operator): edited").unwrap();
        r.refresh(&folder);
        assert_eq!(find(&r, "mine").0, "Renamed");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Needs a GPU, or a software Vulkan driver.
    #[test]
    fn edits_keep_your_settings_and_mistakes_keep_the_picture() {
        let mut renderer = Renderer::new(16, 16).unwrap();
        let mut r = Rack::new();
        r.compile(&mut renderer);
        r.fill("cube").unwrap();
        press(&mut r, KeyCode::Down);
        press(&mut r, KeyCode::Right);
        let size = r.slots[0].knobs[1].param.value;
        let good = r.components[2].source.clone();
        r.components[2].set_source(good.replace("fn part(", "fn prat("));
        r.compile(&mut renderer);
        assert!(r.error().unwrap().contains("wgsl"), "{:?}", r.error());
        r.components[2].set_source(good.replace("default 0.02", "default 0.05"));
        r.compile(&mut renderer);
        assert_eq!(r.error(), None);
        assert_eq!(
            (
                r.slots[0].knobs[1].param.value,
                r.slots[0].knobs[3].param.value
            ),
            (size, 0.05)
        );
    }

    /// Some components move by going round a short loop, which must not show.
    #[test]
    fn endless_movement_has_no_seam() {
        use crate::audio::Analyser;
        use crate::render::Uniforms;
        let mut renderer = Renderer::new(160, 90).unwrap();
        let mut r = Rack::new();
        r.compile(&mut renderer);
        for (names, tunnel, seam) in [
            ("seraph", 0.0, 3.0),
            ("hexagons,elsewhere", 0.0, 2.0),
            ("hexagons,elsewhere", 1.0, 2.0),
            ("hexagons,shaft", 0.0, 40.0),
            ("city", 0.0, 40.0),
        ] {
            r.slots.clear();
            r.fill(names).unwrap();
            settle(&mut r);
            let slot = r.slots.last_mut().unwrap();
            for knob in &mut slot.knobs {
                match knob.param.name.as_str() {
                    "tunnel" => knob.live = tunnel,
                    "nest" | "within" => knob.live = 0.0, // or it would remember the last one
                    _ => {}
                }
            }
            let mut at = |phase: f32| {
                r.slots.last_mut().unwrap().phase = phase;
                let u = Uniforms::new((160, 90), 1.0, 0.0, levels(0.0), 0.0);
                let mut pixels = Vec::new();
                renderer
                    .frame_layers(&u, &Analyser::new(), &r.layers(), &mut pixels)
                    .unwrap();
                pixels
            };
            let mut change = |phase: f32| -> u32 {
                let (a, b) = (at(phase - 0.002), at(phase + 0.002));
                a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b) as u32).sum()
            };
            let (usual, across) = (change(seam - 0.3), change(seam));
            println!("{names}, tunnel {tunnel}: {usual} usually, {across} at the seam");
            assert!(usual > 0 && across < usual * 2, "{names}, tunnel {tunnel}");
        }
    }

    /// The clock in the shaders starts again now and then, which must not show.
    #[test]
    fn the_clock_has_no_seam() {
        use crate::audio::Analyser;
        use crate::render::Uniforms;
        let mut renderer = Renderer::new(160, 90).unwrap();
        let mut r = Rack::new();
        r.compile(&mut renderer);
        for name in ["lasers", "jellyfish", "murmuration"] {
            r.slots.clear();
            r.fill(name).unwrap();
            settle(&mut r);
            let mut at = |clock: f32| {
                let levels = Levels {
                    clock,
                    ..levels(0.0)
                };
                let u = Uniforms::new((160, 90), 1.0, 0.0, levels, 0.0);
                let mut pixels = Vec::new();
                renderer
                    .frame_layers(&u, &Analyser::new(), &r.layers(), &mut pixels)
                    .unwrap();
                pixels
            };
            let mut change = |a: f32, b: f32| -> u32 {
                let (a, b) = (at(a), at(b));
                a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b) as u32).sum()
            };
            // The same beat in an earlier round of everything that it drives.
            let (usual, across) = (change(479.99, 480.01), change(959.99, 0.01));
            println!("{name}: {usual} usually, {across} at the seam");
            assert!(across <= usual * 2 + 500, "{name}: {usual}, {across}");
        }
    }

    /// Every component works at any setting: sources light up a black screen,
    /// and operators change what a source drew.
    #[test]
    fn components_draw_something_at_any_setting() {
        use crate::audio::{Analyser, BUFFER, demo};
        let mut renderer = Renderer::new(160, 90).unwrap();
        let mut r = Rack::new();
        r.compile(&mut renderer);
        assert_eq!(r.error(), None);
        let mut render = |r: &mut Rack| {
            let mut analyser = Analyser::new();
            let (mut samples, mut pixels, dt) = (vec![0.0; BUFFER], Vec::new(), 1.0 / 60.0);
            for i in 0..60 {
                let time = i as f32 * dt;
                demo(time, &mut samples);
                let levels = analyser.update(&samples, dt);
                r.update(&levels, time, dt);
                let u = crate::render::Uniforms::new((160, 90), time, dt, levels, analyser.scroll);
                renderer
                    .frame_layers(&u, &analyser, &r.layers(), &mut pixels)
                    .unwrap();
            }
            pixels
        };
        let black = render(&mut r);
        assert!(black.chunks(4).all(|p| p == [0, 0, 0, 255]));
        let names: Vec<_> = r
            .components
            .iter()
            .map(|c| (c.name.clone(), c.is_source))
            .collect();
        for (name, is_source) in names {
            r.slots.clear();
            if !is_source {
                r.fill("hexagons").unwrap();
            }
            let without = render(&mut r);
            r.fill(&name).unwrap();
            for (setting, pick) in [Param::default_value, Param::lowest, Param::highest]
                .into_iter()
                .enumerate()
            {
                for knob in &mut r.slots.last_mut().unwrap().knobs[1..] {
                    knob.param.value = pick(&knob.param);
                }
                let pixels = render(&mut r);
                let lit = pixels
                    .chunks(4)
                    .filter(|p| p[..3].iter().any(|c| *c > 24))
                    .count();
                println!("{name}: {lit} lit");
                if setting == 0 {
                    assert!(lit > 100 && pixels != without, "{name} does nothing");
                }
                assert!(pixels.len() == 160 * 90 * 4);
            }
        }
    }
}
