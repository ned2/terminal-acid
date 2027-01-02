//! The rack: a stack of components you build up live. The sources draw on top
//! of each other, then the picture goes through the operators in turn. Any
//! slider can follow the music.

mod auto;
mod change;
mod defaults;
mod evolve;
mod gallery;
pub mod ideas;
mod judge;
mod patches;
mod sidebar;
mod sweep;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use crate::audio::Levels;
use crate::input::{KeyCode, KeyEvent};
use crate::patch::{Setting, tidy};
use crate::render::{Blend, Layer, Renderer};
use crate::settings::{Pace, Settings, Strengths};
use crate::shaders::{FOLDER, INTERVAL, SETTINGS, read, read_all};
use crate::signals::{Kind, Link, Signal};
use crate::slider::{Param, alike};
use crate::spec::{Spec, sliders};
use crate::storage::Storage;
use crate::yours::{lay, with_amount};
use auto::{Auto, Trigger};
use change::Changes;
use defaults::{Yours, Zero};
use evolve::{Rng, Step};
use gallery::Gallery;
use ideas::{Ideas, Wish};
use judge::Disliked;
use patches::{Answer, Entry, Store};
pub use sidebar::WIDTH;

const COMMON: &str = include_str!("shaders/common.wgsl");
/// Each component's shader, and what the file beside it says.
macro_rules! built_in {
    ($($name:literal),* $(,)?) => {
        [$((
            $name,
            include_str!(concat!("shaders/components/", $name, ".wgsl")),
            include_str!(concat!("shaders/components/", $name, ".toml")),
        )),*]
    };
}
const BUILT_IN: [(&str, &str, &str); 32] = built_in![
    "waveform",
    "equaliser",
    "cube",
    "hexagons",
    "starfield",
    "shockwave",
    "terrain",
    "orb",
    "glyphs",
    "matrix",
    "seraph",
    "tesseract",
    "lasers",
    "jellyfish",
    "omen",
    "murmuration",
    // Last, as the other sources are its sky.
    "city",
    // Each operator works on what the ones before it made: tiles folded by the
    // kaleidoscope look better than a tiled kaleidoscope, for example.
    "tile",
    "glitch",
    "slitscan",
    "kaleidoscope",
    "elsewhere",
    "shaft",
    "twist",
    "hologram",
    "trails",
    "colour",
    "edges",
    "relief",
    "flood",
    "polar",
    // Its tiles would be torn up by anything that comes after.
    "mosaic",
];

/// Those that are out cost nothing to draw.
const MAX_SLOTS: usize = 48;
/// The places of the sliders that every component shows.
const THRESHOLD: usize = 0;
const FADE_TIME: usize = 1;
const AUTO: usize = 2;
/// The whole shader for a component but for its sliders. It comes first, to keep its
/// line numbers.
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

/// Its sliders, for the end of the whole shader.
fn declare(params: &[Param]) -> String {
    let fields: String = params
        .iter()
        .map(|p| format!("    {}: f32,\n", p.name))
        .collect();
    // It can't be empty.
    let fields = if fields.is_empty() {
        "    unused: f32,\n"
    } else {
        &fields
    };
    format!("struct Params {{\n{fields}}};\n")
}

