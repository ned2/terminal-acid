//! Sliders: a number with a range, moved a step at a time.

use toml_edit::Value;

use crate::patch::tidy;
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
    /// What a press multiplies or divides it by instead, if it does.
    pub times: Option<f32>,
    pub decimals: usize,
    pub default: f32,
    pub value: f32,
    /// What the number counts, such as "sec", if that needs saying.
    pub unit: String,
    /// What it follows at first: a clock, and something heard.
    pub follows: [Option<Link>; 2],
    /// Those two as they ship, which yours can differ from.
    pub shipped: (f32, [Option<Link>; 2]),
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
            times: None,
            decimals: 0,
            default: chosen as f32,
            value: chosen as f32,
            unit: String::new(),
            follows: [None; 2],
            shipped: (chosen as f32, [None; 2]),
        }
    }

    /// Takes over what ships from this one, as far as it fits in the range.
    pub fn compare_to(&mut self, shipped: &Self) {
        let wide = (shipped.max - shipped.min) / (self.max - self.min);
        let fit = |l: Link| Link {
            depth: (l.depth * wide).clamp(-1.0, 1.0),
            ..l
        };
        let value = shipped.default.clamp(self.min, self.max);
        self.shipped = (value, shipped.follows.map(|l| l.map(fit)));
    }

    /// Whether it starts differently because you said so.
    pub fn is_yours(&self) -> bool {
        (self.default - self.shipped.0).abs() > self.step * 0.01
            || !alike(self.follows, self.shipped.1)
    }

    /// The line for it in a file that ships.
    pub fn write(&self) -> String {
        let [min, max, step, value] =
            [self.min, self.max, self.step, self.default].map(|n| tidy(n.into()));
        let (name, label) = (&self.name, Value::from(self.label.as_str()));
        format!(
            "{name} = {{ label = {label}, range = [{min}, {max}], step = {step}, value = {value} }}\n"
        )
    }

    /// Moves to the nearest valid step.
    pub fn set(&mut self, value: f32) {
        let steps = ((value - self.min) / self.step).round();
        self.value = (self.min + steps * self.step).clamp(self.min, self.max);
    }

    /// Goes some presses up, or down.
    pub fn nudge(&mut self, steps: f32) {
        let Some(times) = self.times else {
            self.set(self.value + steps * self.step);
            return;
        };
        // The ends may be less than a whole press away. Coming back from there, it
        // goes through the same values again, and not past the 1.
        let at = self.value.ln() / times.ln();
        let from = match self.value {
            v if v == self.max && steps < 0.0 => times.powf((at - 0.01).ceil()),
            v if v == self.min && steps > 0.0 => times.powf((at + 0.01).floor()),
            v => v,
        };
        self.value = (from * times.powf(steps)).clamp(self.min, self.max);
    }

    /// A value with as many decimals as it takes.
    pub fn shows(&self, value: f32) -> String {
        format!("{value:.*}", self.decimals)
    }

    pub fn shows_now(&self) -> String {
        self.shows(self.value)
    }

    /// How far along its range a value is, from 0 to 1.
    pub fn share(&self, value: f32) -> f32 {
        let share = match self.times {
            Some(_) => (value / self.min).ln() / (self.max / self.min).ln(),
            None => (value - self.min) / (self.max - self.min),
        };
        share.clamp(0.0, 1.0)
    }

    /// Goes that far along its range, or near it.
    pub fn slide(&mut self, share: f32) {
        let share = share.clamp(0.0, 1.0);
        match self.times {
            Some(_) if share == 0.0 => self.value = self.min,
            Some(_) if share == 1.0 => self.value = self.max,
            Some(times) => {
                let value = self.min * (self.max / self.min).powf(share);
                let steps = (value.ln() / times.ln()).round();
                self.value = times.powf(steps).clamp(self.min, self.max);
            }
            None => self.set(self.min + share * (self.max - self.min)),
        }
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

/// Whether these follow the same, but for rounding.
pub fn alike(a: [Option<Link>; 2], b: [Option<Link>; 2]) -> bool {
    a.iter().zip(b).all(|(a, b)| match (a, b) {
        (Some(a), Some(b)) => a.signal == b.signal && (a.depth - b.depth).abs() < 1e-4,
        (a, b) => a.is_none() && b.is_none(),
    })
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
