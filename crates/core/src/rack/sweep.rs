//! Fills the gallery without anyone watching. It makes up patches, throws out
//! the duds, and keeps the ones that look the least like each other.
//!
//! There is no score for beauty: when that was tried, neither simple measures
//! nor Claude clearly matched what a person picked. So this finds variety, and
//! you choose. What you save is used as a parent, and so steers the next sweep.

use std::collections::BTreeSet;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::evolve::{SMALL, audition};
use super::ideas::Wish;
use super::patches::numbered;
use super::{Rack, Slot};
use crate::render::Renderer;
use crate::settings::Pace;

/// Patches in a full gallery: about as many as anyone will look through.
/// Seconds that each idea plays for. Some only go wrong after a while.
const TRIAL: f32 = 5.0;
/// The nearly empty ones differ from everything else, so they would collect in
/// the gallery. This many components and this share of lit pixels keep them out.
const FEWEST_PARTS: usize = 3;
const LEAST_LIT: f32 = 0.15;
/// Anything closer than this to what you have judged isn't shown again. In a
/// gallery of 50, half of the tweaks were this close to their parent, a quarter of
/// the mutations, and nothing that was new or had a component more or less.
const TOO_CLOSE: f32 = 0.1;
const NUMBERS: usize = 8;

/// What a patch looks like, roughly, for telling patches apart.
struct Look {
    /// Each about 0 to 1.
    numbers: [f32; NUMBERS],
    parts: BTreeSet<String>,
    lit: f32,
}

impl Look {
    fn new(film: &[Vec<u8>], slots: &[Slot]) -> Self {
        let (wide, high) = (SMALL.0 as usize, SMALL.1 as usize);
        // Four frames a second, at odd moments so as not to follow the beat.
        let frames: Vec<&Vec<u8>> = film.iter().step_by(17).collect();
        let mut sums = [0.0; NUMBERS];
        for frame in &frames {
            let light: Vec<f32> = frame
                .chunks(4)
                .map(|p| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32)
                .collect();
            let (mut warm, mut yellow, mut vivid) = (0.0, 0.0, 0.0);
            for p in frame.chunks(4) {
                let [r, g, b] = [0, 1, 2].map(|c| p[c] as f32);
                let (rg, yb) = (r - g, (r + g) / 2.0 - b);
                warm += rg;
                yellow += yb;
                vivid += rg.hypot(yb);
            }
            let (mut detail, mut lopsided, mut middle) = (0.0, 0.0, 0.0);
            for (i, l) in light.iter().enumerate() {
                let (x, y) = (i % wide, i / wide);
                if x + 1 < wide {
                    detail += (l - light[i + 1]).abs();
                }
                if y + 1 < high {
                    detail += (l - light[i + wide]).abs();
                }
                lopsided += (l - light[y * wide + wide - 1 - x]).abs();
                if (wide / 4..wide * 3 / 4).contains(&x) && (high / 4..high * 3 / 4).contains(&y) {
                    middle += l;
                }
            }
            let count = light.len() as f32;
            let all = light.iter().sum::<f32>() + 1.0;
            let now = [
                (all / count / 255.0).sqrt(),
                vivid / count / 120.0,
                0.5 + 0.5 * warm / (vivid + 1.0),
                0.5 + 0.5 * yellow / (vivid + 1.0),
                detail / count / 60.0,
                lopsided / all / 1.5,
                middle / all,
                0.0,
            ];
            for (sum, n) in sums.iter_mut().zip(now) {
                *sum += n / frames.len() as f32;
            }
        }
        let moved: u64 = film
            .windows(2)
            .step_by(5)
            .flat_map(|w| w[0].iter().zip(&w[1]))
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum();
        let lit: usize = frames
            .iter()
            .map(|f| {
                f.chunks(4)
                    .filter(|p| p[..3].iter().any(|c| *c > 40))
                    .count()
            })
            .sum();
        let compared = film.windows(2).step_by(5).count() * wide * high * 3;
        sums[NUMBERS - 1] = (moved as f32 / compared.max(1) as f32 / 30.0).sqrt();
        Self {
            numbers: sums.map(|n| n.clamp(0.0, 1.0)),
            lit: lit as f32 / (frames.len().max(1) * wide * high) as f32,
            parts: parts(slots),
        }
    }

    fn is_bare(&self) -> bool {
        self.parts.len() < FEWEST_PARTS || self.lit < LEAST_LIT
    }

