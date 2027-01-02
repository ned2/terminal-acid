//! Random patches, small random changes, and undoing them. Each idea is tried
//! out on a tiny hidden picture first, so that duds are never shown.

use std::time::{Instant, SystemTime};

use super::defaults::Spot;
use super::ideas::Wish;
use super::judge::{SHOWN, playing};
use super::patches::to_text;
use super::{Knob, Link, Rack, Signal, Slot, advance, layers};
use crate::audio::{Analyser, BUFFER, Levels, demo_with};
use crate::render::Renderer;
use crate::settings::{Name, Pace, Settings};

/// How often to try again if a mutation changes nothing.
const ATTEMPTS: usize = 20;
const UNDOS: usize = 100;
/// An operator is never mixed in less than this, or it would hardly show.
const FAINTEST: f32 = 0.3;

/// The rack at some point: to go back to, or to change to.
#[derive(Clone)]
pub struct Moment {
    pub slots: Vec<Slot>,
    pub selected: usize,
    /// The patch it began as, and how that was saved.
    pub patch: Option<String>,
    pub saved: Option<String>,
}

/// Something to undo.
#[derive(Clone)]
pub enum Step {
    Patch(Moment),
    /// Only this slider, and how it was.
    Slider(Spot, Box<Knob>),
    /// Only these settings, and what they were.
    Settings(Vec<(Name, f32)>),
}

impl Step {
    /// The rack as it was, unless only a slider was different.
    pub fn patch(&self) -> Option<&Moment> {
        match self {
            Self::Patch(moment) => Some(moment),
            Self::Slider(..) | Self::Settings(_) => None,
        }
    }
}

/// A small random number generator (splitmix64).
pub struct Rng(u64);

impl Rng {
    /// Always the same one in tests, so that a failure can be looked into.
    pub fn new() -> Self {
        if cfg!(test) {
            return Self(1);
        }
        Self(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64),
        )
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Another one that goes its own way.
    pub fn split(&mut self) -> Self {
        Self(self.next())
    }

    /// From 0 up to 1.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// Mostly near 0, and never beyond -1 to 1.
    fn bell(&mut self) -> f32 {
        (self.unit() + self.unit() + self.unit()) / 1.5 - 1.0
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.below(from.len())])
    }
}

/// What is wrong with a patch, if anything.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Dud {
    Dark,
    Washed,
    Frozen,
    Deaf,
    Flashing,
}

impl Rack {
    fn moment(&self) -> Moment {
        Moment {
            slots: self.slots.iter().filter(|s| !s.leaving).cloned().collect(),
            selected: self.selected,
            patch: self.patch.clone(),
            saved: self.saved.clone(),
        }
    }

    /// Makes the next change undoable.
    pub(super) fn remember(&mut self) {
        let moment = self.moment();
        self.remember_step(Step::Patch(moment));
    }

