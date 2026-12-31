//! Sliders, as described by the `Params` struct in each shader.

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
    /// The signal it follows at first, and how strongly.
    pub follows: Option<(String, f32)>,
}

impl Param {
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

/// Reads the sliders from the shader. Each field of `struct Params` looks like
/// `name: f32, // slider: Label, 0 to 5, step 0.1, default 1`.
pub fn parse(source: &str) -> Result<Vec<Param>, String> {
    let mut params: Vec<Param> = Vec::new();
    let body = source
        .lines()
        .enumerate()
        .skip_while(|(_, l)| !l.trim_start().starts_with("struct Params"));
    for (i, line) in body
        .skip(1)
        .take_while(|(_, l)| !l.trim_start().starts_with('}'))
    {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let param = parse_field(line).ok_or_else(|| {
            format!("line {}: expected `name: f32, // slider: Label, 0 to 5, step 0.1, default 1`, with the default in range", i + 1)
        })?;
        params.push(param);
    }
    if params.len() > MAX_PARAMS {
        return Err(format!(
            "Params has {} sliders; the most is {MAX_PARAMS}",
            params.len()
        ));
    }
    Ok(params)
}

pub fn parse_field(line: &str) -> Option<Param> {
    let (field, spec) = line.split_once("// slider:")?;
    let (name, ty) = field.split_once(':')?;
    if ty.trim().trim_end_matches(',') != "f32" {
        return None;
    }
    let mut parts = spec.split(',').map(str::trim);
    let label = parts.next()?.to_owned();
    let (min, max) = parts.next()?.split_once(" to ")?;
    let step = parts.next()?.strip_prefix("step ")?.trim();
    let default = parts
        .next()?
        .strip_prefix("default ")?
        .trim()
        .parse()
        .ok()?;
    let (min, max): (f32, f32) = (min.trim().parse().ok()?, max.trim().parse().ok()?);
    let decimals = step.split_once('.').map_or(0, |(_, d)| d.len());
    let step: f32 = step.parse().ok()?;
    let follows = match parts.next() {
        Some(text) => {
            let (signal, depth) = text.strip_prefix("follows ")?.split_once(' ')?;
            Some((
                signal.to_owned(),
                depth.trim().parse().ok().filter(|d: &f32| d.abs() <= 1.0)?,
            ))
        }
        None => None,
    };
    let valid = min < max && step > 0.0 && (min..=max).contains(&default) && max.is_finite();
    valid.then(|| Param {
        name: name.trim().to_owned(),
        label,
        min,
        max,
        step,
        decimals,
        default,
        value: default,
        follows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER: &str = "\
struct Params {
    // A comment.
    one: f32, // slider: First, 0 to 2, step 0.1, default 1
    two: f32, // slider: Second, 0.05 to 3, step 0.05, default 0.5
};";

    #[test]
    fn bad_sliders_name_the_line() {
        for bad in ["default 9", "default x"] {
            let e = parse(&SHADER.replace("default 1", bad)).unwrap_err();
            assert!(e.starts_with("line 3:"), "{e}");
        }
        assert!(parse(&SHADER.replace("one: f32", "one: vec2f")).is_err());
    }

    #[test]
    fn values_stay_on_a_step_and_in_range() {
        let mut p = parse(SHADER).unwrap().remove(0);
        for (to, want) in [(0.33, 0.3), (9.0, 2.0), (-9.0, 0.0)] {
            p.set(to);
            assert!((p.value - want).abs() < 1e-5);
        }
    }
}
