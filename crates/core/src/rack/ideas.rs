//! Keeps a few good ideas ready for `g` and `m`. Trying one out takes about as
//! long as drawing a hundred frames, so a thread with its own line to the GPU
//! does that, and the picture never has to wait.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::evolve::{GLIMPSE, Moment, SMALL, audition};
use super::patches::to_text;
use super::{Rack, Slot};
use crate::render::Renderer;
use crate::settings::{Name, Pace};

/// Give up looking for something good after this many duds.
const TRIES: usize = 12;
/// How many to have ready, the most urgent first. A surprise stays good until
/// what is locked changes, but the others only suit the patch they were made for.
const STOCK: [(Wish, usize); 5] = [
    (Wish::Surprise, 1),
    (Wish::Mutate, 1),
    (Wish::Tweak, 1),
    (Wish::Swap, 1),
    (Wish::Surprise, 3),
];
/// Don't start on new ones while a slider is still being dragged.
const SETTLED: Duration = Duration::from_millis(300);

/// Something asked for with a key, or by a trigger.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    /// A new patch, but for what is locked.
    Surprise,
    /// A few small changes of any kind.
    Mutate,
    /// One component more or less.
    Swap,
    /// Only the sliders, and what they follow.
    Tweak,
    /// Something you saved. That needs no trying out.
    Preset,
}

impl Wish {
    /// In the order of the positions of `Does`.
    pub const ALL: [Self; 5] = [
        Self::Surprise,
        Self::Mutate,
        Self::Swap,
        Self::Tweak,
        Self::Preset,
    ];
}

struct Idea {
    wish: Wish,
    slots: Vec<Slot>,
    /// What to say about it.
    message: String,
}

pub struct Ideas {
    helper: Option<Helper>,
    /// The helper broke, so there won't be any more.
    pub(super) stopped: bool,
    ready: Vec<Idea>,
    /// The one that the helper is busy with, and its number.
    trying: Option<(u64, Idea)>,
    /// For each kind of wish but a preset, what the ideas were based on, and how
    /// many duds there have been in a row.
    basis: [String; 4],
    duds: [usize; 4],
    changed: Instant,
}

impl Ideas {
    pub(super) fn new() -> Self {
        Self {
            helper: None,
            stopped: false,
            ready: Vec::new(),
            trying: None,
            basis: Default::default(),
            duds: [0; 4],
            changed: Instant::now(),
        }
    }

    /// Drops everything, as what it was made from is no longer the same.
    pub(super) fn start_over(&mut self) {
        self.ready.clear();
        self.trying = None;
        self.duds = [0; 4];
        self.changed = Instant::now();
    }

    /// Drops the ideas that no longer fit. Returns whether the patch has changed.
    fn check(&mut self, basis: [String; 4]) -> bool {
        let changed = self.basis[Wish::Mutate as usize] != basis[Wish::Mutate as usize];
        for (wish, new) in Wish::ALL.into_iter().zip(basis) {
            let old = &mut self.basis[wish as usize];
            if *old != new {
                *old = new;
                self.duds[wish as usize] = 0;
                self.changed = Instant::now();
                self.ready.retain(|i| i.wish != wish);
                self.trying.take_if(|(_, i)| i.wish == wish);
            }
        }
        changed
    }

    /// Hears from the helper. Fails if it has stopped.
    fn listen(&mut self) -> Result<(), ()> {
        let Some(helper) = &self.helper else {
            return Ok(());
        };
        loop {
            let (number, good) = match helper.verdicts.try_recv() {
                Ok(verdict) => verdict,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(()),
            };
            // Others were given up on.
            if let Some((_, idea)) = self.trying.take_if(|(n, _)| *n == number) {
                let duds = &mut self.duds[idea.wish as usize];
                *duds = if good { 0 } else { *duds + 1 };
                if good {
                    self.ready.push(idea);
                }
            }
        }
    }

    /// What to look for next, if nobody is waiting. Leaves out what nothing
    /// would ask for.
    fn missing(&self, useful: impl Fn(Wish) -> bool) -> Option<Wish> {
        let lacking = |(wish, enough): &(Wish, usize)| {
            let ready = self.ready.iter().filter(|i| i.wish == *wish).count();
            ready < *enough && self.duds[*wish as usize] < TRIES
        };
        let settled = self.changed.elapsed() >= SETTLED;
        STOCK
            .into_iter()
            .filter(|(wish, _)| useful(*wish))
            .find(lacking)
            .filter(|_| settled)
            .map(|s| s.0)
    }
}

impl Rack {
    pub(super) fn has_idea(&self, wish: Wish) -> bool {
        if wish == Wish::Preset {
            return !self.presets().is_empty();
        }
        self.ideas.ready.iter().any(|i| i.wish == wish)
    }