    pub(super) fn remember_step(&mut self, step: Step) {
        self.undo.push(step);
        if self.undo.len() > UNDOS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(super) fn go_back(&mut self) {
        match self.undo.pop() {
            Some(Step::Slider(spot, was)) => match self.swap_slider(&spot, &was) {
                Some((now, shown)) => {
                    self.redo.push(Step::Slider(spot, now));
                    self.message = format!("{shown} again; {} more", self.undo.len());
                }
                None => self.go_back(), // it has gone
            },
            Some(Step::Settings(were)) => {
                let (now, shown) = self.swap_settings(&were);
                self.redo.push(Step::Settings(now));
                self.message = format!("{shown} again; {} more", self.undo.len());
            }
            Some(Step::Patch(m)) => {
                let now = self.moment();
                self.redo.push(Step::Patch(now));
                self.change(m, false);
                let more = self.undo.len();
                let back = self.forgive(&playing(&self.slots));
                if back {
                    self.news_until = Some(Instant::now() + SHOWN);
                }
                let done = if back { "no longer a no" } else { "undone" };
                self.message = format!("{done}; {more} more");
            }
            None => self.message = "nothing to undo".into(),
        }
    }

    pub(super) fn go_forward(&mut self) {
        match self.redo.pop() {
            Some(Step::Slider(spot, was)) => match self.swap_slider(&spot, &was) {
                Some((now, shown)) => {
                    self.undo.push(Step::Slider(spot, now));
                    self.message = format!("{shown} again");
                }
                None => self.go_forward(),
            },
            Some(Step::Settings(were)) => {
                let (now, shown) = self.swap_settings(&were);
                self.undo.push(Step::Settings(now));
                self.message = format!("{shown} again");
            }
            Some(Step::Patch(m)) => {
                let now = self.moment();
                self.undo.push(Step::Patch(now));
                self.change(m, false);
                self.message = "back again".into();
            }
            None => self.message = "nothing to bring back".into(),
        }
    }

    /// The rack with everything else on the lists too, switched off.
    pub(super) fn whole_list(&mut self) -> Vec<Slot> {
        let mut slots: Vec<Slot> = self.slots.iter().filter(|s| !s.leaving).cloned().collect();
        for name in self.in_order() {
            if !self.is_full(&slots) && !slots.iter().any(|s| s.component == name) {
                slots.extend(self.make(&name).map(Slot::out));
            }
        }
        slots.sort_by_key(|s| !s.is_source);
        slots
    }

    /// A random patch around whatever is locked. Everything keeps its place in
    /// the list; only what is switched on changes, and how it is set.
    pub(super) fn surprise(&mut self) -> Vec<Slot> {
        let mut rng = std::mem::replace(&mut self.rng, Rng(0));
        let mut slots = self.whole_list();
        for slot in slots.iter_mut().filter(|s| !s.locked) {
            slot.on = false;
        }

        let busy = self.config[Name::MostPlaying].value as usize;
        let mood = rng.unit(); // one colour to build the others around
        let mut chosen = Vec::new();
        for is_source in [true, false] {
            let kept = slots
                .iter()
                .filter(|s| s.on && s.is_source == is_source)
                .count();
            // Always something new, even when a lot is locked.
            let target = [1, 2, 2, 2, 3, 3][rng.below(6)].max(kept + 1);
            for _ in kept..target {
                let on = |name: &str| slots.iter().any(|s| s.on && s.component == name);
                let ready = |name: &str| {
                    self.components
                        .iter()
                        .any(|c| c.working.is_some() && c.name == name)
                };
                let able: Vec<usize> = (0..slots.len())
                    .filter(|i| {
                        let s = &slots[*i];
                        s.is_source == is_source
                            && !s.locked
                            && !on(&s.component)
                            && ready(&s.component)
                            && self.config.lists(&s.component, is_source)
                    })
                    .collect();
                let full = slots.iter().filter(|s| s.on).count() >= busy;
                let Some(i) = rng.pick(&able).filter(|_| !full) else {
                    break;
                };
                let Some(mut fresh) = self.make(&slots[i].component) else {
                    break;
                };
                fresh.id = slots[i].id;
                fresh.shake(&mut rng, mood, &self.config);
                fresh.listed = true;
                slots[i] = fresh;
                chosen.push(i);
            }
        }
        // One or two sliders land anywhere at all, for something unexpected.
        for _ in 0..1 + rng.below(2) {
            if let Some(i) = rng.pick(&chosen) {
                slots[i].go_wild(&mut rng);
            }
        }
        self.rng = rng;
        slots
    }

    /// The current patch with a few changes of this kind, and what they were.
    pub(super) fn mutate(&mut self, wish: Wish) -> Option<(Vec<Slot>, String)> {
        // Changes can cancel out, such as one component going out and in again, or
        // there are none by chance.
        let playing = |slots: &[Slot]| to_text(slots.iter().filter(|s| s.on && !s.leaving));
        let before = playing(&self.slots);
        (0..ATTEMPTS)
            .filter_map(|_| self.change_some(wish))
            .find(|(slots, _)| playing(slots) != before)
    }

    fn change_some(&mut self, wish: Wish) -> Option<(Vec<Slot>, String)> {
        let (rng, config) = (&mut self.rng, &self.config);
        let mut slots: Vec<Slot> = self.slots.iter().filter(|s| !s.leaving).cloned().collect();
        let mut done: Vec<String> = Vec::new();
        if wish == Wish::Swap {
            done.extend(switch(&mut slots, rng, config));
            return (!done.is_empty()).then(|| (slots, brief(&done)));
        }
        // Without the last kind of change, it stays recognisable.
        let kinds = if wish == Wish::Tweak { 0.8 } else { 1.0 };
        for _ in 0..2 + rng.below(3) {
            let playing: Vec<usize> = (0..slots.len())
                .filter(|i| slots[*i].on && !slots[*i].locked)
                .collect();
            let what = match kinds * rng.unit() {
                x if x < 0.55 => rng.pick(&playing).and_then(|i| slots[i].nudge_some(rng)),
                x if x < 0.80 => rng
                    .pick(&playing)
                    .and_then(|i| slots[i].rewire(rng, config)),
                _ => switch(&mut slots, rng, config),
            };
            done.extend(what.filter(|w| !done.contains(w)));
        }
        (!done.is_empty()).then(|| (slots, brief(&done)))
    }
}

/// As many of the changes as fit on one line of the sidebar.
fn brief(done: &[String]) -> String {
    const ROOM: usize = 32;
    let mut text = done[0].clone();
    for (i, what) in done.iter().enumerate().skip(1) {
        if text.chars().count() + what.chars().count() + 2 > ROOM {
            return format!("{text} +{} more", done.len() - i);
        }
        text += &format!(", {what}");
    }
    text
}

/// Brings a component in, or takes one out.
fn switch(slots: &mut [Slot], rng: &mut Rng, config: &Settings) -> Option<String> {
    let on = slots.iter().filter(|s| s.on).count();
    let sources = slots.iter().filter(|s| s.on && s.is_source).count();
    let busy = config[Name::MostPlaying].value as usize;
    let bring_in = on < 3 || (on < busy && rng.chance(0.5));
    let able = |bring_in: bool| -> Vec<usize> {
        let able = |i: &usize| {
            let s = &slots[*i];
            let able = match bring_in {
                true => config.lists(&s.component, s.is_source),
                false => !s.is_source || sources > 1,
            };
            able && !s.locked && s.on != bring_in
        };
        (0..slots.len()).filter(able).collect()
    };
    // The other way round if there is nothing to bring in, or to take out.
    let full = on >= busy;
    let (bring_in, i) = match rng.pick(&able(bring_in)) {
        Some(i) => (bring_in, i),
        None if full => return None,
        None => (!bring_in, rng.pick(&able(!bring_in))?),
    };
    slots[i].on = bring_in;
    if !bring_in && !slots[i].is_kept() {
        // Or it would come back later as this patch had it.
        slots[i].knobs.iter_mut().for_each(Knob::reset);
    }
    Some(format!(
        "{} {}",
        slots[i].title,
        if bring_in { "in" } else { "out" }
    ))
}

impl Slot {
    /// Takes the place of `now`, and reaches its own settings in about `over`
    /// seconds.
    pub fn carry_on_from(&mut self, now: &Slot, over: f32) {
        self.id = now.id;
        self.fade = now.fade;
        self.phase = now.phase;
        self.stop_gliding();
        for knob in &mut self.knobs {
            knob.rate = 3.0 / over.max(0.01);
            // Nothing to see while it is out, so it can jump.
            knob.glide_from = now
                .knobs
                .iter()
                .find(|k| k.param.name == knob.param.name)
                .map(|k| k.live)
                .filter(|_| now.fade > 0.0 && over > 0.0);
        }
    }

