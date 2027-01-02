//! Changing from one patch to another. Everything that replaces the whole patch
//! comes through `Rack::change`, so it all fades in the same way. Changes to a
//! single slider or component don't: they should act at once.

use super::evolve::Moment;
use super::{FADE_TIME, Rack, Slot, layers, smooth};
use crate::render::{Blend, MAX_FADES};

/// Patches that follow each other faster than this many seconds would flash...
const RUSH: f32 = 0.35;
/// ...so those always fade for at least this long.
const RUSHED_FADE: f32 = 0.75;

/// A change on a beat has to hit at once: the new patch is there in full, with
/// what was bright in the old one dying away behind it. This is for how many
/// seconds at most, and how bright it starts.
const GHOST: f32 = 0.6;
const GHOST_LIGHT: f32 = 0.5;

/// How many old patches play on at once. Each has to be drawn...
const PLAYING: usize = 2;
/// ...and how many can be seen at all.
const SEEN: usize = MAX_FADES;

/// A patch that is making way for the one after it.
pub struct Outgoing {
    slots: Vec<Slot>,
    /// Otherwise it shows its last picture, and only has the slot that drew it.
    plays: bool,
    passed: f32,
    over: f32,
    /// Whether it only adds some light to the next one, instead of covering it.
    ghost: bool,
}

impl Outgoing {
    /// How much of it, and of all before it, the next patch leaves to be seen.
    fn left(&self) -> f32 {
        if self.ghost {
            return GHOST_LIGHT * (1.0 - self.passed / self.over).max(0.0).powi(2);
        }
        1.0 - smooth(self.passed / self.over)
    }

    fn stop(&mut self) {
        self.plays = false;
        let last = self.slots.iter().rposition(|s| s.fade > 0.0);
        self.slots = last
            .map(|i| self.slots.swap_remove(i))
            .into_iter()
            .collect();
    }
}

/// What it takes to follow changes.
pub struct Changes {
    /// Oldest first. Each fades into the next, and the last into the current
    /// patch.
    pub outgoing: Vec<Outgoing>,
    /// Seconds since the last one.
    since: f32,
    /// Whether the next one is on a beat.
    pub on_beat: bool,
    /// Whether it replaces the last one, as both belong to the same beat.
    pub takes_over: bool,
}

impl Changes {
    pub fn new() -> Self {
        Self {
            outgoing: Vec::new(),
            since: f32::MAX,
            on_beat: false,
            takes_over: false,
        }
    }

    pub fn update(&mut self, dt: f32, mut advance: impl FnMut(&mut [Slot])) {
        self.since += dt;
        for o in &mut self.outgoing {
            o.passed += dt;
        }
        // Whatever is before a finished fade can't be seen either.
        if let Some(i) = self.outgoing.iter().rposition(|o| o.passed >= o.over) {
            self.outgoing.drain(..=i);
        }
        for o in self.outgoing.iter_mut().filter(|o| o.plays) {
            advance(&mut o.slots);
        }
    }

    pub fn blend(&self) -> Vec<Blend<'_>> {
        self.outgoing
            .iter()
            .map(|o| Blend {
                stack: layers(&o.slots),
                plays: o.plays,
                left: o.left(),
                ghost: o.ghost,
            })
            .collect()
    }
}

impl Rack {
    /// Changes to another patch. If only sliders differ, they glide to their
    /// new places. Otherwise the finished pictures of the two patches fade from
    /// one to the other, as half an operator looks like neither.
    pub(super) fn change(&mut self, to: Moment, undoable: bool) {
        self.wish = None; // it was about the patch before
        let takes_over = std::mem::take(&mut self.changes.takes_over);
        // Then undo goes back to before them both.
        if undoable && !takes_over {
            self.remember();
        }
        let mut over = self.shared[FADE_TIME].param.value;
        let mut ghost = std::mem::take(&mut self.changes.on_beat);
        // Two that belong together can't flash, as the next has to wait.
        if self.changes.since < RUSH && !takes_over {
            over = over.max(RUSHED_FADE);
            ghost = false;
        }
        if ghost {
            over = over.min(GHOST);
        }
        self.changes.since = 0.0;
        // You may be setting one that has nothing to do with the patch.
        let shared = self.shared_at(self.knob);
        let mut old = std::mem::take(&mut self.slots);
        let mut slots = to.slots;
        let glide = glides(&old, &slots);
        if glide && ghost {
            over /= 2.0; // most of the way in a tenth of a second
        } else if !glide {
            let playing: Vec<Slot> = old.iter().filter(|s| s.fade > 0.0).cloned().collect();
            self.changes.fade_from(playing, over, ghost);
        }
        for slot in &mut slots {
            slot.leaving = false;
            let before = old
                .iter()
                .position(|s| s.component == slot.component)
                .map(|i| old.remove(i));
            if let Some(before) = before.as_ref().filter(|_| glide) {
                slot.carry_on_from(before, over);
                continue;
            }
            // Both patches may have this one, and each needs its own trails.
            slot.id = self.next_id;
            self.next_id += 1;
            slot.fade = if slot.on { 1.0 } else { 0.0 };
            slot.phase = before.map_or(slot.phase, |b| b.phase);
            slot.stop_gliding();
        }
        self.slots = slots;
        self.sort();
        self.select(to.selected.min(self.slots.len().saturating_sub(1)), true);
        if let Some(shared) = shared {
            self.knob = self.own().len() + shared;
        }
        self.patch = to.patch;
        self.saved = to.saved;
        self.changed = self.is_changed();
    }
}

