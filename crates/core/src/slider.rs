//! Sliders: a number with a range, moved a step at a time.

use crate::signals::Link;

/// The shader's parameter buffer holds this many numbers.
pub const MAX_PARAMS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub decimals: usize,
    pub default: f32,
    pub value: f32,
    /// What the number counts, such as "sec", if that needs saying.
    pub unit: String,
    /// What it follows at first: a clock, and something heard.
    pub follows: [Option<Link>; 2],
}

impl Param {
    /// One whose positions have names. Its value is the place of one of those.
    pub fn choice(name: &str, label: &str, choices: usize, chosen: usize) -> Self {
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            min: 0.0,
            max: choices.saturating_sub(1) as f32,
            step: 1.0,
            decimals: 0,
            default: chosen as f32,
            value: chosen as f32,
            unit: String::new(),
            follows: [None; 2],
        }
    }

    /// Moves to the nearest valid step.
    pub fn set(&mut self, value: f32) {
        let steps = ((value - self.min) / self.step).round();
        self.value = (self.min + steps * self.step).clamp(self.min, self.max);
    }

    #[cfg(test)]
    pub fn default_value(&self) -> f32 {
        self.default
    }

    #[cfg(test)]
    pub fn lowest(&self) -> f32 {
        self.min
    }

    #[cfg(test)]
    pub fn highest(&self) -> f32 {
        self.max
    }

    pub fn changed(&self) -> bool {
        (self.value - self.default).abs() > self.step * 0.01
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_stay_on_a_step_and_in_range() {
        let mut p = Param {
            max: 2.0,
            step: 0.1,
            ..Param::choice("one", "First", 2, 1)
        };
        for (to, want) in [(0.33, 0.3), (9.0, 2.0), (-9.0, 0.0)] {
            p.set(to);
            assert!((p.value - want).abs() < 1e-5);
        }
    }
}