    /// Makes those that are ready for this wish come to something else.
    #[cfg(test)]
    pub(super) fn replace_ideas(&mut self, wish: Wish, slots: &[Slot]) {
        let ready = self.ideas.ready.iter_mut().filter(|i| i.wish == wish);
        ready.for_each(|i| i.slots = slots.to_vec());
    }

    pub(super) fn ask(&mut self, wish: Wish) {
        self.wish = Some(wish);
        self.changes.on_beat = false;
        self.changes.takes_over = false;
        if let Some(duds) = self.ideas.duds.get_mut(wish as usize) {
            *duds = 0;
        }
    }

    /// Does what was asked for as soon as there is a good idea, and has more
    /// ideas tried out for next time.
    pub fn grant(&mut self) {
        self.try_to_grant();
        // Even if nothing came of it, or what you do next would be taken for it.
        self.auto.expected = false;
    }

    fn try_to_grant(&mut self) {
        if self.in_gallery() {
            self.wish = None;
            return;
        }
        if self.ideas.helper.is_none() {
            // Compiling takes a while, so start at once. Nobody waits for the
            // verdict on an empty patch.
            self.ideas.helper = Some(Helper::new());
            self.send(Vec::new());
        }
        self.notice_changes();
        if self.wish.take_if(|w| *w == Wish::Preset).is_some() {
            self.play_preset();
            self.notice_changes();
            return;
        }
        if self.ideas.listen().is_err() {
            let news = !std::mem::replace(&mut self.ideas.stopped, true);
            self.ideas.ready.clear();
            if self.wish.take().is_some() || news {
                self.message = "no more new ideas until a restart".into();
            }
            return;
        }
        if let Some(wish) = self.wish {
            if let Some(i) = self.ideas.ready.iter().position(|i| i.wish == wish) {
                let idea = self.ideas.ready.remove(i);
                self.carry_out(idea);
                // At once, or what you do next would be taken for a part of this.
                self.notice_changes();
                return;
            }
            if self.ideas.duds[wish as usize] >= TRIES {
                self.wish = None;
                self.message = "no good ideas that time; try again".into();
                return;
            }
            self.message = "trying out ideas...".into();
        }
        self.try_another();
    }

    /// Drops the ideas that no longer fit, and has auto mode wait if the patch was
    /// changed by hand.
    pub(super) fn notice_changes(&mut self) {
        let basis = self.basis();
        if self.ideas.check(basis) {
            self.auto.changed(self.config[Name::Hold].value);
        }
    }

    /// What the ideas for each wish depend on.
    fn basis(&mut self) -> [String; 4] {
        // A surprise replaces everything but what is locked.
        let mut surprise = format!("{}\n", self.shaders);
        for slot in self.whole_list() {
            if slot.locked {
                surprise += &to_text([&slot]);
            } else {
                surprise += &slot.component;
                surprise.push('\n');
            }
        }
        // Those that are out as well, as they may come in.
        let patch = to_text(self.slots.iter().filter(|s| !s.leaving));
        let patch = format!("{}\n{patch}", self.shaders);
        [surprise, patch.clone(), patch.clone(), patch]
    }

    /// Gives the helper something to do, if it should be doing something else.
    fn try_another(&mut self) {
        let busy = self.ideas.trying.as_ref().map(|(_, idea)| idea.wish);
        let wish = match (self.wish, busy) {
            (None, Some(_)) => return,
            (Some(wish), Some(busy)) if wish == busy => return,
            (Some(wish), _) => wish,
            (None, None) => match self.ideas.missing(|wish| self.is_useful(wish)) {
                Some(wish) => wish,
                None => return,
            },
        };
        let (slots, message) = match wish {
            Wish::Surprise => (
                self.surprise(),
                "u goes back   k keeps the selected one".into(),
            ),
            _ => match self.mutate(wish) {
                Some(changed) => changed,
                None => {
                    self.ideas.duds[wish as usize] = TRIES;
                    if self.wish.take().is_some() {
                        self.message = "nothing to change: it's all locked or out".into();
                    }
                    return;
                }
            },
        };
        if let Some(number) = self.send(slots.clone()) {
            self.ideas.trying = Some((
                number,
                Idea {
                    wish,
                    slots,
                    message,
                },
            ));
        }
    }