impl Changes {
    fn fade_from(&mut self, slots: Vec<Slot>, over: f32, ghost: bool) {
        if over <= 0.0 {
            self.outgoing.clear();
            return;
        }
        match self.outgoing.last_mut() {
            // Nothing of the patch in between was ever drawn.
            Some(o) if o.passed == 0.0 => (o.over, o.ghost) = (over, ghost),
            _ => self.outgoing.push(Outgoing {
                slots,
                plays: true,
                passed: 0.0,
                over,
                ghost,
            }),
        }
        if self.outgoing.iter().filter(|o| o.plays).count() > PLAYING {
            let i = self.faintest(|o| o.plays);
            self.outgoing[i].stop();
        }
        if self.outgoing.len() > SEEN {
            let i = self.faintest(|o| !o.plays);
            let gone = self.outgoing.remove(i);
            // The one before it now fades into the one after it.
            if i > 0 {
                let before = &mut self.outgoing[i - 1];
                (before.passed, before.over) = (gone.passed, gone.over);
                before.ghost = gone.ghost;
            }
        }
    }

    /// The one that makes up the least of the picture.
    fn faintest(&self, which: impl Fn(&Outgoing) -> bool) -> usize {
        let share = |i: usize| {
            let covers = if i == 0 {
                1.0
            } else {
                1.0 - self.outgoing[i - 1].left()
            };
            self.outgoing[i..]
                .iter()
                .map(Outgoing::left)
                .product::<f32>()
                * covers
        };
        (0..self.outgoing.len())
            .filter(|i| which(&self.outgoing[*i]))
            .min_by(|a, b| share(*a).total_cmp(&share(*b)))
            .unwrap_or(0)
    }
}

/// Whether sliders alone can get from one to the other: the same components
/// play in the same order, and nothing has to step through whole numbers.
fn glides(old: &[Slot], new: &[Slot]) -> bool {
    let old: Vec<&Slot> = old.iter().filter(|s| s.on || s.fade > 0.0).collect();
    let new: Vec<&Slot> = new.iter().filter(|s| s.on).collect();
    old.len() == new.len()
        && old.iter().zip(new).all(|(a, b)| {
            let steps = a.knobs.iter().zip(&b.knobs).any(|(a, b)| {
                let link = |k: &super::Knob| k.link.as_ref().map(|l| (l.signal, l.depth));
                a.param.step >= 1.0 && (a.param.value != b.param.value || link(a) != link(b))
            });
            a.on && a.component == b.component && !steps
        })
}

#[cfg(test)]
mod tests {
    use super::super::evolve::{SMALL, flashes};
    use super::*;
    use crate::audio::{Analyser, BUFFER, Levels};
    use crate::render::{Renderer, Uniforms};

    const DT: f32 = 1.0 / 60.0;

    fn rack(names: &str, fade: f32) -> Rack {
        let mut r = Rack::new();
        r.fill(names).unwrap();
        r.set_patch_fade(fade);
        run(&mut r, 1.0);
        r
    }

    fn run(r: &mut Rack, seconds: f32) {
        for _ in 0..(seconds / DT).round() as usize {
            r.update(&Levels::default(), 0.0, DT);
        }
    }

    fn patch(r: &mut Rack, names: &str) -> Moment {
        let slots = r.aside(|r| {
            r.fill(names).unwrap();
            std::mem::take(&mut r.slots)
        });
        Moment {
            slots,
            selected: 0,
            patch: None,
            saved: None,
        }
    }

