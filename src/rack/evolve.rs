//! Random patches, small random changes, and undoing them. Each idea is tried
//! out on a tiny hidden picture first, so that duds are never shown.

use std::time::{Instant, SystemTime};

use super::{Link, MAX_SLOTS, Rack, Signal, Slot, advance, layers};
use crate::audio::{Analyser, BUFFER, Levels, demo_with};
use crate::render::Renderer;

/// Give up looking for something good after this many tries...
const TRIES: usize = 12;
/// ...or this many seconds, as the picture stands still meanwhile.
const PATIENCE: f32 = 0.3;
/// Always this many, however slow the machine: most ideas are good, so it's rare
/// for them all to be rejected.
const FEWEST_TRIES: usize = 3;
const UNDOS: usize = 100;
/// At most this many components play at once after a change.
const BUSY: usize = 6;
/// An operator is never mixed in less than this, or it would hardly show.
const FAINTEST: f32 = 0.3;

/// Something asked for with a key, done when the renderer is at hand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    Surprise,
    Vary,
}

/// The rack at some point, to go back to.
pub struct Moment {
    slots: Vec<Slot>,
    selected: usize,
    patch: Option<String>,
    saved: Option<String>,
}

/// A small random number generator (splitmix64).
pub struct Rng(u64);

impl Rng {
    pub fn new() -> Self {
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
        self.undo.push(moment);
        if self.undo.len() > UNDOS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(super) fn go_back(&mut self) {
        match self.undo.pop() {
            Some(m) => {
                let now = self.moment();
                self.redo.push(now);
                self.restore(m);
                self.message = format!("undone; {} more", self.undo.len());
            }
            None => self.message = "nothing to undo".into(),
        }
    }

    pub(super) fn go_forward(&mut self) {
        match self.redo.pop() {
            Some(m) => {
                let now = self.moment();
                self.undo.push(now);
                self.restore(m);
                self.message = "back again".into();
            }
            None => self.message = "nothing to bring back".into(),
        }
    }

    fn restore(&mut self, m: Moment) {
        self.install(m.slots);
        self.select(m.selected.min(self.slots.len().saturating_sub(1)), true);
        self.patch = m.patch;
        self.saved = m.saved;
    }

    /// Moves smoothly to these components. Ones that are already playing carry
    /// on from where they are.
    fn install(&mut self, slots: Vec<Slot>) {
        let mut now = std::mem::take(&mut self.slots);
        for mut slot in slots {
            match now.iter().position(|s| s.id == slot.id) {
                Some(i) => slot.carry_on_from(&now.remove(i)),
                None => slot.fade = 0.0,
            }
            self.slots.push(slot);
        }
        for slot in &mut now {
            slot.on = false;
            slot.leaving = true;
        }
        self.slots.append(&mut now);
        self.sort();
    }

    /// Does what was asked for since the last frame.
    pub fn grant(&mut self, renderer: &mut Renderer) {
        self.next_pair(renderer);
        if self.on_stage() {
            return;
        }
        let Some(wish) = self.wish.take() else { return };
        let begun = Instant::now();
        for tried in 1..=TRIES {
            let (slots, message) = match wish {
                Wish::Surprise => (self.surprise(), String::new()),
                Wish::Vary => match self.vary() {
                    Some(changed) => changed,
                    None => {
                        self.message = "nothing to vary: it's all locked or out".into();
                        return;
                    }
                },
            };
            if judge(renderer, &slots).is_none() {
                self.remember();
                self.install(slots);
                self.message = message;
                if wish == Wish::Surprise {
                    // It's a new thing, so saving asks for a new name.
                    self.patch = None;
                    self.saved = None;
                    self.changed = false;
                    self.message = "u goes back   k keeps the selected one".into();
                }
                self.select(self.selected.min(self.slots.len().saturating_sub(1)), false);
                return;
            }
            if tried >= FEWEST_TRIES && begun.elapsed().as_secs_f32() > PATIENCE {
                break;
            }
        }
        self.message = "no good ideas that time; try again".into();
    }

    /// A random patch that isn't a dud.
    pub(super) fn good_surprise(&mut self, renderer: &mut Renderer) -> Option<Vec<Slot>> {
        (0..TRIES)
            .map(|_| self.surprise())
            .find(|slots| judge(renderer, slots).is_none())
    }

    /// A random patch around whatever is locked. Everything keeps its place in
    /// the list; only what is switched on changes, and how it is set.
    pub(super) fn surprise(&mut self) -> Vec<Slot> {
        let mut rng = std::mem::replace(&mut self.rng, Rng(0));
        let mut slots: Vec<Slot> = self.slots.iter().filter(|s| !s.leaving).cloned().collect();
        for name in self.in_order() {
            if slots.len() < MAX_SLOTS && !slots.iter().any(|s| s.component == name) {
                slots.extend(self.make(&name).map(|s| Slot { on: false, ..s }));
            }
        }
        slots.sort_by_key(|s| !s.is_source);
        for slot in slots.iter_mut().filter(|s| !s.locked) {
            slot.on = false;
        }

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
                let ready = |name: &str| self.components.iter().any(|c| c.ready && c.name == name);
                let able: Vec<usize> = (0..slots.len())
                    .filter(|i| {
                        let s = &slots[*i];
                        s.is_source == is_source
                            && !s.locked
                            && !on(&s.component)
                            && ready(&s.component)
                    })
                    .collect();
                let full = slots.iter().filter(|s| s.on).count() >= BUSY;
                let Some(i) = rng.pick(&able).filter(|_| !full) else {
                    break;
                };
                let Some(mut fresh) = self.make(&slots[i].component) else {
                    break;
                };
                fresh.id = slots[i].id;
                fresh.shake(&mut rng, mood);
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

    /// The current patch with a few small changes, and what they were.
    pub(super) fn vary(&mut self) -> Option<(Vec<Slot>, String)> {
        let rng = &mut self.rng;
        let mut slots: Vec<Slot> = self.slots.iter().filter(|s| !s.leaving).cloned().collect();
        let mut done: Vec<String> = Vec::new();
        for _ in 0..2 + rng.below(3) {
            let playing: Vec<usize> = (0..slots.len())
                .filter(|i| slots[*i].on && !slots[*i].locked)
                .collect();
            let what = match rng.unit() {
                x if x < 0.55 => rng.pick(&playing).and_then(|i| slots[i].nudge_some(rng)),
                x if x < 0.80 => rng.pick(&playing).and_then(|i| slots[i].rewire(rng)),
                _ => switch(&mut slots, rng),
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
fn switch(slots: &mut [Slot], rng: &mut Rng) -> Option<String> {
    let on = slots.iter().filter(|s| s.on).count();
    let sources = slots.iter().filter(|s| s.on && s.is_source).count();
    let bring_in = on < 3 || (on < BUSY && rng.chance(0.5));
    let able = |i: &usize| {
        let s = &slots[*i];
        !s.locked && s.on != bring_in && (bring_in || !s.is_source || sources > 1)
    };
    let i = rng.pick(&(0..slots.len()).filter(able).collect::<Vec<_>>())?;
    slots[i].on = bring_in;
    Some(format!(
        "{} {}",
        slots[i].title,
        if bring_in { "in" } else { "out" }
    ))
}

impl Slot {
    fn carry_on_from(&mut self, now: &Slot) {
        self.fade = now.fade;
        self.phase = now.phase;
        for knob in &mut self.knobs {
            // Nothing to see while it is out, so it can jump.
            knob.glide_from = now
                .knobs
                .iter()
                .find(|k| k.param.name == knob.param.name)
                .map(|k| k.live)
                .filter(|_| now.fade > 0.0);
        }
    }

    /// Random settings, not too far from the usual ones.
    fn shake(&mut self, rng: &mut Rng, mood: f32) {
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
            self.rewire(rng);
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
            let p = &mut self.knobs.get_mut(i)?.param;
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
    fn rewire(&mut self, rng: &mut Rng) -> Option<String> {
        let able: Vec<usize> = (1..self.knobs.len()).collect();
        let linked: Vec<usize> = able
            .iter()
            .copied()
            .filter(|i| self.knobs[*i].link.is_some())
            .collect();
        let i = if rng.chance(0.6) {
            rng.pick(&linked).or(rng.pick(&able))
        } else {
            rng.pick(&able)
        }?;
        // Never leave a component with no connection at all.
        let spare = linked.len() > 1;
        let knob = &mut self.knobs[i];
        let depth = |rng: &mut Rng| {
            let d = 0.2 + 0.1 * rng.below(4) as f32;
            if rng.chance(0.25) { -d } else { d }
        };
        match &mut knob.link {
            Some(_) if spare && rng.chance(0.3) => knob.connect(None),
            Some(link) if rng.chance(0.5) => link.depth = depth(rng),
            Some(link) => link.signal = rng.pick(&Signal::ALL).unwrap(),
            None => {
                let value = knob.param.value;
                let signal = rng.pick(&Signal::ALL).unwrap();
                knob.link = Some(Link {
                    signal,
                    depth: depth(rng),
                    moved: (value, value),
                });
            }
        }
        let now = knob.link.as_ref().map_or("nothing", |l| l.signal.name());
        Some(format!(
            "{} {} ← {now}",
            self.title,
            knob.param.label.to_lowercase()
        ))
    }
}

pub const SMALL: (u32, u32) = (64, 36);
/// Seconds that an idea plays for while you wait.
const GLIMPSE: f32 = 1.6;
/// Quiet enough that only the kicks are beats: two a second, as in most music.
/// With more, anything that pulses would count as flashing.
const HATS: f32 = 0.03;

/// Plays a patch on a tiny picture, and returns the frames. The start is left
/// out, while trails build up.
fn film(
    renderer: &mut Renderer,
    slots: &[Slot],
    sound: bool,
    fps: usize,
    seconds: f32,
) -> Option<Vec<Vec<u8>>> {
    let mut slots: Vec<Slot> = slots
        .iter()
        .filter(|s| s.on)
        .cloned()
        .map(|s| Slot { fade: 1.0, ..s })
        .collect();
    slots
        .iter_mut()
        .flat_map(|s| &mut s.knobs)
        .for_each(|k| k.glide_from = None);
    renderer.at_size(SMALL, |renderer| {
        let mut analyser = Analyser::new();
        let mut samples = vec![0.0; BUFFER];
        let mut film = Vec::new();
        let dt = 1.0 / fps as f32;
        for i in 0..(fps as f32 * seconds).round() as usize {
            let time = i as f32 * dt;
            if sound {
                demo_with(time, HATS, &mut samples);
            }
            let levels: Levels = analyser.update(&samples, dt);
            advance(&mut slots, &levels, time, dt);
            let u = crate::render::Uniforms::new(SMALL, time, dt, levels, time, analyser.scroll);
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

/// What is wrong with a patch, from a glimpse of it.
fn judge(renderer: &mut Renderer, slots: &[Slot]) -> Option<Dud> {
    audition(renderer, slots, GLIMPSE).err()
}

/// Tries a patch out, once with a beat and once in silence, and returns the
/// frames of the first at 60 a second.
pub fn audition(
    renderer: &mut Renderer,
    slots: &[Slot],
    seconds: f32,
) -> Result<Vec<Vec<u8>>, Dud> {
    let film60 = film(renderer, slots, true, 60, seconds).unwrap_or_default();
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
    let quiet = film(renderer, slots, false, 30, seconds).unwrap_or_default();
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
fn flashes(film: &[Vec<u8>], fps: usize) -> bool {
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
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn rack(names: &str) -> (Rack, Renderer) {
        let mut renderer = Renderer::new(320, 180).unwrap();
        let mut r = Rack::new();
        r.compile(&mut renderer);
        r.fill(names).unwrap();
        r.rng = Rng(7);
        settle(&mut r);
        (r, renderer)
    }

    fn settle(r: &mut Rack) {
        let quiet = Levels {
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            beat: 0.0,
            beats: 0.0,
            surge: 0.0,
        };
        (0..60).for_each(|_| r.update(&quiet, 0.0, 1.0 / 60.0));
    }

    fn press(r: &mut Rack, renderer: &mut Renderer, c: char) {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(r.play(key) || r.key(key));
        r.grant(renderer);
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
        r.slots[0].knobs[1].link = None;
        assert_eq!(judge(&mut renderer, &r.slots), Some(Dud::Deaf));
        r.slots[0].knobs[2].param.value = 0.0; // no spin
        assert_eq!(judge(&mut renderer, &r.slots), Some(Dud::Frozen));
        assert_eq!(renderer.size(), (320, 180)); // it tidied up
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
        let (mut r, mut renderer) = rack("cube,twist,orb");
        press(&mut r, &mut renderer, '2'); // the orb goes out
        r.select(0, true);
        press(&mut r, &mut renderer, 'k');
        let cube = r.to_text().split("\n\n").next().unwrap().to_owned();
        press(&mut r, &mut renderer, 'g'); // lists everything
        let list = |r: &Rack| {
            r.slots
                .iter()
                .map(|s| (s.id, s.component.clone()))
                .collect::<Vec<_>>()
        };
        let (order, selected) = (list(&r), r.selected);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..12 {
            press(&mut r, &mut renderer, 'g');
            press(&mut r, &mut renderer, 'v');
            assert_eq!((list(&r), r.selected), (order.clone(), selected)); // nothing moves
            let text = r.to_text();
            assert!(text.contains(&cube), "{text}");
            assert!(seen.insert(text), "the same twice");
            let on: Vec<_> = r.slots.iter().filter(|s| s.on).collect();
            assert!(on.len() <= BUSY && on[0].is_source, "nothing to operate on");
            assert!(
                r.components
                    .iter()
                    .all(|c| r.slots.iter().any(|s| s.component == c.name))
            );
        }
    }

    #[test]
    fn varying_changes_a_little_and_undo_goes_back() {
        let (mut r, mut renderer) = rack("hexagons,cube,twist,trails");
        let mut before = vec![r.to_text()];
        for _ in 0..15 {
            press(&mut r, &mut renderer, 'v');
            assert!(!r.message.is_empty());
            before.push(r.to_text());
        }
        let last = before.pop().unwrap();
        let changed = before.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(changed >= 13, "{changed}");
        for text in before.iter().rev() {
            press(&mut r, &mut renderer, 'u');
            assert_eq!(r.to_text(), *text);
        }
        press(&mut r, &mut renderer, 'u'); // there is no more
        assert_eq!(r.to_text(), before[0]);
        for _ in 0..15 {
            press(&mut r, &mut renderer, 'U');
        }
        assert_eq!(r.to_text(), last);
    }

    #[test]
    fn locked_things_do_not_vary() {
        let (mut r, mut renderer) = rack("hexagons,cube,twist");
        for i in 0..2 {
            r.select(i, true);
            press(&mut r, &mut renderer, 'k');
        }
        let locked = |r: &Rack| {
            let kept: Vec<_> = r.slots.iter().filter(|s| s.locked).cloned().collect();
            let mut only = Rack::new();
            only.slots = kept;
            only.to_text()
        };
        let before = locked(&r);
        (0..20).for_each(|_| press(&mut r, &mut renderer, 'v'));
        assert_eq!(locked(&r), before);
        r.slots.retain(|s| s.locked);
        press(&mut r, &mut renderer, 'v');
        assert!(r.message.contains("locked"));
    }

    #[test]
    fn changes_glide() {
        let (mut r, _) = rack("cube");
        let quiet = Levels {
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            beat: 0.0,
            beats: 0.0,
            surge: 0.0,
        };
        let mut slots = r.slots.clone();
        slots[0].knobs[1].param.set(2.0);
        r.install(slots);
        r.update(&quiet, 0.0, 1.0 / 60.0);
        let size = r.slots[0].knobs[1].live;
        assert!((0.7..1.1).contains(&size), "{size}");
        settle(&mut r);
        assert!((r.slots[0].knobs[1].live - 2.0).abs() < 0.02);
    }

    #[test]
    fn removing_and_loading_can_be_undone() {
        let (mut r, mut renderer) = rack("cube,twist");
        let before = r.to_text();
        press(&mut r, &mut renderer, 'x');
        assert_eq!(r.slots.len(), 1);
        press(&mut r, &mut renderer, 'u');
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
        for _ in 0..500 {
            slot.nudge_some(&mut r.rng);
            assert!(slot.knobs[0].param.value >= FAINTEST);
        }
        assert!(slot.knobs[0].param.changed());
    }

    /// Prints how often ideas are rejected, and how long they take.
    #[test]
    fn most_ideas_are_good() {
        let (mut r, mut renderer) = rack("hexagons,cube,trails");
        let mut counts = std::collections::BTreeMap::new();
        let begun = Instant::now();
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
