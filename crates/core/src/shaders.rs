//! Finds the shader files, so that edits show up while the program runs.

use std::fs;
use std::path::Path;
use std::time::Duration;

/// Fixed when the program is built. If the source folder is later moved or
/// deleted, the built-in copies keep working without reloads.
pub const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shaders");
pub const SETTINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/settings.toml");
pub const INTERVAL: Duration = Duration::from_millis(100);

/// Some editors replace the file or empty it before writing, so a missing or
/// blank file just means "look again shortly".
pub fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

/// The names of all the shaders in a folder, in order, each with its contents and
/// those of the .toml file beside it, if there is one.
pub fn read_all(folder: &Path) -> Vec<(String, String, Option<String>)> {
    let mut paths: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    let named = paths.iter().filter_map(|path| {
        let name = path.file_name()?.to_str()?.strip_suffix(".wgsl")?;
        // Names like ".#cube.wgsl" are an editor's temporary files.
        (!name.is_empty() && !name.starts_with('.')).then_some((name, path))
    });
    named
        .filter_map(|(name, path)| {
            let spec = read(&path.with_extension("toml"));
            Some((name.to_owned(), read(path)?, spec))
        })
        .collect()
}