/// For tests: the whole shader of a component that ships.
#[cfg(test)]
pub fn whole(component: &str) -> String {
    let (_, source, spec) = BUILT_IN.iter().find(|c| c.0 == component).unwrap();
    complete(source) + &declare(&Spec::read(spec).unwrap().params)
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

/// A slider that can follow a clock and something heard, both at once.
#[derive(Clone)]
struct Knob {
    param: Param,
    /// One for each `Kind`, in that order.
    links: [Option<Link>; 2],
    /// How strong they were when they were last there, for when they come back.
    depths: [Option<f32>; 2],
    /// Where they stop, if that isn't the range: what it was when a patch was saved.
    within: Option<(f32, f32)>,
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
            within: None,
            moved: None,
            glide_from: None,
            behind: 0.0,
            rate: 0.0,
        };
        knob.reset();
        knob
    }

    /// Puts it at its default, with the connection that goes with that, if any.
    fn reset(&mut self) {
        self.links = self.param.follows;
        self.depths = [None; 2];
        self.within = None;
        self.moved = None;
        self.param.value = self.param.default;
    }

    /// The same as it ships, whatever your default is.
    fn reset_to_shipped(&mut self) {
        self.reset();
        (self.param.value, self.links) = self.param.shipped;
    }

    /// Gets another range or default. What you have moved stays as it is, and the
    /// rest goes to its new default.
    fn renew(&mut self, param: Param) {
        let before = self.clone();
        self.param = param;
        self.reset();
        if !before.is_as_it_came() {
            let usual = self.param.value;
            self.carry(&before);
            if !before.param.changed() {
                self.param.value = usual;
            }
        }
    }

    /// Takes over how one is set that may have had another range. What it follows
    /// stays as strong as it was, and stops where it did.
    fn carry(&mut self, before: &Self) {
        self.param.value = before.param.value;
        self.links = before.links;
        let (wide, now) = (before.wide(), self.wide());
        if wide != now {
            let share = |depth: f32| (f64::from(depth) * wide / now) as f32;
            let links = self.links.iter_mut().flatten();
            links.for_each(|l| l.depth = share(l.depth));
        }
        let was = (before.param.min, before.param.max);
        self.within = (before.within.or(Some(was)))
            .filter(|w| self.links != [None; 2] && *w != (self.param.min, self.param.max));
        self.depths = before.depths;
        self.moved = before.moved;
    }

    fn is_set_like(&self, other: &Self) -> bool {
        self.param.value == other.param.value
            && self.links == other.links
            && self.within == other.within
    }

    /// Whether it is at its default.
    fn is_as_it_came(&self) -> bool {
        !self.param.changed() && alike(self.links, self.param.follows) && self.within.is_none()
    }

    /// Sets it as it is in a patch, even if that is outside the range.
    fn put(&mut self, setting: &Setting) {
        let range = self.wide();
        let share = |amount: f64| (amount / range) as f32;
        self.reset();
        self.param.value = setting.value;
        self.links = setting.follows.map(|f| {
            f.map(|(signal, amount)| Link {
                signal,
                depth: share(amount),
            })
        });
        let now = (self.param.min, self.param.max);
        self.within = setting.within.filter(|w| *w != now);
        self.live = self.param.value;
    }

    /// How it is set, for a patch.
    fn setting(&self) -> Setting {
        let amount = |l: Link| (l.signal, f64::from(l.depth) * self.wide());
        Setting {
            value: self.param.value,
            follows: self.links.map(|l| l.map(amount)),
            within: Some(self.within.unwrap_or((self.param.min, self.param.max))),
        }
    }

    /// How far it is from one end to the other.
    fn wide(&self) -> f64 {
        tidy(self.param.max.into()) - tidy(self.param.min.into())
    }

    fn update(&mut self, levels: &Levels, pace: Pace, time: f32, dt: f32) {
        let p = &self.param;
        let push = self
            .links
            .map(|l| l.map_or(0.0, |l| l.depth * l.signal.value(levels, pace, time)));
        // A patch can have it outside its range, and then that is as far as it goes.
        let (min, max) = self.within.unwrap_or((p.min, p.max));
        let (min, max) = (min.min(p.value), max.max(p.value));
        let at = |push: f32| (p.value + push * (p.max - p.min)).clamp(min, max);
        let target = at(push[0] + push[1]);
        if let Some(from) = self.glide_from.take() {
            self.behind = from - target;
        }
        let shown = |target: f32| {
            let value = (target + self.behind).clamp(min, max);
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
    fn connect(&mut self, signal: Signal, usual: Strengths) {
        let kind = signal.kind();
        let alone = self.link(kind.other()).is_none();
        let depth = match self.link(kind) {
            Some(l) => l.depth,
            None => {
                if alone {
                    let (from, p) = (self.param.value, &mut self.param);
                    p.set(from.min(p.max - usual.first * (p.max - p.min)));
                    self.moved = Some((from, p.value));
                }
                let usual = if alone { usual.first } else { usual.second };
                self.depths[kind as usize].unwrap_or(usual)
            }
        };
        self.links[kind as usize] = Some(Link { signal, depth });
    }

    /// Without any connection left, the slider goes back to where it was, unless
    /// it has been moved since.
    fn disconnect(&mut self, kind: Kind, usual: Strengths) {
        let Some(link) = self.links[kind as usize].take() else {
            return;
        };
        // If nobody has chosen this, it can start as it likes next time.
        if link.depth != usual.first {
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
    fn connect_next(&mut self, kind: Kind, usual: Strengths) {
        let all = kind.signals();
        let next = match self.link(kind) {
            None => all.first(),
            Some(l) => all.iter().skip_while(|s| **s != l.signal).nth(1),
        };
        match next {
            Some(signal) => self.connect(*signal, usual),
            None => self.disconnect(kind, usual),
        }
    }

    fn deepen(&mut self, kind: Kind, by: f32) {
        if let Some(link) = &mut self.links[kind as usize] {
            // One from a patch can be stronger than the range, but not get more so.
            let most = link.depth.abs().max(1.0);
            link.depth = (((link.depth + by) * 10.0).round() / 10.0).clamp(-most, most);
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

/// A kind of component, from a shader and the file beside it.
struct Component {
    name: String,
    source: String,
    /// What the file with its title, kind and sliders says. Blank if there is none.
    spec: String,
    /// The last one that went with the shader, which is the one in use.
    good_spec: String,
    /// The same for what your file about it says.
    yours: String,
    good_yours: String,
    /// What is wrong in yours.
    mistakes: Vec<String>,
    title: String,
    is_source: bool,
    /// The amount, then the shader's own.
    params: Vec<Param>,
    /// What was last compiled, whether or not that worked.
    tried: String,
    /// The last version that compiled, which is the one in use.
    working: Option<String>,
    error: Option<String>,
    /// Sliders that the shader does nothing with.
    useless: Option<String>,
}

impl Component {
    fn new(name: String, source: String, spec: String, amount: &Param) -> Self {
        let mut c = Self {
            title: name.clone(),
            name,
            source,
            spec: String::new(),
            good_spec: String::new(),
            yours: String::new(),
            good_yours: String::new(),
            mistakes: Vec::new(),
            is_source: false,
            params: Vec::new(),
            tried: String::new(),
            working: None,
            error: None,
            useless: None,
        };
        c.set_spec(spec);
        // Known now, so that patches can be set up before compiling.
        if Spec::read(&c.spec).is_ok() {
            c.good_spec = c.spec.clone();
        }
        c.lay_out(amount);
        c
    }

    /// A mistake is reported when it is compiled.
    fn set_spec(&mut self, spec: String) {
        if let Ok(spec) = Spec::read(&spec) {
            self.title = spec.title;
            self.is_source = spec.is_source;
        }
        self.spec = spec;
    }

    /// Works out its sliders: those that ship, with what your file says about them.
    /// If that makes no sense at all, the last one that did still counts.
    fn lay_out(&mut self, amount: &Param) {
        let check = |text: &str| sliders(text).map(drop);
        let Ok(shipped) = with_amount(&self.good_spec, amount) else {
            return;
        };
        let laid = match lay(&shipped.text, &self.yours, &check) {
            Ok(laid) => {
                self.good_yours = self.yours.clone();
                self.mistakes = laid.mistakes;
                laid.text
            }
            Err(e) => {
                self.mistakes = vec![e];
                let laid = lay(&shipped.text, &self.good_yours, &check);
                laid.map_or(shipped.text.clone(), |l| l.text)
            }
        };
        if let (Ok(mut params), Ok(shipped)) = (sliders(&laid), sliders(&shipped.text)) {
            for (param, shipped) in params.iter_mut().zip(&shipped) {
                param.compare_to(shipped);
            }
            self.params = params;
        }
    }

    /// What there is to say about sliders that the shader never uses. The speed is
    /// for the clock.
    fn find_useless(&self, params: &[Param]) -> Option<String> {
        let lines = self.source.lines();
        let code: Vec<&str> = lines.filter_map(|l| l.split("//").next()).collect();
        let code = code.join("\n");
        let is_used = |name: &str| {
            code.split("params.").skip(1).any(|after| {
                let rest = after.strip_prefix(name);
                rest.is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
            })
        };
        let useless = params.iter().map(|p| p.name.as_str());
        let useless: Vec<&str> = useless
            .filter(|name| *name != "speed" && !is_used(name))
            .collect();
        let message = format!(
            "{}.toml: the shader never uses {}",
            self.name,
            useless.join(", ")
        );
        (!useless.is_empty()).then_some(message)
    }

    /// The shader's own sliders as they ship, or what is wrong in their file.
    fn read_spec(&self, amount: &Param) -> Result<Vec<Param>, String> {
        let file = format!("{}.toml", self.name);
        if self.spec.trim().is_empty() {
            return Err(format!(
                "{file} is missing, with its title, kind and sliders"
            ));
        }
        let read = || {
            let params = Spec::read(&self.spec)?.params;
            match with_amount(&self.spec, amount)?.mistakes.into_iter().next() {
                Some(mistake) => Err(mistake),
                None => Ok(params),
            }
        };
        read().map_err(|e| format!("{file} {e}"))
    }

    /// Turns "line 90: ..." in the whole shader into the right file and line.
    fn locate(&self, error: &str, common: &str) -> String {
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
        if line > common.lines().count() {
            return format!("{}.toml: {message}", self.name);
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
    /// The patch has it, even while it is out.
    listed: bool,
    tuned: Tuned,
    /// Follows `on` smoothly, from 0 to 1.
    fade: f32,
    /// Fading out before it is taken off the stack.
    leaving: bool,
    phase: f32,
    /// The amount, then the shader's own.
    knobs: Vec<Knob>,
    /// Saved settings that there are no sliders for, perhaps because of a mistake
    /// in the shader. They are kept until there are.
    unplaced: Vec<(String, Setting)>,
}

/// Whether you have set sliders of a component by hand since the start.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tuned {
    No,
    /// In another patch than this one, so it isn't part of this.
    Before,
    Now,
}

impl Slot {
    /// Whether it belongs to the patch even while it is out.
    fn is_kept(&self) -> bool {
        self.listed || self.tuned == Tuned::Now
    }

    fn is_as_it_came(&self) -> bool {
        self.unplaced.is_empty() && self.knobs.iter().all(Knob::is_as_it_came)
    }

    /// Once it is as it came, there is nothing of yours to keep.
    fn notice_tuning(&mut self) {
        self.tuned = match self.is_as_it_came() {
            true => Tuned::No,
            false => Tuned::Now,
        };
    }

    /// The same, but out.
    fn out(self) -> Self {
        Self { on: false, ..self }
    }

    /// How you have tuned it, if you have, for another patch that doesn't use it.
    fn put_away(&self) -> Option<Self> {
        let slot = || Self {
            locked: false,
            listed: false,
            tuned: Tuned::Before,
            ..self.clone().out()
        };
        (self.tuned != Tuned::No && !self.leaving).then(slot)
    }

    /// Follows an edited component: what was moved stays as it is, and the rest goes
    /// to its new default.
    fn adopt(&mut self, component: &Component) {
        self.title = component.title.clone();
        self.is_source = component.is_source;
        let mut old: Vec<Knob> = std::mem::take(&mut self.knobs);
        for param in &component.params {
            let same = old.iter().position(|k| k.param.name == param.name);
            self.knobs.push(match same.map(|i| old.swap_remove(i)) {
                Some(mut knob) => {
                    knob.renew(param.clone());
                    knob
                }
                None => Knob::new(param.clone()),
            });
        }
        for (name, setting) in std::mem::take(&mut self.unplaced) {
            self.put(&name, setting);
        }
    }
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

fn advance(slots: &mut [Slot], levels: &Levels, pace: Pace, time: f32, dt: f32) {
    for slot in slots {
        let step = dt / pace.fade;
        slot.fade = if slot.on {
            (slot.fade + step).min(1.0)
        } else {
            (slot.fade - step).max(0.0)
        };
        for knob in &mut slot.knobs {
            knob.update(levels, pace, time, dt);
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
    /// How everything is set when it starts: what ships, with yours over it.
    pub config: Settings,
    yours: Yours,
    common: String,
    components: Vec<Component>,
    /// Goes up with each component that is compiled.
    shaders: u32,
    slots: Vec<Slot>,
    /// The beat threshold, the patch fade and auto mode, which are the same whatever
    /// is playing.
    shared: [Knob; 3],
    auto: Auto,
    triggers: [Trigger; 3],
    /// The selected trigger, if it isn't a component that is selected.
    trigger: Option<usize>,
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
    /// The patch this began as, how that was saved, and whether the rack has
    /// changed since.
    patch: Option<String>,
    saved: Option<String>,
    changed: bool,
    /// The presets that triggers have changed to, the latest one last.
    played: Vec<String>,
    /// The rack that the last load replaced, and the patch that it was.
    previous: Option<(String, Option<String>)>,
    /// The last safety copy of the rack, and whether there is one of this session.
    kept: String,
    has_session: bool,
    /// Whether the last try to keep something failed.
    keep_failed: bool,
    kept_at: Option<Instant>,
    wish: Option<Wish>,
    ideas: Ideas,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// What the last key did, if that was `0`.
    zero: Option<Zero>,
    disliked: Vec<Disliked>,
    /// Until when the message shows while the controls are closed too.
    news_until: Option<Instant>,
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
    /// The built-in components, updated from the files on disk. Without `files`,
    /// nothing can be saved.
    pub fn load(files: Option<impl Storage + 'static>) -> Self {
        let mut rack = Self::new();
        rack.store = files.map(Store::new);
        rack.look_again();
        rack
    }

    fn new() -> Self {
        let config = Settings::shipped();
        let components = BUILT_IN.map(|(name, source, spec)| {
            Component::new(name.into(), source.into(), spec.into(), &config.amount)
        });
        Self::with(config, components.into())
    }

    fn with(config: Settings, components: Vec<Component>) -> Self {
        let shared = [&config.beat_threshold, &config.patch_fade, &config.auto];
        Self {
            common: COMMON.into(),
            components,
            shaders: 0,
            slots: Vec::new(),
            shared: shared.map(|p| Knob::new(p.clone())),
            auto: Auto::new(),
            triggers: Trigger::all(&config),
            trigger: None,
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
            previous: None,
            kept: String::new(),
            has_session: false,
            keep_failed: false,
            kept_at: None,
            wish: None,
            ideas: Ideas::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            zero: None,
            disliked: Vec::new(),
            news_until: None,
            rng: Rng::new(),
            gallery: None,
            dragging: None,
            message: String::new(),
            picking: None,
            checked: None,
            config,
            yours: Yours::new(),
        }
    }

    /// For tests: the sliders and the settings are always the same, whatever ships.
    /// Any newer components and sliders are there as well.
    #[cfg(test)]
    pub fn fixed() -> Self {
        let parse = |text: &str| text.parse::<toml_edit::DocumentMut>().unwrap();
        let fixed = parse(include_str!("fixtures/sliders.toml"));
        let config = Settings::fixed();
        let components = BUILT_IN.map(|(name, source, spec)| {
            let mut spec = parse(spec);
            let old = fixed.get(name).and_then(|i| i.as_table_like());
            for (slider, was) in old.into_iter().flat_map(|t| t.iter()) {
                if let Some(now) = spec["sliders"].get_mut(slider) {
                    *now = was.clone();
                }
            }
            let (source, spec) = (source.into(), spec.to_string());
            Component::new(name.into(), source, spec, &config.amount)
        });
        Self::with(config, components.into())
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

    /// The starting rack.
    fn starter(&mut self) {
        self.apply(include_str!("starter.toml"))
            .expect("a test reads it");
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
        self.look_again();
        self.compile(renderer);
        self.report_mistakes();
    }

    /// Reads what ships and your own files again.
    fn look_again(&mut self) {
        self.refresh(Path::new(FOLDER));
        if let Some(text) = read(Path::new(SETTINGS)) {
            self.ship_settings(text);
        }
        self.read_yours();
    }

    /// Reads the shader files.
    fn refresh(&mut self, folder: &Path) {
        if let Some(common) = read(&folder.join("common.wgsl")) {
            self.common = common;
        }
        for (name, source, spec) in read_all(&folder.join("components")) {
            match self.components.iter_mut().find(|c| c.name == name) {
                Some(c) => {
                    c.source = source;
                    if let Some(spec) = spec.filter(|s| *s != c.spec) {
                        c.set_spec(spec);
                    }
                }
                None => {
                    let spec = spec.unwrap_or_default();
                    let mut c = Component::new(name, source, spec, &self.config.amount);
                    c.yours = self.yours.about(&c.name);
                    c.lay_out(&self.config.amount);
                    self.components.push(c);
                }
            }
        }
        self.components.sort_by_key(|c| !c.is_source);
    }

    fn compile(&mut self, renderer: &mut Renderer) {
        for i in 0..self.components.len() {
            let c = &mut self.components[i];
            let whole = join(&c.source, &self.common);
            let now = format!("{whole}{}", c.spec);
            if now == c.tried {
                continue;
            }
            let result = c.read_spec(&self.config.amount).and_then(|params| {
                let whole = whole.clone() + &declare(&params);
                match renderer.load_component(&c.name, &whole) {
                    Ok(()) => Ok((params, whole)),
                    Err(e) => Err(c.locate(&e, &self.common)),
                }
            });
            c.tried = now;
            match result {
                Ok((params, whole)) => {
                    c.useless = c.find_useless(&params);
                    c.good_spec = c.spec.clone();
                    c.working = Some(whole);
                    c.error = None;
                    self.shaders += 1;
                    self.lay_out(i);
                }
                Err(e) => c.error = Some(e),
            }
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
        let pace = self.config.pace();
        let triggers = self.triggers.iter_mut().flat_map(|t| &mut t.knobs);
        for knob in self.shared.iter_mut().chain(triggers) {
            knob.update(levels, pace, time, dt);
        }
        if self.in_gallery() {
            self.changes.outgoing.clear();
        }
        self.changes
            .update(dt, |slots| advance(slots, levels, pace, time, dt));
        if let Some(gallery) = &mut self.gallery {
            advance(&mut gallery.slots, levels, pace, time, dt);
            return;
        }
        advance(&mut self.slots, levels, pace, time, dt);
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
            next_id: self.next_id,
            rng: self.rng.split(),
            ..Rack::with(self.config.clone(), components)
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
            listed: false,
            tuned: Tuned::No,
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
            // So that it can be saved as it is now.
            s.listed |= !s.on && s.tuned == Tuned::No && !s.is_as_it_came();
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

    /// Does something to a slider for you, and not for a surprise.
    fn by_hand<T>(&mut self, i: usize, change: impl FnOnce(&mut Knob) -> T) -> T {
        let in_slot = self.trigger.is_none() && self.shared_at(i).is_none();
        let knob = self.knob_at_mut(i);
        let before = knob.clone();
        let result = change(knob);
        if !knob.is_set_like(&before) {
            knob.within = None; // it is about your range now
            if in_slot {
                self.slots[self.selected].notice_tuning();
            }
        }
        result
    }

    /// Which of the shared sliders this is, if it is one.
    fn shared_at(&self, i: usize) -> Option<usize> {
        i.checked_sub(self.knobs() - self.shared.len())
    }

    fn connect_selected(&mut self, kind: Kind) {
        if !self.can_follow() {
            self.message = "this one can't follow anything".into();
        } else {
            let usual = self.config.connect;
            self.by_hand(self.knob, |k| k.connect_next(kind, usual));
            self.picking = Some(kind);
        }
    }

    fn disconnect_selected(&mut self, kind: Kind) {
        let usual = self.config.connect;
        self.message = self.by_hand(self.knob, |knob| {
            let label = knob.param.label.clone();
            match knob.meant(kind).and_then(|k| knob.link(k)) {
                Some(l) => {
                    knob.disconnect(l.signal.kind(), usual);
                    format!("{label} no longer follows {}", l.signal.name())
                }
                None => format!("{label} follows nothing"),
            }
        });
    }

    fn deepen(&mut self, kind: Kind, by: f32) {
        let can = self.can_follow();
        match self.knob_at(self.knob).meant(kind) {
            _ if !can => self.message = "this one can't follow anything".into(),
            Some(kind) => self.by_hand(self.knob, |k| k.deepen(kind, by)),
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
        if !matches!(key.code, KeyCode::Char('0') | KeyCode::Backspace) {
            self.zero = None;
        }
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
        let shift = key.modifiers.shift || key.modifiers.alt;
        let faster = if key.modifiers.control { 5.0 } else { 1.0 };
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
            KeyCode::Char('0') | KeyCode::Backspace => self.press_zero(),
            KeyCode::Char('r') => self.reset_all(),
            KeyCode::Char('D') => self.keep_defaults(false),
            KeyCode::Char('R') => self.keep_defaults(true),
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
            KeyCode::Char('u') if key.modifiers.control => text.clear(),
            KeyCode::Char(c) if !key.modifiers.control && !key.modifiers.alt => {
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
        self.by_hand(self.knob, |k| {
            k.param.set(k.param.value + steps * k.param.step)
        });
    }

    /// Puts every slider of the selected component at its default.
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
        let same = |(a, b): (&Knob, &Knob)| a.is_set_like(b);
        let title = slot.title.clone();
        if slot.knobs.iter().zip(&fresh).all(same) {
            self.message = format!("{title} is at its defaults");
            return;
        }
        self.remember();
        self.slots[self.selected].knobs = fresh;
        self.slots[self.selected].notice_tuning();
        self.message = format!("reset {title}; u undoes it");
    }
}

#[cfg(test)]
mod tests {
    use super::patches::patch_of;
    use super::*;
    use crate::input::KeyModifiers;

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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
        let names = |r: &Rack| {
            let all = [r.column(true), r.column(false)].concat();
            let names = all.iter().map(|i| r.slots[*i].component.clone());
            names.collect::<Vec<_>>()
        };
        r.starter();
        let before = names(&r);
        for patch in ["orb, matrix, twist", "twist, cube"] {
            r.apply(&patch_of(patch)).unwrap();
            assert_eq!(names(&r), before);
        }
        // They are still drawn in the order of the patch.
        r.apply(&patch_of("orb, cube out, matrix")).unwrap();
        let drawn = |r: &Rack| {
            let some = stack(r).into_iter();
            some.filter(|s| ["orb", "cube", "matrix"].contains(s))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(drawn(&r), ["orb", "cube", "matrix"]);
        press(&mut r, KeyCode::Char(']'));
        assert_eq!(drawn(&r), ["cube", "matrix", "orb"]);
        assert!(r.message.contains("after Matrix") && r.slots[r.selected].component == "orb");
        press(&mut r, KeyCode::Char(']'));
        assert!(r.message.contains("nothing") && names(&r) == before);
        press(&mut r, KeyCode::Char('['));
        assert_eq!(drawn(&r), ["cube", "orb", "matrix"]);
        // Removing one goes on with the one that is then in its place.
        press(&mut r, KeyCode::Delete);
        let place = before.iter().position(|n| n == "orb").unwrap();
        assert_eq!(r.slots[r.selected].component, before[place + 1]);
    }

    #[test]
    fn tab_goes_to_what_plays() {
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        r.change_to_text(&patch_of("cube"), None).unwrap();
        assert_eq!(begin(&mut r, "cube"), 3);
        let shared = r.own().len() + 1;
        r.select_knob(shared);
        begin(&mut r, "twist");
        assert_eq!(begin(&mut r, "cube"), 3);
        // While you set a shared one, the patch can change.
        r.select_knob(shared);
        r.change_to_text(&patch_of("orb"), None).unwrap();
        assert_eq!(r.shared_at(r.knob), Some(1));
    }

    #[test]
    fn control_moves_sliders_faster() {
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let pace = Settings::fixed().pace();
        let value = |s: Signal, t| s.value(&Levels::default(), pace, t);
        let waves = |t| [Signal::Wave, Signal::Slow].map(|s| value(s, t));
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

    /// The files as they ship, which the other tests don't depend on.
    #[test]
    fn what_ships_is_complete() {
        let r = Rack::new();
        for c in &r.components {
            let read = c.read_spec(&r.config.amount);
            assert!(read.is_ok() && c.mistakes.is_empty(), "{read:?}");
            assert_eq!(c.find_useless(&read.unwrap()), None);
            let reacts = c.params.iter().any(|p| p.follows != [None; 2]);
            assert!(reacts || c.is_source, "{} never moves", c.name);
        }
        for (name, _, spec) in read_all(&Path::new(FOLDER).join("components")) {
            assert!(spec.is_some(), "{name} has no .toml file");
            assert!(BUILT_IN.iter().any(|c| c.0 == name), "{name} is left out");
        }
    }

    #[test]
    fn an_operator_reacts_from_the_start() {
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
        let r = Rack::fixed();
        let c = &r.components[2];
        let own = c.source.trim_end().lines().count();
        assert_eq!(c.locate("line 3: oops", COMMON), "cube.wgsl line 3: oops");
        assert_eq!(
            c.locate(&format!("line {}: oops", own + 2), COMMON),
            "common.wgsl line 2: oops"
        );
        assert_eq!(c.locate("oops", COMMON), "cube.wgsl: oops");
        assert_eq!(complete(&c.source).lines().nth(own), COMMON.lines().next());

        let dots = "// Dots\nfn point( earlier(".into();
        let c = Component::new("dots".into(), dots, String::new(), &r.config.amount);
        let whole = complete(&c.source);
        let after = format!("line {}: oops", whole.lines().count() + 1);
        assert_eq!(c.locate(&after, COMMON), "dots.toml: oops");
        for (i, line) in whole.lines().enumerate() {
            let error = c.locate(&format!("line {}: oops", i + 1), COMMON);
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
        std::fs::write(file("cube.toml"), "").unwrap();
        std::fs::write(file("mine.wgsl"), "// new").unwrap();
        std::fs::write(file(".#mine.wgsl"), "// temporary").unwrap();
        let mut r = Rack::fixed();
        let find = |r: &Rack, name| {
            let c = r.components.iter().find(|c| c.name == name);
            c.map(|c| (c.title.clone(), c.source.clone(), c.spec.clone()))
                .unwrap()
        };
        let cube = find(&r, "cube");
        r.refresh(&folder);
        assert_eq!(r.components.len(), BUILT_IN.len() + 1);
        assert_eq!(
            (find(&r, "cube"), find(&r, "mine").0),
            (cube, "mine".into())
        );
        let mine = |r: &Rack| {
            let c = r.components.iter().find(|c| c.name == "mine").unwrap();
            (
                c.title.clone(),
                c.is_source,
                c.read_spec(&r.config.amount).err(),
            )
        };
        assert!(mine(&r).2.unwrap().starts_with("mine.toml is missing"));
        let spec = "title = \"My own\"\nkind = \"source\"\nabout = \"new\"\n";
        std::fs::write(file("mine.toml"), spec).unwrap();
        r.refresh(&folder);
        assert_eq!(mine(&r), ("My own".into(), true, None));
        // A mistake leaves it as it was.
        std::fs::write(file("mine.toml"), spec.replace("\"source\"", "source")).unwrap();
        r.refresh(&folder);
        let (title, is_source, error) = mine(&r);
        assert!(title == "My own" && is_source);
        assert!(error.unwrap().starts_with("mine.toml line 2: "));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Needs a GPU, or a software Vulkan driver.
    #[test]
    fn edits_keep_your_settings_and_mistakes_keep_the_picture() {
        let mut renderer = Renderer::new(16, 16).unwrap();
        let mut r = Rack::fixed();
        r.compile(&mut renderer);
        r.fill("cube").unwrap();
        press(&mut r, KeyCode::Down);
        press(&mut r, KeyCode::Right);
        let size = r.slots[0].knobs[1].param.value;
        let good = r.components[2].source.clone();
        r.components[2].source = good.replace("fn part(", "fn prat(");
        r.compile(&mut renderer);
        assert!(r.error().unwrap().contains("wgsl"), "{:?}", r.error());
        r.components[2].source = good;
        let spec = r.components[2].spec.clone();
        for (from, to, want) in [
            ("value = 0.02", "value = 2", "cube.toml line "),
            ("glow ", "glov ", "cube.wgsl line "), // the shader has no such slider
        ] {
            assert!(spec.contains(from));
            r.components[2].set_spec(spec.replace(from, to));
            r.compile(&mut renderer);
            assert!(r.error().unwrap().starts_with(want), "{:?}", r.error());
        }
        r.components[2].set_spec(spec.replace("value = 0.02", "value = 0.05"));
        r.compile(&mut renderer);
        assert_eq!(r.error(), None);
        assert_eq!(
            (
                r.slots[0].knobs[1].param.value,
                r.slots[0].knobs[3].param.value
            ),
            (size, 0.05)
        );
        // Another range changes neither what was set by hand nor how far it moves, but
        // the rest goes to the new default.
        let text = r.to_text();
        let size = "follows = { beat = 0.38 }, within = [0.1, 2] }";
        assert!(text.contains(size), "{text}");
        let narrow = spec.replace("value = 0.02", "value = 0.05");
        let narrow = narrow
            .replace("[0.1, 2]", "[0.1, 0.6]")
            .replace("value = 0.7", "value = 0.5");
        let narrow = narrow.replace("value = 0.6 }", "value = 0.6, follows = { hit = 1 } }");
        r.components[2].set_spec(narrow.replace("beat = 0.38", "beat = 0.2"));
        r.compile(&mut renderer);
        assert_eq!(r.error(), None);
        assert!(r.to_text().contains(size) && r.to_text().contains("hit = 1"));
        press(&mut r, KeyCode::Char('0'));
        let now = "size = { value = 0.5, follows = { beat = 0.2 }, within = [0.1, 0.6] }";
        assert!(r.to_text().contains(now), "{}", r.to_text());
    }

    /// Some components move by going round a short loop, which must not show.
    #[test]
    fn endless_movement_has_no_seam() {
        use crate::audio::Analyser;
        use crate::render::Uniforms;
        let mut renderer = Renderer::new(160, 90).unwrap();
        let mut r = Rack::fixed();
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
        let mut r = Rack::fixed();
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
