//! Changing from one patch to another. Everything that replaces the whole patch
//! comes through `Rack::change`, so it all fades in the same way. Changes to a
//! single slider or component don't: they should act at once.

use super::evolve::Moment;
use super::{FADE_TIME, Rack, Slot, layers, smooth};
use crate::render::{Blend, From};

/// Patches that follow each other faster than this many seconds would flash...
const RUSH: f32 = 0.35;
/// ...so those always fade for at least this long.
const RUSHED_FADE: f32 = 0.75;
/// The picture that is making way for the current patch.
pub struct Outgoing {
    from: Leaving,
    passed: f32,
    over: f32,
}

enum Leaving {
    /// The old patch, which plays on.
    Playing(Vec<Slot>),
    /// The picture as it was when another fade was cut short. Each has its own
    /// number. So there are never more than two patches to draw.
    Still(u64),
}

/// What it takes to follow changes.
pub struct Changes {
    pub outgoing: Option<Outgoing>,
    /// Seconds since the last one.
    since: f32,
    stills: u64,
}

impl Changes {
    pub fn new() -> Self {
        Self {
            outgoing: None,
            since: f32::MAX,
            stills: 0,
        }
    }

    pub fn update(&mut self, dt: f32, advance: impl FnOnce(&mut [Slot])) {
        self.since += dt;
        let Some(o) = &mut self.outgoing else { return };
        o.passed += dt;
        if o.passed >= o.over {
            self.outgoing = None;
        } else if let Leaving::Playing(slots) = &mut o.from {
            advance(slots);
        }
    }

    pub fn blend(&self) -> Option<Blend<'_>> {
        let o = self.outgoing.as_ref()?;
        Some(Blend {
            from: match &o.from {
                Leaving::Playing(slots) => From::Stack(layers(slots)),
                Leaving::Still(number) => From::Still(*number),
            },
            left: 1.0 - smooth(o.passed / o.over),
        })
    }
}

impl Rack {
    /// Changes to another patch. If only sliders differ, they glide to their
    /// new places. Otherwise the finished pictures of the two patches fade from
    /// one to the other, as half an operator looks like neither.
    pub(super) fn change(&mut self, to: Moment, undoable: bool) {
        self.wish = None; // it was about the patch before
        if undoable {
            self.remember();
        }
        let mut over = self.shared[FADE_TIME].param.value;
        if self.changes.since < RUSH {
            over = over.max(RUSHED_FADE);
        }
        self.changes.since = 0.0;
        let mut old = std::mem::take(&mut self.slots);
        let mut slots = to.slots;
        let glide = glides(&old, &slots);
        if !glide {
            let playing: Vec<Slot> = old.iter().filter(|s| s.fade > 0.0).cloned().collect();
            self.changes.fade_from(playing, over);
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
        self.patch = to.patch;
        self.saved = to.saved;
        self.changed = self.is_changed();
    }
}

impl Changes {
    fn fade_from(&mut self, playing: Vec<Slot>, over: f32) {
        let from = match self.outgoing.take() {
            _ if over <= 0.0 => return,
            None => Leaving::Playing(playing),
            // Nothing of the patch in between was ever drawn.
            Some(o) if o.passed == 0.0 => o.from,
            Some(_) => {
                self.stills += 1;
                Leaving::Still(self.stills)
            }
        };
        self.outgoing = Some(Outgoing {
            from,
            passed: 0.0,
            over,
        });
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
        r.blend().map(|b| b.left)
    }

    fn is_still(r: &Rack) -> bool {
        matches!(r.blend().unwrap().from, From::Still(_))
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
            assert!(r.blend().is_none(), "one stack is enough");
            let behind = (4.0 - r.slots[1].knobs[1].live) / (4.0 - from);
            assert!(after_half.contains(&behind), "{fade}: {behind}");
            // The same trails go on, and undo is just as smooth.
            assert!(r.layers().iter().map(|l| l.id).eq(ids));
            r.go_back();
            assert!(r.blend().is_none());
        }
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
            let Some(From::Stack(outgoing)) = r.blend().map(|b| b.from) else {
                panic!("the old patch should play on")
            };
            assert!(outgoing.iter().map(|l| l.id).eq(old.iter().copied()));
            assert_eq!(r.layers().len(), count);
            assert!(
                r.layers()
                    .iter()
                    .all(|l| l.amount == 1.0 && !old.contains(&l.id))
            );
            run(&mut r, 1.1);
            assert!(r.blend().is_none());
        }
        r.go_back();
        assert!(r.blend().is_some() && r.to_text().contains("[twist] on"));
    }

    #[test]
    fn interrupted_fades_go_on_from_a_still() {
        let mut r = rack("cube", 2.0);
        for (i, name) in ["orb", "terrain", "hexagons"].iter().enumerate() {
            let to = patch(&mut r, name);
            r.change(to, true);
            assert_eq!((is_still(&r), left(&r)), (i > 0, Some(1.0)));
            run(&mut r, 0.5);
        }
        // Two at once: the first was never seen, so the still stays the same.
        let to = patch(&mut r, "orb");
        r.change(to, true);
        let to = patch(&mut r, "cube");
        r.change(to, true);
        assert_eq!(r.changes.stills, 3);
        // Sliders of the new patch act at once, and the fade goes on.
        run(&mut r, 1.0);
        r.slots[0].knobs[1].link = None;
        let max = r.slots[0].knobs[1].param.max;
        r.slots[0].knobs[1].param.set(max);
        r.update(&Levels::default(), 0.0, DT);
        assert!(r.slots[0].knobs[1].live == max && is_still(&r));
        // What is saved is the new patch alone.
        assert!(r.to_text().starts_with("[cube] on") && !r.to_text().contains("orb"));
    }

    #[test]
    fn zero_cuts_unless_changes_come_fast() {
        let mut r = rack("cube", 0.0);
        let to = patch(&mut r, "orb");
        r.change(to, true);
        assert!(r.blend().is_none() && r.layers().len() == 1);
        run(&mut r, 0.1);
        let to = patch(&mut r, "cube");
        r.change(to, true);
        assert!(r.blend().is_some());
        run(&mut r, 1.0);
        let to = patch(&mut r, "orb");
        r.change(to, true);
        assert!(r.blend().is_none());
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
                    let u = Uniforms::new(SMALL, 0.0, DT, Levels::default(), 0.0, 0.0);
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
                let u = Uniforms::new(SMALL, time, dt, levels, time, 0.0);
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