    fn distance(&self, other: &Self) -> f32 {
        let squares: f32 = self
            .numbers
            .iter()
            .zip(&other.numbers)
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
        squares.sqrt() + apart(&self.parts, &other.parts)
    }
}

/// The components that play.
fn parts(slots: &[Slot]) -> BTreeSet<String> {
    let on = slots.iter().filter(|s| s.on);
    on.map(|s| s.component.clone()).collect()
}

/// Different components usually mean a different idea, even when the numbers
/// happen to be close.
fn apart(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f32 {
    let shared = a.intersection(b).count() as f32;
    let either = a.union(b).count().max(1) as f32;
    0.5 * (1.0 - shared / either)
}

/// A patch that you have judged.
struct Judged {
    slots: Vec<Slot>,
    parts: BTreeSet<String>,
    /// Only known once something has the same components, as it takes a while.
    look: Option<Look>,
}

struct Kept {
    file: String,
    text: String,
    look: Look,
}

struct Sweep {
    folder: &'static str,
    full: usize,
    kept: Vec<Kept>,
    /// Patches that you saved.
    saved: Vec<String>,
    judged: Vec<Judged>,
    /// The number of the next file.
    next: usize,
    tried: usize,
    duds: usize,
    /// How many were too close to what you have judged.
    known: usize,
}

impl Sweep {
    /// Carries on from what is in the gallery already. `progress` is told how
    /// many of how many it has looked at, and says whether to go on.
    fn open(
        rack: &mut Rack,
        renderer: &mut Renderer,
        full: usize,
        progress: impl Fn(usize, usize) -> bool,
    ) -> Result<Self, String> {
        let store = rack.store.as_ref().ok_or("no home folder to save in")?;
        let mut sweep = Self {
            folder: store.gallery(),
            full,
            kept: Vec::new(),
            saved: store.saved(),
            judged: Vec::new(),
            next: 1,
            tried: 0,
            duds: 0,
            known: 0,
        };
        let (judged, files) = (store.judged(), store.numbered(sweep.folder));
        for text in judged {
            if rack.replace(&text).is_ok() {
                let slots = std::mem::take(&mut rack.slots);
                sweep.judged.push(Judged {
                    parts: parts(&slots),
                    slots,
                    look: None,
                });
            }
        }
        let count = files.len();
        for (i, (number, file)) in files.into_iter().enumerate() {
            if !progress(i, count) {
                break;
            }
            sweep.next = sweep.next.max(number + 1);
            let text = rack.store.as_ref().map(|s| s.files.read(&file));
            let Some(Ok(text)) = text else {
                continue;
            };
            if rack.replace(&text).is_ok()
                && let Ok(film) =
                    audition(renderer, &rack.slots, rack.config.pace(), TRIAL, &|| true)
            {
                let look = Look::new(&film, &rack.slots);
                sweep.kept.push(Kept { file, text, look });
            }
        }
        Ok(sweep)
    }

    /// Tries one idea.
    fn step(&mut self, rack: &mut Rack, renderer: &mut Renderer) -> io::Result<()> {
        let slots = self.idea(rack);
        self.try_out(slots, rack, renderer)
    }

    fn try_out(
        &mut self,
        slots: Vec<Slot>,
        rack: &mut Rack,
        renderer: &mut Renderer,
    ) -> io::Result<()> {
        self.tried += 1;
        let Ok(film) = audition(renderer, &slots, rack.config.pace(), TRIAL, &|| true) else {
            self.duds += 1;
            return Ok(());
        };
        let look = Look::new(&film, &slots);
        if look.is_bare() {
            self.duds += 1;
            return Ok(());
        }
        if self.is_judged(&look, rack.config.pace(), renderer) {
            self.known += 1;
            return Ok(());
        }
        let mut old = None;
        if self.kept.len() >= self.full {
            let nearest = self
                .kept
                .iter()
                .map(|k| k.look.distance(&look))
                .fold(f32::MAX, f32::min);
            match self.closest() {
                Some((spare, apart)) if nearest > apart => old = Some(spare),
                _ => return Ok(()),
            }
        }
        rack.slots = slots.into_iter().filter(|s| s.on).collect();
        let text = rack.to_text();
        let file = numbered(self.folder, self.next);
        let nowhere = || io::Error::other("no home folder");
        let files = &rack.store.as_ref().ok_or_else(nowhere)?.files;
        // The new one first, so that being stopped here loses nothing.
        files.write(&file, &text)?;
        self.next += 1;
        if let Some(i) = old {
            let _ = files.remove(&self.kept.swap_remove(i).file);
        }
        self.kept.push(Kept { file, text, look });
        Ok(())
    }

    /// Whether you have judged something very much like this.
    fn is_judged(&mut self, look: &Look, pace: Pace, renderer: &mut Renderer) -> bool {
        // What can't be drawn any more can't be compared either.
        self.judged.retain_mut(|j| {
            if j.look.is_none() && apart(&j.parts, &look.parts) < TOO_CLOSE {
                let film = audition(renderer, &j.slots, pace, TRIAL, &|| true);
                j.look = film.ok().map(|f| Look::new(&f, &j.slots));
                return j.look.is_some();
            }
            true
        });
        let mut looks = self.judged.iter().filter_map(|j| j.look.as_ref());
        looks.any(|l| l.distance(look) < TOO_CLOSE)
    }

    /// The most alike two in the gallery: the one that would be missed less,
    /// and how far apart they are.
    fn closest(&self) -> Option<(usize, f32)> {
        let apart = |i: usize, j: usize| self.kept[i].look.distance(&self.kept[j].look);
        let all = 0..self.kept.len();
        let (i, j) = all
            .clone()
            .flat_map(|i| (0..i).map(move |j| (i, j)))
            .min_by(|a, b| apart(a.0, a.1).total_cmp(&apart(b.0, b.1)))?;
        let to_others = |one: usize| {
            all.clone()
                .filter(|k| *k != i && *k != j)
                .map(|k| apart(one, k))
                .fold(f32::MAX, f32::min)
        };
        let spare = if to_others(i) < to_others(j) { i } else { j };
        Some((spare, apart(i, j)))
    }

    /// Something new, a mutation, or the sources of one patch with the
    /// operators of another. What is hidden is left out.
    fn idea(&self, rack: &mut Rack) -> Vec<Slot> {
        let choice = rack.rng.below(3);
        let first = self.parent(rack);
        if let Some(first) = first.filter(|_| choice > 0)
            && rack.replace(&first).is_ok()
        {
            rack.drop_hidden();
            if choice == 1 {
                if let Some((slots, _)) = rack.mutate(Wish::Mutate) {
                    return slots;
                }
            } else if let Some(second) = self.parent(rack).filter(|p| *p != first) {
                let mut slots = std::mem::take(&mut rack.slots);
                if rack.replace(&second).is_ok() {
                    rack.drop_hidden();
                    slots.retain(|s| s.is_source);
                    slots.extend(rack.slots.drain(..).filter(|s| !s.is_source));
                    return slots;
                }
            }
        }
        rack.slots.clear();
        rack.surprise()
    }

    /// Half the time one that you saved, if there are any.
    fn parent(&self, rack: &mut Rack) -> Option<String> {
        let saved = (!self.saved.is_empty()).then(|| rack.rng.below(self.saved.len()));
        let kept = (!self.kept.is_empty()).then(|| rack.rng.below(self.kept.len()));
        match (saved, kept) {
            (Some(i), Some(_)) if rack.rng.below(2) == 0 => Some(self.saved[i].clone()),
            (_, Some(i)) => Some(self.kept[i].text.clone()),
            (Some(i), None) => Some(self.saved[i].clone()),
            (None, None) => None,
        }
    }
}

impl Rack {
    /// Puts a patch in place of everything, with nothing fading or locked.
    fn replace(&mut self, text: &str) -> Result<(), String> {
        self.slots.clear();
        self.apply(text)?;
        self.slots.iter_mut().for_each(|s| s.locked = false);
        Ok(())
    }

    fn drop_hidden(&mut self) {
        let config = &self.config;
        let listed = |s: &Slot| config.lists(&s.component, s.is_source);
        self.slots.retain(listed);
    }

    /// Fills the gallery until the time is up or it is told to stop, and returns what
    /// came of that. Until then, `show` is told how far it is. This uses the rack to
    /// work in, so whatever was in it is lost.
    pub fn sweep(
        &mut self,
        renderer: &mut Renderer,
        time: Duration,
        stop: &AtomicBool,
        show: impl Fn(String),
    ) -> Result<String, String> {
        self.compile(renderer);
        if let Some(e) = self.error() {
            return Err(format!("shader error: {e}"));
        }
        let full = self.config.sweep_keep;
        let mut sweep = Sweep::open(self, renderer, full, |i, count| {
            show(format!("Looking at the gallery so far: {i} of {count}"));
            !stop.load(Ordering::Relaxed)
        })?;
        let begun = Instant::now();
        let mut shown = None::<Instant>;
        while begun.elapsed() < time && !stop.load(Ordering::Relaxed) {
            sweep
                .step(self, renderer)
                .map_err(|e| format!("could not save to the gallery: {e}"))?;
            if shown.is_none_or(|t| t.elapsed().as_millis() > 250) {
                shown = Some(Instant::now());
                let left = time.saturating_sub(begun.elapsed()).as_secs();
                show(format!(
                    "{}:{:02} left | {} ideas: {} duds, {} seen | {} in the gallery",
                    left / 60,
                    left % 60,
                    sweep.tried,
                    sweep.duds,
                    sweep.known,
                    sweep.kept.len()
                ));
            }
        }
        if sweep.tried == 0 {
            return Ok("Stopped before trying anything new.".into());
        }
        Ok(format!(
            "Tried {} ideas. {} were duds, and {} were too much like ones you have judged.\n\
             The gallery has {} patches.\n\
             Look through them, with your music on: terminal-acid --gallery",
            sweep.tried,
            sweep.duds,
            sweep.known,
            sweep.kept.len()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::patches::patch_of;
    use super::super::patches::{Answer, Store};
    use super::*;
    use crate::storage::Folder;
    use std::fs;

    #[test]
    fn a_sweep_fills_the_gallery_and_then_spreads_it_out() {
        let folder =
            std::env::temp_dir().join(format!("terminal-acid-sweep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let mut renderer = Renderer::new(64, 36).unwrap();
        let mut r = Rack::fixed();
        r.compile(&mut renderer);
        r.store = Some(Store::new(Folder(folder.clone())));
        let mut sweep = Sweep::open(&mut r, &mut renderer, 4, |_, _| true).unwrap();
        while sweep.kept.len() < 4 {
            sweep.step(&mut r, &mut renderer).unwrap();
        }
        let before = sweep.closest().unwrap().1;
        for _ in 0..12 {
            sweep.step(&mut r, &mut renderer).unwrap();
        }
        let after = sweep.closest().unwrap().1;
        assert!(after >= before && before > 0.0, "{before} {after}");
        let store = Store::new(Folder(folder.clone()));
        assert_eq!(store.numbered("gallery").len(), 4);

        // The next one starts from these, and judges them the same.
        let mut again = Sweep::open(&mut r, &mut renderer, 4, |_, _| true).unwrap();
        assert_eq!((again.kept.len(), again.next), (4, sweep.next));
        assert!((again.closest().unwrap().1 - after).abs() < 0.02);

        // What you have judged doesn't come back, whatever became of it.
        let texts = [0, 1].map(|i| again.kept[i].text.clone());
        store.answer(Answer::Unpleasant, &texts[0]).unwrap();
        store.answer(Answer::Yes, &patch_of("gone")).unwrap();
        store.files.write(&store.patch("mine"), &texts[1]).unwrap();
        for file in store.numbered("gallery") {
            store.files.remove(&file.1).unwrap();
        }
        let mut last = Sweep::open(&mut r, &mut renderer, 4, |_, _| true).unwrap();
        assert!(last.judged.iter().all(|j| j.look.is_none()));
        for text in &texts {
            r.replace(text).unwrap();
            let slots = std::mem::take(&mut r.slots);
            last.try_out(slots, &mut r, &mut renderer).unwrap();
        }
        assert_eq!((last.tried, last.known, last.kept.len()), (2, 2, 0));
        for kept in &again.kept[2..] {
            r.replace(&kept.text).unwrap();
            let slots = std::mem::take(&mut r.slots);
            last.try_out(slots, &mut r, &mut renderer).unwrap();
        }
        assert_eq!((last.known, last.kept.len()), (2, 2));

        // Every kind of idea has something to look at.
        again.saved = vec![patch_of("cube locked, twist")];
        for _ in 0..30 {
            let slots = again.idea(&mut r);
            assert!(slots.iter().any(|s| s.on && s.is_source));
            assert!(slots.windows(2).all(|w| w[0].is_source >= w[1].is_source));
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