    fn left(r: &Rack) -> Option<f32> {
        r.blend().last().map(|b| b.left)
    }

    /// Which of the old patches play on, oldest first.
    fn plays(r: &Rack) -> Vec<bool> {
        r.blend().iter().map(|b| b.plays).collect()
    }

    #[test]
    fn sliders_glide_for_as_long_as_the_fade() {
        for (fade, after_half) in [(1.0, 0.1..0.4), (4.0, 0.5..0.8), (0.0, 0.0..0.001)] {
            let mut r = rack("cube,twist", fade);
            let ids: Vec<u64> = r.layers().iter().map(|l| l.id).collect();
            let mut to = patch(&mut r, "cube,twist");
            let knob = &mut to.slots[1].knobs[1];
            knob.link = None;
            knob.param.set(4.0);
            r.slots[1].knobs[1].link = None;
            r.update(&Levels::default(), 0.0, DT);
            let from = r.slots[1].knobs[1].live;
            r.change(to, true);
            run(&mut r, 0.5);
            assert!(r.blend().is_empty(), "one stack is enough");
            let behind = (4.0 - r.slots[1].knobs[1].live) / (4.0 - from);
            assert!(after_half.contains(&behind), "{fade}: {behind}");
            // The same trails go on, and undo is just as smooth.
            assert!(r.layers().iter().map(|l| l.id).eq(ids));
            r.go_back();
            assert!(r.blend().is_empty());
        }
    }

    #[test]
    fn a_change_on_a_beat_hits_at_once() {
        let mut r = rack("cube", 3.0);
        let to = patch(&mut r, "orb");
        r.changes.on_beat = true;
        r.change(to, true);
        let b = &r.blend()[0];
        assert!(b.ghost && b.left == GHOST_LIGHT);
        run(&mut r, 0.3);
        assert!(left(&r).unwrap() < 0.15);
        run(&mut r, 0.35);
        assert!(r.blend().is_empty());
        // Sliders get there quickly too.
        let mut to = patch(&mut r, "orb");
        to.slots[0].knobs[0].param.set(0.0);
        r.changes.on_beat = true;
        r.change(to, true);
        run(&mut r, 0.2);
        assert!(r.slots[0].knobs[0].live < 0.2);
        // The next one is an ordinary change again.
        run(&mut r, 1.0);
        let to = patch(&mut r, "cube");
        r.change(to, true);
        assert!(!r.blend()[0].ghost && left(&r) == Some(1.0));
        // Without any fade, it is a clean cut.
        let mut r = rack("cube", 0.0);
        let to = patch(&mut r, "orb");
        r.changes.on_beat = true;
        r.change(to, true);
        assert!(r.blend().is_empty());
    }

    #[test]
    fn other_changes_blend_two_pictures() {
        let mut r = rack("cube,kaleidoscope", 2.0);
        let mut slices = patch(&mut r, "cube,kaleidoscope");
        let k = slices.slots[1].knobs.iter_mut();
        k.filter(|k| k.param.name == "slices")
            .for_each(|k| k.param.set(9.0));
        for to in [slices, patch(&mut r, "cube,twist"), patch(&mut r, "orb")] {
            let count = to.slots.len();
            let old: Vec<u64> = r.layers().iter().map(|l| l.id).collect();
            r.change(to, true);
            assert_eq!(left(&r), Some(1.0));
            run(&mut r, 1.0);
            assert!((left(&r).unwrap() - 0.5).abs() < 0.02);
            // Both play at full strength, and share nothing.
            assert_eq!(plays(&r), [true]);
            assert!(
                r.blend()[0]
                    .stack
                    .iter()
                    .map(|l| l.id)
                    .eq(old.iter().copied())
            );
            assert_eq!(r.layers().len(), count);
            assert!(
                r.layers()
                    .iter()
                    .all(|l| l.amount == 1.0 && !old.contains(&l.id))
            );
            run(&mut r, 1.1);
            assert!(r.blend().is_empty());
        }
        r.go_back();
        assert!(!r.blend().is_empty() && r.to_text().contains("[twist] on"));
    }

