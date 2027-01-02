//! Everything you can set that isn't part of a patch, as it is when the program
//! starts.

use crate::audio::Source;
use crate::signals::Signal;
use crate::slider::Param;
use crate::spec::{Fields, Place, Read, file};
use crate::yours::lay;

pub const SHIPPED: &str = include_str!("settings.toml");

/// What a trigger can do, in the order of its slider.
pub const DOES: [&str; 5] = ["surprise", "mutate", "swap", "tweak", "preset"];

/// How a terminal shows the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Graphics {
    /// Real pixels through the Kitty graphics protocol.
    Kitty,
    /// Two pixels per character; works in any truecolor terminal.
    Blocks,
}

#[derive(Clone)]
pub struct Settings {
    /// The slider that every component has first.
    pub amount: Param,
    pub input: Source,
    pub sensitivity: Sensitivity,
    pub beat_threshold: Param,
    pub auto: Param,
    pub patch_fade: Param,
    pub component_fade: Param,
    /// Seconds that the triggers wait when you have changed something.
    pub hold: Param,
    /// The drop, the hit and the beat.
    pub triggers: [TriggerSettings; 3],
    /// At most this many components play at once after a change.
    pub most_playing: Param,
    /// What surprises and mutations may connect.
    pub signals: Vec<Signal>,
    /// Of a Kitty frame, in pixels.
    pub longest_side: Param,
    pub fps_kitty: Param,
    pub fps_blocks: Param,
    /// Seconds that the timeline shows.
    pub timeline: Param,
    pub bar: Param,
    pub wave: Param,
    pub slow: Param,
    pub connect: Strengths,
    pub sweep_minutes: f32,
    /// How many patches a sweep keeps in the gallery.
    pub sweep_keep: usize,
    /// `None` for whatever suits the terminal.
    pub graphics: Option<Graphics>,
    /// A patch or a list of components, or blank for the starting rack.
    pub start_patch: String,
    /// Whether the controls are open at the start.
    pub start_open: bool,
    /// Whether it starts with only the picture.
    pub full_screen: bool,
}

/// How loud the sound is taken to be. It changes by a factor and not by a step.
#[derive(Clone, Copy, PartialEq)]
pub struct Sensitivity {
    pub value: f32,
    min: f32,
    max: f32,
    times: f32,
}

impl Sensitivity {
    pub fn louder(&self, gain: f32) -> f32 {
        (gain * self.times).min(self.max)
    }

    pub fn quieter(&self, gain: f32) -> f32 {
        (gain / self.times).max(self.min)
    }
}

#[derive(Clone)]
pub struct TriggerSettings {
    pub on: bool,
    /// The same as it ships.
    pub shipped_on: bool,
    /// What it does is always the first.
    pub params: [Param; 2],
}

/// How strongly a slider follows something at first, as a share of its range: on its
/// own, and if it follows something else already.
#[derive(Clone, Copy)]
pub struct Strengths {
    pub first: f32,
    pub second: f32,
}

/// What moves by itself goes this fast.
#[derive(Clone, Copy)]
pub struct Pace {
    /// Seconds for one component to come in or go out.
    pub fade: f32,
    /// Beats in a bar.
    pub bar: f32,
    /// Seconds for these to go up and down.
    pub wave: f32,
    pub slow: f32,
}

impl Settings {
    pub fn shipped() -> Self {
        Self::read(SHIPPED).expect("the settings that ship are valid")
    }

    /// Those that ship with yours over them, and what is wrong with yours. Fails if
    /// one of the files isn't TOML, or if what ships has a mistake in it.
    pub fn with_yours(shipped: &str, yours: &str) -> Read<(Self, Vec<String>)> {
        let mut first = Self::read(shipped)?;
        let laid = lay(shipped, yours, &|text| Self::read(text).map(drop))?;
        let mut settings = Self::read(&laid.text)?;
        for (now, shipped) in settings.params_mut().into_iter().zip(first.params_mut()) {
            now.compare_to(shipped);
        }
        for (now, shipped) in settings.triggers.iter_mut().zip(&first.triggers) {
            now.shipped_on = shipped.on;
        }
        Ok((settings, laid.mistakes))
    }

