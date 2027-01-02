//! What sliders can follow: numbers from 0 to 1 that change over time.

use crate::audio::Levels;
use crate::settings::Pace;

/// Where a signal comes from. A slider can follow one of each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Steady time. It goes on whatever there is to hear, or by the tempo.
    Clock,
    /// What is heard right now.
    Heard,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Clock, Self::Heard];

    pub fn other(self) -> Self {
        match self {
            Self::Clock => Self::Heard,
            Self::Heard => Self::Clock,
        }
    }

    /// Everything of this kind, in the order that its key goes through them.
    pub fn signals(self) -> &'static [Signal] {
        let (clocks, heard) = Signal::ALL.split_at(CLOCKS);
        match self {
            Self::Clock => clocks,
            Self::Heard => heard,
        }
    }
}

/// A number from 0 to 1 that changes over time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Signal {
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
    pub const ALL: [Self; 10] = [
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

    pub fn kind(self) -> Kind {
        if (self as usize) < CLOCKS {
            Kind::Clock
        } else {
            Kind::Heard
        }
    }

    pub fn name(self) -> &'static str {
        [
            "pulse", "bar", "wave", "slow", "bass", "mid", "treble", "beat", "hit", "drop",
        ][self as usize]
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    pub fn value(self, l: &Levels, pace: Pace, time: f32) -> f32 {
        let wave = |period: f32, ahead: f32| {
            0.5 - 0.5 * ((time / period + ahead) * std::f32::consts::TAU).cos()
        };
        // Levels average 1, so an ordinary moment is about a half.
        match self {
            Self::Pulse => l.pulse,
            Self::Bar => l.bar,
            Self::Wave => wave(pace.wave, pace.ahead[0]),
            Self::Slow => wave(pace.slow, pace.ahead[1]),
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
pub struct Link {
    pub signal: Signal,
    /// How far the signal moves the slider: 1 is its whole range, upwards.
    pub depth: f32,
}