    pub fn stop_gliding(&mut self) {
        for knob in &mut self.knobs {
            knob.glide_from = None;
            knob.behind = 0.0;
        }
    }

    /// Random settings, not too far from the usual ones.
    fn shake(&mut self, rng: &mut Rng, mood: f32, config: &Settings) {
        for knob in &mut self.knobs[1..] {
            let p = &mut knob.param;
            if p.name == "hue" {
                // Related colours look better than any old ones.
                let away = rng.pick(&[0.0, 0.0, 0.1, -0.1, 0.33, 0.5]).unwrap();
                p.set(p.min + (mood + away + 0.03 * rng.bell()).rem_euclid(1.0) * (p.max - p.min));
            } else if rng.chance(0.5) {
                p.set(p.value + rng.bell() * 0.45 * (p.max - p.min));
            }
        }
        if !self.is_source && rng.chance(0.35) {
            // Let some of the picture through as it was.
            self.knobs[0]
                .param
                .set(FAINTEST + rng.unit() * (0.9 - FAINTEST));
        }
        if rng.chance(0.4) {
            self.rewire(rng, config);
        }
    }

    /// Puts one slider anywhere in its range.
    fn go_wild(&mut self, rng: &mut Rng) {
        let able: Vec<usize> = (1..self.knobs.len())
            .filter(|i| self.knobs[*i].param.name != "hue")
            .collect();
        if let Some(i) = rng.pick(&able) {
            let p = &mut self.knobs[i].param;
            p.set(p.min + rng.unit() * (p.max - p.min));
        }
    }

    /// Moves a few sliders a little.
    fn nudge_some(&mut self, rng: &mut Rng) -> Option<String> {
        // Sources are always at full strength, but operators can be mixed.
        let first = usize::from(self.is_source);
        let mut names = Vec::new();
        for _ in 0..1 + rng.below(2) {
            let i = first + rng.below(self.knobs.len() - first);
            let knob = self.knobs.get_mut(i)?;
            knob.within = None;
            let p = &mut knob.param;
            let before = p.value;
            let push = rng.bell();
            // At least a step, or nothing would happen.
            let by = (push * 0.35 * (p.max - p.min))
                .abs()
                .max(p.step)
                .copysign(push);
            p.set(before + by);
            if p.value == before {
                p.set(before - by); // it was at the end
            }
            if i == 0 {
                p.set(p.value.max(FAINTEST));
            }
            if !names.contains(&p.label) {
                names.push(p.label.clone());
            }
        }
        Some(format!(
            "{}: {}",
            self.title,
            names.join(" & ").to_lowercase()
        ))
    }