    /// Every slider, always in the same order.
    fn params_mut(&mut self) -> Vec<&mut Param> {
        let mut all = vec![
            &mut self.amount,
            &mut self.beat_threshold,
            &mut self.auto,
            &mut self.patch_fade,
            &mut self.component_fade,
            &mut self.hold,
            &mut self.most_playing,
            &mut self.longest_side,
            &mut self.fps_kitty,
            &mut self.fps_blocks,
            &mut self.timeline,
            &mut self.bar,
            &mut self.wave,
            &mut self.slow,
        ];
        all.extend(self.triggers.iter_mut().flat_map(|t| &mut t.params));
        all
    }

    pub fn read(text: &str) -> Read<Self> {
        let set = |f: &mut Fields, key| f.slider(key, Place::Settings);
        file(text, |f| {
            let amount = f.table("every_component", |f| set(f, "amount"))?;
            let (input, sensitivity, beat_threshold) = f.table("sound", |f| {
                let input = f.table("input", |f| {
                    f.text("label")?;
                    let names = Source::ALL.map(Source::name);
                    Ok(Source::ALL[f.one_of("value", &names)?])
                })?;
                let sensitivity = f.table("sensitivity", sensitivity)?;
                Ok((input, sensitivity, set(f, "beat_threshold")?))
            })?;
            let [auto, patch_fade, component_fade, hold] = f.table("change", |f| {
                let auto = f.table("auto", |f| {
                    let (label, on) = (f.text("label")?, f.flag("value")?);
                    Ok(Param::choice("auto", label, 2, usize::from(on)))
                })?;
                Ok([
                    auto,
                    set(f, "patch_fade")?,
                    set(f, "component_fade")?,
                    set(f, "hold")?,
                ])
            })?;
            let triggers = f.table("triggers", |f| {
                Ok([
                    f.table("drop", |f| trigger(f, "break"))?,
                    f.table("hit", |f| trigger(f, "rest"))?,
                    f.table("beat", |f| trigger(f, "rest"))?,
                ])
            })?;
            let (most_playing, signals) = f.table("surprise", |f| {
                Ok((set(f, "most_playing")?, f.signals("signals")?))
            })?;
            let (full_screen, screen) = f.table("screen", |f| {
                let sliders = [
                    set(f, "longest_side")?,
                    set(f, "fps_kitty")?,
                    set(f, "fps_blocks")?,
                    set(f, "timeline")?,
                ];
                Ok((f.flag("full_screen")?, sliders))
            })?;
            let [longest_side, fps_kitty, fps_blocks, timeline] = screen;
            let [bar, wave, slow] = f.table("clocks", |f| {
                Ok([set(f, "bar")?, set(f, "wave")?, set(f, "slow")?])
            })?;
            let connect = f.table("connect", |f| {
                Ok(Strengths {
                    first: f.number_in("first", (0.0, 1.0))? as f32,
                    second: f.number_in("second", (0.0, 1.0))? as f32,
                })
            })?;
            let (sweep_minutes, sweep_keep) = f.table("sweep", |f| {
                let minutes = f.number_in("minutes", (0.0, 10_000.0))? as f32;
                Ok((minutes, f.number_in("keep", (1.0, 1000.0))? as usize))
            })?;
            let (graphics, start_patch, start_open) = f.table("start", |f| {
                let names = ["auto", "kitty", "blocks"];
                let all = [None, Some(Graphics::Kitty), Some(Graphics::Blocks)];
                let graphics = all[f.one_of("graphics", &names)?];
                let open = f.one_of("sidebar", &["none", "rack"])? == 1;
                Ok((graphics, f.text("patch")?.to_owned(), open))
            })?;
            Ok(Self {
                amount,
                input,
                sensitivity,
                beat_threshold,
                auto,
                patch_fade,
                component_fade,
                hold,
                triggers,
                most_playing,
                signals,
                longest_side,
                fps_kitty,
                fps_blocks,
                timeline,
                bar,
                wave,
                slow,
                connect,
                sweep_minutes,
                sweep_keep,
                graphics,
                start_patch,
                start_open,
                full_screen,
            })
        })
    }

    pub fn pace(&self) -> Pace {
        Pace {
            fade: self.component_fade.value,
            bar: self.bar.value,
            wave: self.wave.value,
            slow: self.slow.value,
        }
    }
}