    /// Sends an idea to the helper, with the shaders if it has old ones, and
    /// returns its number.
    fn send(&mut self, slots: Vec<Slot>) -> Option<u64> {
        let helper = self.ideas.helper.as_mut()?;
        let shaders = (helper.shaders != Some(self.shaders)).then(|| {
            let working = |c: &super::Component| Some((c.name.clone(), c.working.clone()?));
            self.components.iter().filter_map(working).collect()
        });
        helper.shaders = Some(self.shaders);
        Some(helper.try_out(slots, self.config.pace(), shaders))
    }

    fn carry_out(&mut self, idea: Idea) {
        let named = idea.wish != Wish::Surprise;
        let mut slots = idea.slots;
        if !named {
            // What the surprise doesn't use may have been set differently since.
            for (slot, now) in slots.iter_mut().zip(self.whole_list()) {
                if slot.locked {
                    let on = slot.on;
                    *slot = Slot { on, ..now };
                } else if !slot.on {
                    *slot = match now.put_away() {
                        Some(yours) => yours,
                        None => self.make(&now.component).map_or(now, Slot::out),
                    };
                }
            }
        }
        let to = Moment {
            slots,
            selected: self.selected,
            // A surprise is a new thing, so saving asks for a new name.
            patch: self.patch.clone().filter(|_| named),
            saved: self.saved.clone().filter(|_| named),
        };
        let knob = self.knob;
        self.change(to, true);
        self.knob = knob.min(self.own().len().saturating_sub(1));
        self.message = idea.message;
    }
}

struct Job {
    number: u64,
    /// The names and sources of all the components, if any have changed.
    shaders: Option<Vec<(String, String)>>,
    slots: Vec<Slot>,
    pace: Pace,
}

/// The thread that tries out ideas.
struct Helper {
    jobs: Option<Sender<Job>>,
    /// The number of a job, and whether the idea was good.
    verdicts: Receiver<(u64, bool)>,
    /// The only job that still matters. It drops any other.
    latest: Arc<AtomicU64>,
    /// Which shaders it has.
    shaders: Option<u32>,
    thread: Option<JoinHandle<()>>,
}

/// In place of the latest job, to finish.
const STOP: u64 = u64::MAX;

impl Helper {
    fn new() -> Self {
        let (jobs, inbox) = channel();
        let (outbox, verdicts) = channel();
        let latest = Arc::new(AtomicU64::new(0));
        let current = latest.clone();
        Self {
            jobs: Some(jobs),
            verdicts,
            latest,
            shaders: None,
            thread: Some(thread::spawn(move || work(&inbox, &outbox, &current))),
        }
    }

