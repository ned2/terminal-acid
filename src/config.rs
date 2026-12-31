//! Where settings and patches are kept, and how they are written.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub fn folder() -> Option<PathBuf> {
    let set = |name| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let config = set("XDG_CONFIG_HOME").or_else(|| Some(set("HOME")?.join(".config")))?;
    Some(config.join("terminal-acid"))
}

/// Writes the whole file or nothing, so a crash can't leave half of it.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("settings are in a folder"))?;
    let partial = path.with_extension(format!("{}.partial", std::process::id()));
    fs::write(&partial, text)?;
    fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_replaces_the_file_and_leaves_nothing_behind() {
        let folder = env::temp_dir().join(format!("terminal-acid-config-{}", std::process::id()));
        let path = folder.join("new/settings.txt");
        for text in ["a longer first version", "short"] {
            write(&path, text).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        assert_eq!(fs::read_dir(folder.join("new")).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