fn sensitivity(f: &mut Fields) -> Read<Sensitivity> {
    f.text("label")?;
    let (min, max) = f.ends("range")?;
    if min <= 0.0 {
        return Err(f.wrong("range", "`range` has to start above 0"));
    }
    let times = f.number("times")?;
    if times <= 1.0 {
        return Err(f.wrong("times", "`times` has to be more than 1"));
    }
    Ok(Sensitivity {
        value: f.number_in("value", (min, max))? as f32,
        min: min as f32,
        max: max as f32,
        times: times as f32,
    })
}

fn trigger(f: &mut Fields, other: &'static str) -> Read<TriggerSettings> {
    let on = f.flag("on")?;
    let does = f.table("does", |f| {
        let label = f.text("label")?;
        let does = f.one_of("value", &DOES)?;
        Ok(Param::choice("does", label, DOES.len(), does))
    })?;
    Ok(TriggerSettings {
        on,
        shipped_on: on,
        params: [does, f.slider(other, Place::Settings)?],
    })
}

#[cfg(test)]
impl Settings {
    /// For tests, which then don't depend on what ships.
    pub fn fixed() -> Self {
        Self::read(include_str!("fixtures/settings.toml")).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_name_the_line() {
        for (from, to, want) in [
            ("\"system\"", "\"radio\"", "one of system, demo, mic"),
            ("times = 1.25", "times = 1", "more than 1"),
            ("[0.125, 8]", "[0, 8]", "above 0"),
            ("\"mutate\"", "\"dance\"", "surprise, mutate, swap"),
            ("minutes = 10", "minutes = -1", "from 0 to 10000"),
            ("\"wave\"]", "\"waves\"]", "no signal called waves"),
            ("value = 45, unit", "value = 45, follows", "no `follows`"),
            ("keep = 48", "keep = 48\nkept = 1", "no `kept` goes here"),
        ] {
            assert!(SHIPPED.contains(from), "{from}");
            let before = SHIPPED.split(from).next().unwrap();
            let at = before.matches('\n').count() + 1 + to.matches('\n').count();
            let error = Settings::read(&SHIPPED.replacen(from, to, 1))
                .err()
                .expect(to);
            assert!(error.starts_with(&format!("line {at}: ")), "{at}: {error}");
            assert!(error.contains(want), "{error}");
        }
    }

    #[test]
    fn yours_go_over_what_ships() {
        let yours = "change.patch_fade = 5\nsound.sensitivity = 2\ntriggers.hit = { on = false, does = \"swap\", rest = 99 }\n\n[start]\npatch = \"slow cube\"\nsidebar = \"settings\"\n";
        let (s, mistakes) = Settings::with_yours(SHIPPED, yours).unwrap();
        let fade = &s.patch_fade;
        assert!(fade.default == 5.0 && fade.is_yours() && fade.shipped.0 == 3.0);
        assert!(s.sensitivity.value == 2.0 && s.start_patch == "slow cube" && !s.start_open);
        let [_, hit, beat] = &s.triggers;
        assert!(!hit.on && hit.shipped_on && hit.params[0].value == 2.0);
        assert_eq!(
            (hit.params[1].value, beat.params[1].is_yours()),
            (60.0, false)
        );
        assert_eq!(mistakes.len(), 2, "{mistakes:?}");
        assert!(mistakes[0].starts_with("line 3: `rest` has to be from 1 to 60"));
        assert!(mistakes[1].starts_with("line 7: `sidebar` has to be one of none, rack"));
        let bad = "sound = 3\nclock.bar = 2\nconnect.first = 7\nsurprise.signals = []\nscreen.timeline.unit = \"h\"";
        let (_, mistakes) = Settings::with_yours(SHIPPED, bad).unwrap();
        assert_eq!(mistakes.len(), 5, "{mistakes:?}");
    }

    #[test]
    fn sensitivity_stays_in_range() {
        let s = Settings::fixed().sensitivity;
        assert_eq!((s.louder(1.0), s.quieter(1.0)), (1.25, 0.8));
        assert_eq!((s.louder(7.9), s.quieter(0.13)), (8.0, 0.125));
    }
}
