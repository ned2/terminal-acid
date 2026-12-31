//! The list of effects, watched on disk so that edits show up while running.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

/// Fixed when the program is built. If the source folder is later moved or
/// deleted, the built-in copies keep working without reloads.
pub const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shaders");
pub const INTERVAL: Duration = Duration::from_millis(100);

pub const COMMON: &str = include_str!("shaders/common.wgsl");
const BUILT_IN: [(&str, &str); 7] = [
    ("ring", include_str!("shaders/effects/ring.wgsl")),
    ("tunnel", include_str!("shaders/effects/tunnel.wgsl")),
    (
        "kaleidoscope",
        include_str!("shaders/effects/kaleidoscope.wgsl"),
    ),
    ("fractal", include_str!("shaders/effects/fractal.wgsl")),
    ("coral", include_str!("shaders/effects/coral.wgsl")),
    ("horizon", include_str!("shaders/effects/horizon.wgsl")),
    ("matrix", include_str!("shaders/effects/matrix.wgsl")),
];

struct Effect {
    /// The file name without `.wgsl`.
    name: String,
    source: String,
}

pub struct Effects {
    common: String,
    list: Vec<Effect>,
    current: usize,
    checked: Option<Instant>,
}

/// Some editors replace the file or empty it before writing, so a missing or
/// blank file just means "look again shortly".
pub fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

/// The names and contents of all the shaders in a folder, in order.
pub fn read_all(folder: &Path) -> Vec<(String, String)> {
    let mut paths: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    let named = paths.iter().filter_map(|path| {
        let name = path.file_name()?.to_str()?.strip_suffix(".wgsl")?;
        // Names like ".#ring.wgsl" are an editor's temporary files.
        (!name.is_empty() && !name.starts_with('.')).then_some((name, path))
    });
    named
        .filter_map(|(name, path)| Some((name.to_owned(), read(path)?)))
        .collect()
}

impl Effects {
    pub fn built_in() -> Self {
        let list = BUILT_IN.map(|(name, source)| Effect {
            name: name.into(),
            source: source.into(),
        });
        Self {
            common: COMMON.into(),
            list: list.into(),
            current: 0,
            checked: None,
        }
    }

    /// The built-in effects, updated from the files on disk.
    pub fn load() -> Self {
        let mut effects = Self::built_in();
        effects.refresh(Path::new(FOLDER));
        effects
    }

    /// Checks for edits. Returns true if the current effect has changed.
    pub fn poll(&mut self) -> bool {
        if self.checked.is_some_and(|t| t.elapsed() < INTERVAL) {
            return false;
        }
        self.checked = Some(Instant::now());
        self.refresh(Path::new(FOLDER))
    }

    fn refresh(&mut self, folder: &Path) -> bool {
        let before = self.source();
        if let Some(common) = read(&folder.join("common.wgsl")) {
            self.common = common;
        }
        for (name, source) in read_all(&folder.join("effects")) {
            match self.list.iter_mut().find(|e| e.name == name) {
                Some(effect) => effect.source = source,
                None => self.list.push(Effect { name, source }),
            }
        }
        self.source() != before
    }

    /// The whole shader. The effect comes first, to keep its line numbers.
    pub fn source(&self) -> String {
        format!(
            "{}\n{}",
            self.list[self.current].source.trim_end(),
            self.common
        )
    }

    /// Turns "line 90: ..." in `source()` into the right file and line.
    pub fn locate(&self, error: &str) -> String {
        let name = self.name();
        let parsed = error.strip_prefix("line ").and_then(|e| e.split_once(": "));
        let Some((line, message)) = parsed.and_then(|(n, m)| Some((n.parse::<usize>().ok()?, m)))
        else {
            return format!("{name}.wgsl: {error}");
        };
        let own = self.list[self.current].source.trim_end().lines().count();
        if line > own {
            format!("common.wgsl line {}: {message}", line - own)
        } else {
            format!("{name}.wgsl line {line}: {message}")
        }
    }

    pub fn name(&self) -> &str {
        &self.list[self.current].name
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.iter().map(|e| e.name.as_str())
    }

    /// For showing in the sidebar, such as "Ring  1/6".
    pub fn title(&self) -> String {
        let name = self.name().replace('_', " ");
        let mut letters = name.chars();
        let first = letters
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default();
        format!(
            "{first}{}  {}/{}",
            letters.as_str(),
            self.current + 1,
            self.list.len()
        )
    }

    /// Moves along the list, wrapping round at the ends.
    pub fn step(&mut self, by: isize) {
        self.current = (self.current as isize + by).rem_euclid(self.list.len() as isize) as usize;
    }

    /// Returns false if there is no such effect.
    pub fn select(&mut self, index: usize) -> bool {
        let valid = index < self.list.len();
        if valid {
            self.current = index;
        }
        valid
    }

    pub fn select_name(&mut self, name: &str) -> bool {
        self.list
            .iter()
            .position(|e| e.name == name)
            .is_some_and(|i| self.select(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_point_at_the_right_file() {
        let e = Effects::built_in();
        let own = BUILT_IN[0].1.trim_end().lines().count();
        assert_eq!(e.locate("line 3: oops"), "ring.wgsl line 3: oops");
        assert_eq!(
            e.locate(&format!("line {}: oops", own + 2)),
            "common.wgsl line 2: oops"
        );
        assert_eq!(e.locate("oops"), "ring.wgsl: oops");
        assert_eq!(e.source().lines().nth(own), COMMON.lines().next());
    }

    #[test]
    fn files_are_picked_up_and_blank_ones_ignored() {
        let folder =
            std::env::temp_dir().join(format!("terminal-acid-test-{}", std::process::id()));
        fs::create_dir_all(folder.join("effects")).unwrap();
        fs::write(folder.join("effects/ring.wgsl"), "").unwrap();
        fs::write(folder.join("effects/my_own.wgsl"), "// new").unwrap();
        fs::write(folder.join("effects/.#my_own.wgsl"), "// temporary").unwrap();
        let mut e = Effects::built_in();
        assert!(!e.refresh(&folder)); // the current effect is untouched
        assert_eq!(e.names().count(), BUILT_IN.len() + 1);
        assert!(e.select_name("my_own"));
        assert_eq!(e.title(), "My own  8/8");
        fs::write(folder.join("effects/my_own.wgsl"), "// edited").unwrap();
        assert!(e.refresh(&folder));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn steps_wrap() {
        let mut e = Effects::built_in();
        e.step(-1);
        assert_eq!(e.name(), "matrix");
        e.step(1);
        assert_eq!(e.name(), "ring");
    }
}