    /// Changes what a slider follows, or how strongly.
    fn rewire(&mut self, rng: &mut Rng, config: &Settings) -> Option<String> {
        let able: Vec<usize> = (1..self.knobs.len()).collect();
        let linked: Vec<usize> = able
            .iter()
            .copied()
            .filter(|i| self.knobs[*i].links != [None; 2])
            .collect();
        let links = self.knobs.iter().flat_map(|k| k.links).flatten().count();
        let i = if rng.chance(0.6) {
            rng.pick(&linked).or(rng.pick(&able))
        } else {
            rng.pick(&able)
        }?;
        // Never leave a component with no connection at all.
        let spare = links > 1;
        let knob = &mut self.knobs[i];
        knob.within = None;
        let depth = |rng: &mut Rng| {
            let d = 0.2 + 0.1 * rng.below(4) as f32;
            if rng.chance(0.25) { -d } else { d }
        };
        // Only you can make a slider follow two things. If it does, this is about
        // one of them, and what comes instead is of the same kind.
        let followed: Vec<Link> = knob.links.into_iter().flatten().collect();
        match rng.pick(&followed) {
            Some(l) if spare && rng.chance(0.3) => knob.disconnect(l.signal.kind(), config.connect),
            Some(l) => {
                let fits = |s: &Signal| s.kind() == l.signal.kind() && *s != l.signal;
                let others: Vec<Signal> = config.signals.iter().copied().filter(fits).collect();
                let other = rng.pick(&others).filter(|_| rng.chance(0.5));
                knob.links[l.signal.kind() as usize] = Some(match other {
                    Some(signal) => Link { signal, ..l },
                    None => Link {
                        depth: depth(rng),
                        ..l
                    },
                });
            }
            None => {
                let signal = rng.pick(&config.signals)?;
                let depth = depth(rng);
                knob.links[signal.kind() as usize] = Some(Link { signal, depth });
            }
        }
        let names: Vec<_> = knob
            .links
            .iter()
            .flatten()
            .map(|l| l.signal.name())
            .collect();
        let now = if names.is_empty() {
            "nothing".to_owned()
        } else {
            names.join(" & ")
        };
        Some(format!(
            "{} {} ← {now}",
            self.title,
            knob.param.label.to_lowercase()
        ))
    }
}

pub const SMALL: (u32, u32) = (64, 36);
/// Seconds that an idea for `g` or `m` plays for.
pub const GLIMPSE: f32 = 1.6;
/// Quiet enough that only the kicks are beats: two a second, as in most music.
/// With more, anything that pulses would count as flashing.
const HATS: f32 = 0.03;

/// Plays a patch on a tiny picture, and returns the frames. The start is left
/// out, while trails build up.
fn film(
    renderer: &mut Renderer,
    slots: &[Slot],
    pace: Pace,
    sound: bool,
    fps: usize,
    seconds: f32,
    go_on: &dyn Fn() -> bool,
) -> Option<Vec<Vec<u8>>> {
    let mut slots: Vec<Slot> = slots
        .iter()
        .filter(|s| s.on)
        .cloned()
        .map(|s| Slot { fade: 1.0, ..s })
        .collect();
    slots.iter_mut().for_each(Slot::stop_gliding);
    renderer.at_size(SMALL, |renderer| {
        let mut analyser = Analyser::new();
        analyser.beats.tempo.set_bar(pace.bar);
        let mut samples = vec![0.0; BUFFER];
        let mut film = Vec::new();
        let dt = 1.0 / fps as f32;
        for i in 0..(fps as f32 * seconds).round() as usize {
            if !go_on() {
                return None;
            }
            let time = i as f32 * dt;
            if sound {
                demo_with(time, HATS, &mut samples);
            }
            let levels: Levels = analyser.update(&samples, dt);
            advance(&mut slots, &levels, pace, time, dt);
            let u = crate::render::Uniforms::new(SMALL, time, dt, levels, analyser.scroll);
            let mut pixels = Vec::new();
            renderer
                .frame_layers(&u, &analyser, &layers(&slots), &mut pixels)
                .ok()?;
            if i >= fps * 2 / 5 {
                film.push(pixels);
            }
        }
        Some(film)
    })
}

/// Tries a patch out, once with a beat and once in silence, and returns the
/// frames of the first at 60 a second. If it should not go on, the answer means
/// nothing.
pub fn audition(
    renderer: &mut Renderer,
    slots: &[Slot],
    pace: Pace,
    seconds: f32,
    go_on: &dyn Fn() -> bool,
) -> Result<Vec<Vec<u8>>, Dud> {
    let film60 = film(renderer, slots, pace, true, 60, seconds, go_on).unwrap_or_default();
    if film60.is_empty() {
        return Err(Dud::Dark); // it could not be drawn
    }
    // Every other frame is enough for everything but flashing.
    let loud: Vec<&Vec<u8>> = film60.iter().step_by(2).collect();

    let difference = |a: &[u8], b: &[u8]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(*b) as f32)
            .sum::<f32>()
            / (a.len() as f32 * 0.75)
    };
    // The share of pixels for which something holds, over the whole film.
    let share = |test: &dyn Fn(&[u8]) -> bool| {
        let hits: usize = loud
            .iter()
            .map(|f| f.chunks(4).filter(|p| test(&p[..3])).count())
            .sum();
        hits as f32 / (loud.len() as u32 * SMALL.0 * SMALL.1) as f32
    };
    let average = |pairs: &mut dyn Iterator<Item = f32>| pairs.sum::<f32>() / loud.len() as f32;

    let lit = share(&|p| p.iter().any(|c| *c > 40));
    let white = share(&|p| p.iter().all(|c| *c > 200));
    let full = share(&|p| p.iter().any(|c| *c > 225));
    if lit < 0.05 {
        return Err(Dud::Dark);
    } else if white > 0.3 || full > 0.75 {
        return Err(Dud::Washed);
    } else if average(&mut loud.windows(2).map(|w| difference(w[0], w[1]))) < 0.5 {
        return Err(Dud::Frozen);
    } else if flashes(&film60, 60) {
        return Err(Dud::Flashing);
    }
    let quiet = film(renderer, slots, pace, false, 30, seconds, go_on).unwrap_or_default();
    let hearing = average(&mut loud.iter().zip(&quiet).map(|(a, b)| difference(a, b)));
    if hearing < 1.5 {
        return Err(Dud::Deaf);
    }
    Ok(film60)
}