    #[test]
    fn patches_play_on_when_the_next_change_comes_early() {
        let mut r = rack("cube", 2.0);
        for name in ["orb", "terrain"] {
            let to = patch(&mut r, name);
            r.change(to, true);
            run(&mut r, 0.5);
        }
        assert_eq!(plays(&r), [true, true]);
        let phases =
            |r: &Rack| -> Vec<f32> { r.blend().iter().map(|b| b.stack[0].phase).collect() };
        let before = phases(&r);
        run(&mut r, 0.1);
        assert!(phases(&r).iter().zip(&before).all(|(a, b)| a != b));
        // Each keeps its own time.
        run(&mut r, 0.95);
        assert_eq!(plays(&r), [true]);
        assert_eq!(r.blend()[0].stack[0].component, "orb");
        run(&mut r, 0.5);
        assert!(r.blend().is_empty());
    }

    #[test]
    fn only_the_faintest_stop_when_changes_come_fast() {
        let mut r = rack("cube,twist", 8.0);
        for i in 0..40 {
            let to = patch(&mut r, ["orb,twist", "terrain,twist"][i % 2]);
            r.change(to, true);
            assert!(plays(&r).iter().filter(|p| **p).count() <= PLAYING);
            assert!(r.blend().len() <= SEEN);
            run(&mut r, 0.1);
        }
        let blend = r.blend();
        assert!(
            blend
                .iter()
                .all(|b| b.stack.len() == if b.plays { 2 } else { 1 })
        );
        assert!(
            blend
                .iter()
                .all(|b| b.stack.last().unwrap().component == "twist")
        );
    }

    #[test]
    fn a_patch_that_was_never_drawn_leaves_nothing() {
        let mut r = rack("cube", 2.0);
        for name in ["orb", "terrain"] {
            let to = patch(&mut r, name);
            r.change(to, true);
        }
        assert_eq!(r.blend().len(), 1);
        assert_eq!(r.blend()[0].stack[0].component, "cube");
        // Sliders of the new patch act at once, and the fade goes on.
        run(&mut r, 1.0);
        r.slots[0].knobs[1].link = None;
        let max = r.slots[0].knobs[1].param.max;
        r.slots[0].knobs[1].param.set(max);
        r.update(&Levels::default(), 0.0, DT);
        assert!(r.slots[0].knobs[1].live == max && !r.blend().is_empty());
        // What is saved is the new patch alone.
        assert!(r.to_text().starts_with("[terrain] on") && !r.to_text().contains("orb"));
    }

    /// Neither a new change nor a patch that stops may make the picture jump.
    #[test]
    fn the_picture_carries_on_through_every_change() {
        let mut renderer = Renderer::new(SMALL.0, SMALL.1).unwrap();
        let analyser = Analyser::new();
        let mut r = rack("orb,colour", 3.0);
        r.compile(&mut renderer);
        let mut last: Vec<u8> = Vec::new();
        let mut most = [0.0f32; 2];
        for i in 0..400 {
            let changes = i > 30 && i % 25 == 0;
            if changes {
                let names = ["waveform", "orb,colour", "hexagons", "cube,twist"];
                let to = patch(&mut r, names[i / 25 % 4]);
                r.change(to, false);
            }
            r.update(&Levels::default(), 0.0, DT);
            let u = Uniforms::new(SMALL, 0.0, DT, Levels::default(), 0.0);
            let mut pixels = Vec::new();
            renderer
                .frame_rack(&u, &analyser, &r.layers(), r.blend(), &mut pixels)
                .unwrap();
            if i > 30 {
                let differ = pixels.iter().zip(&last).map(|(a, b)| a.abs_diff(*b) as f32);
                let mean = differ.sum::<f32>() / pixels.len() as f32;
                most[changes as usize] = most[changes as usize].max(mean);
            }
            last = pixels;
        }
        assert!(most[1] > 0.0 && most[1] < most[0] * 1.5, "{most:?}");
    }

    #[test]
    fn zero_cuts_unless_changes_come_fast() {
        let mut r = rack("cube", 0.0);
        let to = patch(&mut r, "orb");
        r.change(to, true);
        assert!(r.blend().is_empty() && r.layers().len() == 1);
        run(&mut r, 0.1);
        let to = patch(&mut r, "cube");
        r.change(to, true);
        assert!(!r.blend().is_empty());
        run(&mut r, 1.0);
        let to = patch(&mut r, "orb");
        r.change(to, true);
        assert!(r.blend().is_empty());
    }