    /// Drops what it was doing for this, and returns its number.
    fn try_out(&self, slots: Vec<Slot>, pace: Pace, shaders: Option<Vec<(String, String)>>) -> u64 {
        let number = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(jobs) = &self.jobs {
            // If it has stopped, `listen` will notice.
            let _ = jobs.send(Job {
                number,
                shaders,
                slots,
                pace,
            });
        }
        number
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.latest.store(STOP, Ordering::Relaxed);
        self.jobs = None;
        // Leaving in the middle of a drawing could upset the GPU driver.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn work(jobs: &Receiver<Job>, verdicts: &Sender<(u64, bool)>, latest: &AtomicU64) {
    let Ok(mut renderer) = Renderer::new(SMALL.0, SMALL.1) else {
        return;
    };
    let mut loaded = HashMap::new();
    for job in jobs {
        for (name, source) in job.shaders.into_iter().flatten() {
            if latest.load(Ordering::Relaxed) == STOP {
                return;
            }
            if loaded.get(&name) != Some(&source) {
                // It compiled before, so it should now.
                let _ = renderer.load_component(&name, &source);
                loaded.insert(name, source);
            }
        }
        let go_on = || latest.load(Ordering::Relaxed) == job.number;
        let good = audition(&mut renderer, &job.slots, job.pace, GLIMPSE, &go_on).is_ok();
        if verdicts.send((job.number, good)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{KeyCode, KeyEvent, KeyModifiers};

    fn rack(names: &str) -> Rack {
        let mut renderer = Renderer::new(64, 36).unwrap();
        let mut r = Rack::fixed();
        r.compile(&mut renderer);
        r.fill(names).unwrap();
        r
    }

    fn press(r: &mut Rack, c: char) {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(r.play(key) || r.key(key));
    }

    fn ready(r: &Rack, wish: Wish) -> usize {
        r.ideas.ready.iter().filter(|i| i.wish == wish).count()
    }

    /// Runs frames until this holds.
    fn wait(r: &mut Rack, until: impl Fn(&Rack) -> bool) {
        let begun = Instant::now();
        while !until(r) {
            assert!(begun.elapsed().as_secs() < 60, "{}", r.message);
            r.grant();
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn stocked(r: &Rack) -> bool {
        ready(r, Wish::Surprise) == 3 && ready(r, Wish::Mutate) == 1
    }

    #[test]
    fn it_goes_on_without_the_helper() {
        let mut r = rack("cube,twist");
        wait(&mut r, stocked);
        let before = r.to_text();
        // As if it had panicked.
        r.ideas.helper.as_mut().unwrap().verdicts = channel().1;
        r.grant();
        assert!(r.message.contains("no more") && r.auto_status() == "auto stopped");
        r.message.clear();
        r.grant();
        assert!(r.message.is_empty() && r.to_text() == before); // said once
        press(&mut r, 'm');
        r.grant();
        assert!(r.message.contains("no more") && r.wish.is_none());
    }

    #[test]
    fn ideas_are_ready_before_they_are_asked_for() {
        let mut r = rack("cube,twist,trails");
        wait(&mut r, stocked);
        // It rests when there is enough.
        r.grant();
        assert!(r.ideas.trying.is_none());
        let mut before = r.to_text();
        for left in [2, 1, 0] {
            press(&mut r, 'g');
            r.grant(); // at once
            assert!(r.wish.is_none() && r.to_text() != before);
            assert_eq!(ready(&r, Wish::Surprise), left);
            before = r.to_text();
        }
        wait(&mut r, stocked);
        press(&mut r, 'm');
        r.grant();
        assert!(r.wish.is_none() && r.to_text() != before);
        // The next mutation has to start from this one.
        r.grant();
        assert_eq!((ready(&r, Wish::Mutate), ready(&r, Wish::Surprise)), (0, 3));
    }

    #[test]
    fn ideas_keep_up_with_the_rack() {
        let mut r = rack("cube,twist,trails");
        wait(&mut r, stocked);
        // The surprises don't mind a slider, but don't undo it either.
        let max = r.slots[0].knobs[2].param.max;
        r.by_hand(2, |k| k.param.set(max));
        r.grant();
        assert_eq!((ready(&r, Wish::Mutate), ready(&r, Wish::Surprise)), (0, 3));
        r.ideas.ready.retain(|i| {
            let cube = i.slots.iter().find(|s| s.component == "cube");
            !cube.unwrap().on
        });
        if ready(&r, Wish::Surprise) > 0 {
            press(&mut r, 'g');
            r.grant();
            let cube = r.slots.iter().find(|s| s.component == "cube").unwrap();
            assert!(!cube.on && cube.knobs[2].param.value == max);
        }
        // They do mind what is locked.
        press(&mut r, 'k');
        r.grant();
        assert!(r.ideas.ready.is_empty());
    }

    #[test]
    fn waiting_ends_one_way_or_another() {
        // Undo while waiting means that the wish is off.
        let mut r = rack("cube,twist");
        r.toggle(1);
        r.remember();
        press(&mut r, 'm');
        r.grant();
        assert!(r.wish.is_some() && r.message.contains("trying"));
        press(&mut r, 'u');
        assert!(r.wish.is_none());
        // Nothing here can be any good, and it doesn't go on trying for ever.
        for slot in &mut r.slots {
            slot.locked = slot.is_source;
            slot.on = slot.is_source;
            slot.knobs[0].param.value = 0.0;
        }
        r.components.retain(|c| !c.is_source);
        wait(&mut r, |r| {
            r.ideas.trying.is_none() && r.ideas.duds[..2] == [TRIES; 2]
        });
        press(&mut r, 'g');
        wait(&mut r, |r| r.wish.is_none());
        assert!(r.message.contains("no good ideas"), "{}", r.message);
    }
    #[test]
    fn what_a_surprise_switches_off_is_as_it_came_or_as_you_tuned_it() {
        let mut r = Rack::fixed();
        r.start(None).unwrap(); // the hexagons, the cube and the trails
        r.select(
            r.slots.iter().position(|s| s.component == "cube").unwrap(),
            true,
        );
        press(&mut r, '>'); // nothing yet, as the size follows no clock
        r.by_hand(1, |k| k.param.set(1.5));
        let mut slots = r.slots.clone();
        for slot in &mut slots {
            slot.on = slot.component == "orb";
            slot.knobs[1].param.value = slot.knobs[1].param.max;
        }
        r.carry_out(Idea {
            wish: Wish::Surprise,
            slots,
            message: String::new(),
        });
        for slot in &r.slots {
            match slot.component.as_str() {
                "orb" => assert!(slot.on),
                "cube" => assert_eq!(slot.knobs[1].param.value, 1.5),
                name => assert!(!slot.on && slot.is_as_it_came(), "{name}"),
            }
        }
        // The cube isn't part of this one.
        assert!(r.to_text().contains("orb") && !r.to_text().contains("cube"));
    }
}