/// Whether a large enough part of the picture flashes more than three times in
/// any second. This follows the limits in WCAG 2.2 (general and red flashes),
/// but on a tiny picture and with one test sound, so it is no guarantee. What
/// counts depends a lot on the details here.
pub fn flashes(film: &[Vec<u8>], fps: usize) -> bool {
    /// Pixels on each side of a cell, which counts as one spot.
    const CELL: usize = 4;
    const WIDE: usize = SMALL.0 as usize / CELL;
    const HIGH: usize = SMALL.1 as usize / CELL;
    // A flash is a change and a change back.
    const CHANGES: usize = 7;
    // The limit is a quarter of any area a third of the screen wide and high.
    const AREA: (usize, usize) = (5, 3);
    const SPOTS: usize = 4;

    let linear: Vec<f32> = (0..256)
        .map(|c| c as f32 / 255.0)
        .map(|c| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect();
    // For each cell, how its brightness and its strong red go over time.
    let mut light = vec![Vec::new(); WIDE * HIGH];
    let mut red = light.clone();
    for frame in film {
        let mut sums = [(0.0, 0.0); WIDE * HIGH];
        for (i, p) in frame.chunks(4).enumerate() {
            let (x, y) = (i % SMALL.0 as usize, i / SMALL.0 as usize);
            let [r, g, b] = [0, 1, 2].map(|c| linear[p[c] as usize]);
            let sum = &mut sums[y / CELL * WIDE + x / CELL];
            sum.0 += 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if r >= 0.8 * (r + g + b) {
                sum.1 += (r - g - b).max(0.0);
            }
        }
        let pixels = (CELL * CELL) as f32;
        for (i, (l, r)) in sums.iter().enumerate() {
            light[i].push(l / pixels);
            red[i].push(r / pixels);
        }
    }
    [(light, 0.1), (red, 20.0 / 320.0)]
        .iter()
        .any(|(cells, step)| {
            let turns: Vec<Vec<i8>> = cells.iter().map(|c| turns(c, *step)).collect();
            (0..=HIGH - AREA.1).any(|y| {
                (0..=WIDE - AREA.0).any(|x| {
                    let spots: Vec<&Vec<i8>> = (0..AREA.1)
                        .flat_map(|j| (0..AREA.0).map(move |i| (y + j) * WIDE + x + i))
                        .map(|i| &turns[i])
                        .collect();
                    // Only spots that change in the same frame make a flash. Things
                    // that move past change one spot after another.
                    let together =
                        |t: usize, way: i8| spots.iter().filter(|s| s[t] == way).count() >= SPOTS;
                    let mut found: Vec<usize> = Vec::new();
                    let mut last = 0;
                    for t in 0..film.len() {
                        if let Some(way) = [1, -1]
                            .into_iter()
                            .find(|way| *way != last && together(t, *way))
                        {
                            found.push(t);
                            last = way;
                        }
                    }
                    found.windows(CHANGES).any(|w| w[CHANGES - 1] - w[0] < fps)
                })
            })
        })
}

/// For each frame, 1 if the value has turned and risen by at least `step`, -1
/// if it has turned and fallen, and otherwise 0.
fn turns(values: &[f32], step: f32) -> Vec<i8> {
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    let mut way = 0;
    let turn = |v: f32| {
        // Between two very bright shades, it doesn't count.
        let turned = if way != 1 && v - low >= step && low < 0.8 {
            1
        } else if way != -1 && high - v >= step && v < 0.8 {
            -1
        } else {
            0
        };
        if turned != 0 {
            way = turned;
        }
        low = if way == 1 || turned != 0 {
            v
        } else {
            low.min(v)
        };
        high = if way == -1 || turned != 0 {
            v
        } else {
            high.max(v)
        };
        turned
    };
    values.iter().copied().map(turn).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{KeyCode, KeyEvent, KeyModifiers};

    /// What is wrong with a patch, from a glimpse of it.
    fn judge(renderer: &mut Renderer, slots: &[Slot]) -> Option<Dud> {
        audition(renderer, slots, Settings::fixed().pace(), GLIMPSE, &|| true).err()
    }

    fn rack(names: &str) -> (Rack, Renderer) {
        set_up(Rack::fixed(), names)
    }

    fn set_up(mut r: Rack, names: &str) -> (Rack, Renderer) {
        let mut renderer = Renderer::new(320, 180).unwrap();
        r.compile(&mut renderer);
        r.fill(names).unwrap();
        r.rng = Rng(7);
        settle(&mut r);
        (r, renderer)
    }

    fn settle(r: &mut Rack) {
        let quiet = Levels::default();
        (0..60).for_each(|_| r.update(&quiet, 0.0, 1.0 / 60.0));
    }

    fn press(r: &mut Rack, c: char) {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(r.play(key) || r.key(key));
        r.grant();
        while r.wish.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(1));
            r.grant();
        }
        settle(r);
    }

    #[test]
    fn duds_are_recognised() {
        let (mut r, mut renderer) = rack("hexagons,cube");
        assert_eq!(judge(&mut renderer, &r.slots), None);
        assert_eq!(judge(&mut renderer, &[]), Some(Dud::Dark));
        r.slots[1].knobs[0].param.value = 0.0; // the cube is invisible
        r.slots[0].knobs[0].param.value = 0.0;
        assert_eq!(judge(&mut renderer, &r.slots), Some(Dud::Dark));
        let (mut r, _) = rack("cube");
        r.slots[0].knobs[1].links = [None; 2];
        assert_eq!(judge(&mut renderer, &r.slots), Some(Dud::Deaf));
        r.slots[0].knobs[2].param.value = 0.0; // no spin
        assert_eq!(judge(&mut renderer, &r.slots), Some(Dud::Frozen));
        assert_eq!(renderer.size(), (320, 180)); // it tidied up
    }

    #[test]
    fn every_set_of_glyphs_shows_and_moves() {
        let (mut r, mut renderer) = rack("glyphs");
        let mut pictures = std::collections::BTreeSet::new();
        for set in 0..=6 {
            r.slots[0].knobs[1].param.set(set as f32);
            for count in [1.0, 7.0, 40.0] {
                r.slots[0].knobs[2].param.set(count);
                let film = audition(&mut renderer, &r.slots, r.config.pace(), GLIMPSE, &|| true);
                let film = film.unwrap_or_else(|e| panic!("{set}, {count}: {e:?}"));
                assert!(pictures.insert(film.last().unwrap().clone()), "{set}");
            }
        }
    }

    /// Flying too fast makes the walls flash past, and light that changes all at
    /// once on the beat is no better.
    #[test]
    fn components_are_calm_until_you_change_them() {
        for names in [
            "city",
            "seraph,city",
            "hexagons,shaft",
            "matrix,shaft",
            "tesseract",
            "lasers",
            "lasers,kaleidoscope",
            "jellyfish",
            "omen",
            "murmuration",
            "city,flood",
            "starfield,mosaic",
            "city,hologram",
            "starfield,hologram",
            "city,slitscan",
            "starfield,slitscan",
            "city,relief",
            "hexagons,relief",
        ] {
            let (r, mut renderer) = set_up(Rack::new(), names);
            let film = audition(&mut renderer, &r.slots, r.config.pace(), 5.0, &|| true);
            assert!(film.is_ok(), "{names}: {:?}", film.err());
        }
    }

    #[test]
    fn the_test_sound_has_two_beats_a_second() {
        let mut analyser = Analyser::new();
        let mut samples = vec![0.0; BUFFER];
        let mut beats = 0.0;
        for i in 0..600 {
            demo_with(i as f32 / 60.0, HATS, &mut samples);
            beats = analyser.update(&samples, 1.0 / 60.0).beats;
        }
        assert!((18.0..=21.0).contains(&beats), "{beats}");
    }

    #[test]
    fn flashing_is_measured_in_places() {
        // Paints a second of film: is this pixel lit in this frame?
        let paint = |lit: &dyn Fn(usize, usize, usize) -> bool, colour: [u8; 4]| -> Vec<Vec<u8>> {
            let (w, h) = (SMALL.0 as usize, SMALL.1 as usize);
            let frame = |t| {
                (0..w * h)
                    .flat_map(|i| {
                        if lit(t, i % w, i / w) {
                            colour
                        } else {
                            [0, 0, 0, 255]
                        }
                    })
                    .collect()
            };
            (0..72).map(frame).collect()
        };
        let white = [255; 4];
        let blink = |t: usize, hz: usize| (t * hz * 2 / 60).is_multiple_of(2);
        assert!(flashes(&paint(&|t, _, _| blink(t, 5), white), 60));
        assert!(!flashes(&paint(&|t, _, _| blink(t, 2), white), 60));
        // The two halves take turns, so the average never changes.
        assert!(flashes(
            &paint(&|t, x, _| blink(t, 5) == (x < 32), white),
            60
        ));
        assert!(!flashes(
            &paint(&|t, x, y| blink(t, 10) && x < 4 && y < 8, white),
            60
        )); // too small
        assert!(!flashes(
            &paint(&|t, _, _| blink(t, 5), [60, 60, 60, 255]),
            60
        )); // too faint
        assert!(flashes(
            &paint(&|t, _, _| blink(t, 5), [140, 0, 0, 255]),
            60
        )); // but not if it's red
        assert!(!flashes(&paint(&|_, x, _| x < 32, white), 60));
    }

    #[test]
    fn surprises_keep_what_is_locked() {
        let (mut r, _) = rack("cube,twist,orb");
        r.select(1, true);
        press(&mut r, ' '); // the orb goes out
        r.select(0, true);
        press(&mut r, 'k');
        let cube = to_text([&r.slots[0]]);
        press(&mut r, 'g'); // lists everything
        let list = |r: &Rack| {
            r.slots
                .iter()
                .map(|s| s.component.clone())
                .collect::<Vec<_>>()
        };
        let (order, selected) = (list(&r), r.selected);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..12 {
            press(&mut r, 'g');
            press(&mut r, 'm');
            assert_eq!((list(&r), r.selected), (order.clone(), selected)); // nothing moves
            let text = r.to_text();
            assert!(text.contains(&cube), "{text}");
            assert!(seen.insert(text), "the same twice");
            let on: Vec<_> = r.slots.iter().filter(|s| s.on).collect();
            assert!(on.len() <= 6 && on[0].is_source, "nothing to operate on");
            assert!(
                r.components
                    .iter()
                    .all(|c| r.slots.iter().any(|s| s.component == c.name))
            );
        }
    }

    #[test]
    fn mutating_changes_a_little_and_undo_goes_back() {
        let (mut r, _) = rack("hexagons,cube,twist,trails");
        let mut before = vec![r.to_text()];
        for _ in 0..15 {
            press(&mut r, 'm');
            assert!(!r.message.is_empty());
            before.push(r.to_text());
        }
        let last = before.pop().unwrap();
        let changed = before.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(changed >= 13, "{changed}");
        for text in before.iter().rev() {
            press(&mut r, 'u');
            assert_eq!(r.to_text(), *text);
        }
        press(&mut r, 'u'); // there is no more
        assert_eq!(r.to_text(), before[0]);
        for _ in 0..15 {
            press(&mut r, 'U');
        }
        assert_eq!(r.to_text(), last);
    }

    #[test]
    fn a_mutation_always_changes_something() {
        let (mut r, _) = rack("cube,twist");
        let text = |slots: &[Slot]| to_text(slots);
        let before = text(&r.slots);
        let (mut lone, _) = rack("cube");
        r.rng = Rng(12);
        let (same, said) = r.change_some(Wish::Mutate).unwrap();
        assert_eq!(
            (text(&same), &*said),
            (before.clone(), "Twist out, Twist in")
        );
        for seed in 1..2000 {
            r.rng = Rng(seed);
            for wish in [Wish::Mutate, Wish::Tweak, Wish::Swap] {
                let (slots, _) = r.mutate(wish).unwrap();
                assert_ne!(text(&slots), before, "{seed} {wish:?}");
            }
            lone.rng = Rng(seed);
            assert!(lone.mutate(Wish::Mutate).is_some(), "{seed}");
        }
    }

    #[test]
    fn tweaks_keep_the_components_and_swaps_keep_the_rest() {
        let (mut r, _) = rack("hexagons,cube,twist,trails,terrain");
        r.slots[1].locked = true;
        let on = |slots: &[Slot]| slots.iter().map(|s| s.on).collect::<Vec<_>>();
        let sliders = |slots: &[Slot]| {
            let mut all = slots.to_vec();
            all.iter_mut().for_each(|s| s.on = true);
            to_text(&all)
        };
        for _ in 0..40 {
            let before = r.slots.clone();
            let (tweaked, _) = r.mutate(Wish::Tweak).unwrap();
            assert_eq!(on(&tweaked), on(&before));
            assert_eq!(to_text([&tweaked[1]]), to_text([&before[1]]));
            let (swapped, _) = r.mutate(Wish::Swap).unwrap();
            assert_eq!(sliders(&swapped), sliders(&before));
            let changed = on(&swapped).into_iter().zip(on(&before));
            assert_eq!(changed.filter(|(a, b)| a != b).count(), 1);
            assert!(swapped[1].on && swapped.iter().any(|s| s.on && s.is_source));
            r.slots = swapped;
        }
        r.slots.iter_mut().for_each(|s| s.locked = true);
        for wish in [Wish::Mutate, Wish::Tweak, Wish::Swap] {
            assert!(r.mutate(wish).is_none());
        }
    }

    #[test]
    fn locked_things_do_not_mutate() {
        let (mut r, _) = rack("hexagons,cube,twist");
        for i in 0..2 {
            r.select(i, true);
            press(&mut r, 'k');
        }
        let locked = |r: &Rack| {
            let kept: Vec<_> = r.slots.iter().filter(|s| s.locked).cloned().collect();
            let mut only = Rack::fixed();
            only.slots = kept;
            only.to_text()
        };
        let before = locked(&r);
        (0..20).for_each(|_| press(&mut r, 'm'));
        assert_eq!(locked(&r), before);
        r.slots.retain(|s| s.locked);
        press(&mut r, 'm');
        assert!(r.message.contains("locked"));
    }

    #[test]
    fn mutating_keeps_to_one_connection_unless_you_made_two() {
        let (mut r, _) = rack("cube");
        let mut rng = Rng::new();
        let slot = &mut r.slots[0];
        for _ in 0..300 {
            slot.rewire(&mut rng, &Settings::fixed());
            let two = |k: &super::super::Knob| k.links.iter().flatten().count() == 2;
            assert!(!slot.knobs.iter().any(two));
        }
        let before = [(Signal::Bar, 0.3), (Signal::Bass, 0.3)];
        let before = before.map(|(signal, depth)| Some(Link { signal, depth }));
        let (mut changed, mut gone) = ([false; 2], [false; 2]);
        for _ in 0..300 {
            slot.knobs.iter_mut().for_each(|k| k.links = [None; 2]);
            slot.knobs[1].links = before;
            slot.rewire(&mut rng, &Settings::fixed());
            let now = slot.knobs[1].links;
            let others = now.iter().zip(&before).filter(|(a, b)| a != b);
            assert!(others.count() <= 1);
            for (i, l) in now.iter().enumerate() {
                gone[i] |= l.is_none();
                changed[i] |= l.is_some_and(|l| Some(l.signal) != before[i].map(|b| b.signal));
                assert!(l.is_none_or(|l| l.signal.kind() as usize == i));
            }
        }
        assert_eq!((changed, gone), ([true; 2], [true; 2]));
    }

    #[test]
    fn removing_and_loading_can_be_undone() {
        let (mut r, _) = rack("cube,twist");
        let before = r.to_text();
        r.key(KeyEvent::from(KeyCode::Delete));
        settle(&mut r);
        assert_eq!(r.slots.len(), 1);
        press(&mut r, 'u');
        assert_eq!(r.to_text(), before);
    }

    #[test]
    fn resetting_a_component_can_be_undone() {
        let (mut r, _) = rack("cube,twist");
        let fresh = r.to_text();
        press(&mut r, 'r');
        assert!(r.undo.is_empty()); // there was nothing to do
        r.slots[1].knobs[0].param.value = 0.5; // the twist, which isn't selected
        let twisted = r.to_text();
        r.slots[0].locked = true;
        r.slots[0].knobs[1].param.value = 0.3;
        r.slots[0].knobs[1].links = [None; 2];
        let before = r.to_text();
        r.select(0, true);
        press(&mut r, 'r');
        assert!(r.slots[0].locked);
        r.slots[0].locked = false;
        assert_eq!(r.to_text(), twisted);
        assert_ne!(twisted, fresh);
        press(&mut r, 'u');
        assert_eq!(r.to_text(), before);
    }

    #[test]
    fn surprises_range_widely_but_operators_always_show() {
        let (mut r, _) = rack("hexagons");
        let (mut far, mut mixed) = (0, 0);
        for _ in 0..200 {
            for s in r.surprise().iter().filter(|s| s.on) {
                let amount = s.knobs[0].param.value;
                assert!(if s.is_source {
                    amount == 1.0
                } else {
                    amount >= FAINTEST
                });
                mixed += usize::from(amount < 1.0);
                let away = |k: &super::super::Knob| {
                    (k.param.value - k.param.default).abs() / (k.param.max - k.param.min)
                };
                far += s.knobs[1..]
                    .iter()
                    .filter(|k| k.param.name != "hue" && away(k) > 0.46)
                    .count();
            }
        }
        assert!(far > 20 && mixed > 60, "{far} {mixed}");
        let mut slot = r.make("twist").unwrap();
        let mut moved = false; // it may well end up back at the top
        for _ in 0..500 {
            slot.nudge_some(&mut r.rng);
            assert!(slot.knobs[0].param.value >= FAINTEST);
            moved |= slot.knobs[0].param.changed();
        }
        assert!(moved);
    }

    /// Prints how often ideas are rejected, and how long they take.
    #[test]
    fn most_ideas_are_good() {
        let (mut r, mut renderer) = rack("hexagons,cube,trails");
        let mut counts = std::collections::BTreeMap::new();
        let begun = std::time::Instant::now();
        const N: usize = 60;
        for _ in 0..N {
            let slots = r.surprise();
            *counts.entry(judge(&mut renderer, &slots)).or_insert(0) += 1;
        }
        let slots = r.surprise();
        assert!(
            slots.iter().any(|s| s.on && s.is_source) && slots.iter().any(|s| s.on && !s.is_source)
        );
        println!(
            "ideas: {counts:?}, {:.1} ms each",
            begun.elapsed().as_secs_f32() * 1000.0 / N as f32
        );
        assert!(counts[&None] > N / 3);
    }
}