    /// A new patch gets the GPU's pictures from an old one, which must not show.
    #[test]
    fn nothing_is_left_of_old_patches() {
        let mut pictures = Vec::new();
        for used in [false, true] {
            let mut renderer = Renderer::new(SMALL.0, SMALL.1).unwrap();
            let analyser = Analyser::new();
            let mut pixels = Vec::new();
            let mut show = |r: &mut Rack, frames| {
                r.compile(&mut renderer);
                for _ in 0..frames {
                    r.update(&Levels::default(), 0.0, DT);
                    let u = Uniforms::new(SMALL, 0.0, DT, Levels::default(), 0.0);
                    renderer
                        .frame_rack(&u, &analyser, &r.layers(), r.blend(), &mut pixels)
                        .unwrap();
                }
                pixels.clone()
            };
            let mut r = rack("orb,hexagons,trails", 0.5);
            show(&mut r, if used { 20 } else { 0 });
            let to = patch(&mut r, "cube,trails");
            r.set_patch_fade(0.0);
            r.change(to, true);
            pictures.push(show(&mut r, 2));
        }
        assert!(pictures[0].iter().any(|p| *p > 0 && *p < 255));
        assert_eq!(pictures[0], pictures[1]);
    }

    /// Black and bright patches in turn, as when holding down undo.
    #[test]
    fn a_ghost_never_hides_or_outshines_the_new_patch() {
        let mut renderer = Renderer::new(SMALL.0, SMALL.1).unwrap();
        let analyser = Analyser::new();
        // Frames just before and after changing from the first to the second.
        let mut film_of = |from: &str, to: &str, on_beat: bool| {
            let mut r = rack(from, if on_beat { 3.0 } else { 0.0 });
            r.compile(&mut renderer);
            let mut film = Vec::new();
            for i in 0..50 {
                if i == 1 {
                    let to = patch(&mut r, to);
                    r.changes.on_beat = on_beat;
                    r.change(to, false);
                }
                r.update(&Levels::default(), 0.0, DT);
                let u = Uniforms::new(SMALL, 0.0, DT, Levels::default(), 0.0);
                let mut pixels = Vec::new();
                renderer
                    .frame_rack(&u, &analyser, &r.layers(), r.blend(), &mut pixels)
                    .unwrap();
                film.push(pixels);
            }
            film
        };
        let ghost = film_of("orb", "cube", true);
        let cut = film_of("orb", "cube", false);
        let old = &ghost[0];
        assert_ne!(ghost[1], cut[1]); // something is left of the old one
        for (i, (with, without)) in ghost.iter().zip(&cut).enumerate().skip(1) {
            for ((a, new), old) in with.iter().zip(without).zip(old) {
                let most = (*new).max(*old);
                assert!(
                    *a >= new.saturating_sub(1) && *a <= most.saturating_add(1),
                    "{i}"
                );
            }
        }
        assert_eq!(ghost[45], cut[45]);
    }

    #[test]
    fn holding_a_key_does_not_flash() {
        let mut renderer = Renderer::new(SMALL.0, SMALL.1).unwrap();
        let mut film_of = |every: usize, fade: f32, guard: bool| {
            let mut r = rack("terrain,colour", fade);
            r.compile(&mut renderer);
            let mut analyser = Analyser::new();
            let samples = vec![0.0; BUFFER];
            let mut film = Vec::new();
            for i in 0..180 {
                let (time, dt) = (i as f32 * DT, DT);
                if i % every == 0 {
                    let bright = (i / every).is_multiple_of(2);
                    let mut to = patch(&mut r, if bright { "orb,colour" } else { "waveform" });
                    for k in to.slots.iter_mut().flat_map(|s| &mut s.knobs) {
                        k.link = None;
                        match k.param.name.as_str() {
                            "size" | "rim" | "light" if bright => k.param.set(k.param.max),
                            "amount" if !bright => k.param.set(0.0),
                            _ => {}
                        }
                    }
                    if !guard {
                        r.changes.since = f32::MAX;
                    }
                    r.change(to, false);
                }
                let levels = analyser.update(&samples, dt);
                r.update(&levels, time, dt);
                let u = Uniforms::new(SMALL, time, dt, levels, 0.0);
                let mut pixels = Vec::new();
                renderer
                    .frame_rack(&u, &analyser, &r.layers(), r.blend(), &mut pixels)
                    .unwrap();
                film.push(pixels);
            }
            flashes(&film, 60)
        };
        // Without the guard it does, or this would show nothing.
        assert!(film_of(6, 0.0, false));
        for every in [1, 2, 3, 6, 10, 15, 20] {
            for fade in [0.0, 0.25, 1.0] {
                assert!(!film_of(every, fade, true), "every {every}, fade {fade}");
            }
        }
    }
}
