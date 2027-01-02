//! Everything you can set that isn't part of a patch.

use std::ops::{Index, IndexMut};

use crate::audio::Source;
use crate::patch::tidy;
use crate::signals::Signal;
use crate::slider::Param;
use crate::spec::{Fields, Place, Read, file};
use crate::yours::lay;

pub const SHIPPED: &str = include_str!("settings.toml");

/// What a trigger can do, in the order of its slider.
pub const DOES: [&str; 5] = ["surprise", "mutate", "swap", "tweak", "preset"];
/// The positions of a switch.
pub const SWITCH: [&str; 2] = ["off", "on"];
/// What it can listen to, in the same order as `Source::ALL`.
const INPUTS: [&str; 3] = ["system", "demo", "mic"];

/// How a terminal shows the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Graphics {
    /// Real pixels through the Kitty graphics protocol.
    Kitty,
    /// Two pixels per character; works in any truecolor terminal.
    Blocks,
}

/// What the sidebar shows. Only one of them is ever open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Rack,
    Settings,
}

/// A setting that is a slider, a switch or a choice. All but the first are in the
/// sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Name {
    /// The slider that every component has first.
    Amount,
    Input,
    /// How loud the sound is taken to be.
    Sensitivity,
    BeatThreshold,
    Auto,
    PatchFade,
    ComponentFade,
    /// Seconds that the triggers wait when you have changed something.
    Hold,
    DropOn,
    DropDoes,
    Break,
    HitOn,
    HitDoes,
    HitRest,
    BeatOn,
    BeatDoes,
    BeatRest,
    /// At most this many components play at once after a change.
    MostPlaying,
    /// Of a Kitty frame, in pixels.
    LongestSide,
    FpsKitty,
    FpsBlocks,
    /// Seconds that the timeline shows.
    Timeline,
    Bar,
    Wave,
    Slow,
}

impl Name {
    /// In the order that `Settings::read` finds them.
    pub const ALL: [Self; 25] = [
        Self::Amount,
        Self::Input,
        Self::Sensitivity,
        Self::BeatThreshold,
        Self::Auto,
        Self::PatchFade,
        Self::ComponentFade,
        Self::Hold,
        Self::DropOn,
        Self::DropDoes,
        Self::Break,
        Self::HitOn,
        Self::HitDoes,
        Self::HitRest,
        Self::BeatOn,
        Self::BeatDoes,
        Self::BeatRest,
        Self::MostPlaying,
        Self::LongestSide,
        Self::FpsKitty,
        Self::FpsBlocks,
        Self::Timeline,
        Self::Bar,
        Self::Wave,
        Self::Slow,
    ];
    /// Those of each trigger: whether it is on, what it does, and how long it waits.
    pub const TRIGGERS: [[Self; 3]; 3] = [
        [Self::DropOn, Self::DropDoes, Self::Break],
        [Self::HitOn, Self::HitDoes, Self::HitRest],
        [Self::BeatOn, Self::BeatDoes, Self::BeatRest],
    ];

    /// Where it is in the file.
    pub fn path(self) -> &'static str {
        [
            "every_component.amount",
            "sound.input",
            "sound.sensitivity",
            "sound.beat_threshold",
            "change.auto",
            "change.patch_fade",
            "change.component_fade",
            "change.hold",
            "triggers.drop.on",
            "triggers.drop.does",
            "triggers.drop.break",
            "triggers.hit.on",
            "triggers.hit.does",
            "triggers.hit.rest",
            "triggers.beat.on",
            "triggers.beat.does",
            "triggers.beat.rest",
            "surprise.most_playing",
            "screen.longest_side",
            "screen.fps_kitty",
            "screen.fps_blocks",
            "screen.timeline",
            "clocks.bar",
            "clocks.wave",
            "clocks.slow",
        ][self as usize]
    }

    /// The names for its positions, if it has those.
    pub fn choices(self) -> &'static [&'static str] {
        match self {
            Self::Input => &INPUTS,
            Self::DropDoes | Self::HitDoes | Self::BeatDoes => &DOES,
            _ if self.is_switch() => &SWITCH,
            _ => &[],
        }
    }

    pub fn is_switch(self) -> bool {
        use Name::*;
        matches!(self, Auto | DropOn | HitOn | BeatOn)
    }

    /// A value as the file has it.
    pub fn write(self, value: f32) -> String {
        match self.choices().get(value as usize) {
            Some(_) if self.is_switch() => (value > 0.5).to_string(),
            Some(name) => format!("\"{name}\""),
            None => tidy(value.into()).to_string(),
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    /// One for each `Name`.
    params: Vec<Param>,
    /// The components that are in the rack, in the order that they are listed in:
    /// sources, then operators. Everything else is hidden.
    pub listed: [Vec<String>; 2],
    /// The same as it ships.
    pub shipped_lists: [Vec<String>; 2],
    /// What surprises and mutations may connect.
    pub signals: Vec<Signal>,
    pub connect: Strengths,
    pub sweep_minutes: f32,
    /// How many patches a sweep keeps in the gallery.
    pub sweep_keep: usize,
    /// `None` for whatever suits the terminal.
    pub graphics: Option<Graphics>,
    /// A patch or a list of components, or blank for the starting rack.
    pub start_patch: String,
    /// What is open at the start.
    pub start_sidebar: Option<Side>,
    /// Whether it starts with only the picture.
    pub full_screen: bool,
}

impl Index<Name> for Settings {
    type Output = Param;

    fn index(&self, name: Name) -> &Param {
        &self.params[name as usize]
    }
}

impl IndexMut<Name> for Settings {
    fn index_mut(&mut self, name: Name) -> &mut Param {
        &mut self.params[name as usize]
    }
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
    /// How many turns those two are ahead, so that they don't jump to another place
    /// when they get another speed.
    pub ahead: [f32; 2],
}

impl Settings {
    pub fn shipped() -> Self {
        Self::read(SHIPPED).expect("the settings that ship are valid")
    }

    /// Those that ship with yours over them, and what is wrong with yours. Fails if
    /// one of the files isn't TOML, or if what ships has a mistake in it.
    pub fn with_yours(shipped: &str, yours: &str) -> Read<(Self, Vec<String>)> {
        let first = Self::read(shipped)?;
        let laid = lay(shipped, yours, &|text| Self::read(text).map(drop))?;
        let mut settings = Self::read(&laid.text)?;
        for (now, shipped) in settings.params.iter_mut().zip(&first.params) {
            now.compare_to(shipped);
        }
        settings.shipped_lists = first.listed;
        Ok((settings, laid.mistakes))
    }

    /// What you have changed in the old ones stays, as far as the ranges let it.
    pub fn keep_changes(&mut self, old: &Self) {
        for (now, old) in self.params.iter_mut().zip(&old.params) {
            if old.changed() {
                now.value = old.value.clamp(now.min, now.max);
            }
        }
    }

    pub fn input(&self) -> Source {
        Source::ALL[self[Name::Input].value as usize]
    }

    pub fn is_on(&self, name: Name) -> bool {
        self[name].value > 0.5
    }

    /// Whether a component is on the list for its kind.
    pub fn lists(&self, component: &str, is_source: bool) -> bool {
        let list = &self.listed[usize::from(!is_source)];
        list.iter().any(|name| name == component)
    }

    pub fn read(text: &str) -> Read<Self> {
        let set = |f: &mut Fields, key| f.slider(key, Place::Settings);
        file(text, |f| {
            let mut all = Vec::new();
            all.push(f.table("every_component", |f| set(f, "amount"))?);
            f.table("sound", |f| {
                all.push(f.table("input", |f| choice(f, "input", &INPUTS))?);
                all.push(f.table("sensitivity", sensitivity)?);
                all.push(set(f, "beat_threshold")?);
                Ok(())
            })?;
            f.table("change", |f| {
                all.push(f.table("auto", |f| {
                    let (label, on) = (f.text("label")?, f.flag("value")?);
                    Ok(Param::choice("auto", label, 2, usize::from(on)))
                })?);
                for key in ["patch_fade", "component_fade", "hold"] {
                    all.push(set(f, key)?);
                }
                Ok(())
            })?;
            let listed = f.table("rack", |f| {
                let mut list = |key| -> Read<Vec<String>> {
                    let mut names: Vec<String> = Vec::new();
                    for name in f.names(key)? {
                        if !names.iter().any(|n| n == name) {
                            names.push(name.to_owned());
                        }
                    }
                    Ok(names)
                };
                Ok([list("sources")?, list("operators")?])
            })?;
            f.table("triggers", |f| {
                for (key, other) in [("drop", "break"), ("hit", "rest"), ("beat", "rest")] {
                    f.table(key, |f| {
                        let on = usize::from(f.flag("on")?);
                        all.push(Param::choice("on", "On", 2, on));
                        all.push(f.table("does", |f| choice(f, "does", &DOES))?);
                        all.push(set(f, other)?);
                        Ok(())
                    })?;
                }
                Ok(())
            })?;
            let signals = f.table("surprise", |f| {
                all.push(set(f, "most_playing")?);
                f.signals("signals")
            })?;
            let full_screen = f.table("screen", |f| {
                for key in ["longest_side", "fps_kitty", "fps_blocks", "timeline"] {
                    all.push(set(f, key)?);
                }
                f.flag("full_screen")
            })?;
            f.table("clocks", |f| {
                for key in ["bar", "wave", "slow"] {
                    all.push(set(f, key)?);
                }
                Ok(())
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
            let (graphics, start_patch, start_sidebar) = f.table("start", |f| {
                let names = ["auto", "kitty", "blocks"];
                let all = [None, Some(Graphics::Kitty), Some(Graphics::Blocks)];
                let graphics = all[f.one_of("graphics", &names)?];
                let names = ["none", "rack", "settings"];
                let all = [None, Some(Side::Rack), Some(Side::Settings)];
                let sidebar = all[f.one_of("sidebar", &names)?];
                Ok((graphics, f.text("patch")?.to_owned(), sidebar))
            })?;
            Ok(Self {
                params: all,
                shipped_lists: listed.clone(),
                listed,
                signals,
                connect,
                sweep_minutes,
                sweep_keep,
                graphics,
                start_patch,
                start_sidebar,
                full_screen,
            })
        })
    }

    pub fn pace(&self) -> Pace {
        Pace {
            fade: self[Name::ComponentFade].value,
            bar: self[Name::Bar].value,
            wave: self[Name::Wave].value,
            slow: self[Name::Slow].value,
            ahead: [0.0; 2],
        }
    }
}

/// One of a few names.
fn choice(f: &mut Fields, name: &str, all: &[&str]) -> Read<Param> {
    let label = f.text("label")?;
    Ok(Param::choice(
        name,
        label,
        all.len(),
        f.one_of("value", all)?,
    ))
}

fn sensitivity(f: &mut Fields) -> Read<Param> {
    let label = f.text("label")?.to_owned();
    let (min, max) = f.ends("range")?;
    if min <= 0.0 {
        return Err(f.wrong("range", "`range` has to start above 0"));
    }
    let times = f.number("times")?;
    if times <= 1.0 {
        return Err(f.wrong("times", "`times` has to be more than 1"));
    }
    let value = f.number_in("value", (min, max))? as f32;
    Ok(Param {
        label,
        min: min as f32,
        max: max as f32,
        step: (min * (times - 1.0)) as f32,
        times: Some(times as f32),
        decimals: 2,
        default: value,
        value,
        shipped: (value, [None; 2]),
        ..Param::choice("sensitivity", "", 1, 0)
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
        let fade = &s[Name::PatchFade];
        assert!(fade.default == 5.0 && fade.is_yours() && fade.shipped.0 == 3.0);
        assert!(s[Name::Sensitivity].value == 2.0 && s.start_patch == "slow cube");
        assert!(s.start_sidebar == Some(Side::Settings));
        let on = &s[Name::HitOn];
        assert!(on.value == 0.0 && on.shipped.0 == 1.0 && s[Name::HitDoes].value == 2.0);
        assert!(s[Name::HitRest].value == 60.0 && !s[Name::BeatRest].is_yours());
        assert_eq!(mistakes.len(), 1, "{mistakes:?}");
        assert!(mistakes[0].starts_with("line 3: `rest` has to be from 1 to 60"));
        let bad = "sound = 3\nclock.bar = 2\nconnect.first = 7\nsurprise.signals = []\nscreen.timeline.unit = \"h\"";
        let (_, mistakes) = Settings::with_yours(SHIPPED, bad).unwrap();
        assert_eq!(mistakes.len(), 5, "{mistakes:?}");
    }

    #[test]
    fn every_name_is_in_its_place() {
        let s = Settings::fixed();
        assert_eq!(s.params.len(), Name::ALL.len());
        for (i, name) in Name::ALL.into_iter().enumerate() {
            let last = name.path().rsplit('.').next();
            assert!(
                name as usize == i && last == Some(&s[name].name),
                "{name:?}"
            );
            let choices = name.choices().len();
            assert!(choices == 0 || s[name].max as usize == choices - 1);
        }
        assert_eq!(INPUTS, Source::ALL.map(Source::name));
        assert_eq!(Name::Auto.write(1.0), "true");
        assert_eq!(Name::HitDoes.write(2.0), "\"swap\"");
        assert_eq!(Name::BeatThreshold.write(0.14), "0.14");
    }

    #[test]
    fn sensitivity_goes_by_a_factor() {
        let mut s = Settings::fixed()[Name::Sensitivity].clone();
        let mut from = |value, steps| {
            s.value = value;
            s.nudge(steps);
            s.value
        };
        assert_eq!((from(1.0, 1.0), from(1.0, -1.0)), (1.25, 0.8));
        assert_eq!(
            (from(2.0, 1.0), from(7.9, 1.0), from(0.13, -1.0)),
            (2.5, 8.0, 0.125)
        );
        // With the mouse, 1 is halfway.
        s.slide(0.5);
        assert!(s.value == 1.0 && s.share(1.0) == 0.5);
        // From either end, the same presses go back to it.
        for (end, value, by) in [(1.0, 8.0, -1.0), (0.0, 0.125, 1.0)] {
            s.slide(end);
            assert_eq!(s.value, value);
            (0..10).for_each(|_| s.nudge(by));
            assert!((s.value - 1.0).abs() < 1e-5, "{}", s.value);
        }
    }
}
