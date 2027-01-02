//! How settings and patches are kept: in a folder, or whatever a browser has.

use std::path::{Path, PathBuf};
use std::{fs, io};

/// A place for small text files. Their names have `/` in them, as in
/// `patches/mine.toml`.
pub trait Storage {
    fn read(&self, file: &str) -> io::Result<String>;
    /// Writes the whole file or nothing, and replaces what was there.
    fn write(&self, file: &str, text: &str) -> io::Result<()>;
    /// Replaces what was there too.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;
    fn remove(&self, file: &str) -> io::Result<()>;
    fn exists(&self, file: &str) -> bool;
    /// What is right inside a folder, without the name of that, in any order.
    fn list(&self, folder: &str) -> Vec<String>;
}

/// Links can go round in a circle.
const MOST_LINKS: usize = 8;

/// A folder on disk, which is made when there is something to put in it.
pub struct Folder(pub PathBuf);

impl Storage for Folder {
    fn read(&self, file: &str) -> io::Result<String> {
        fs::read_to_string(self.0.join(file))
    }

    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        write(&self.0.join(file), text)
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(self.0.join(from), self.0.join(to))
    }

    fn remove(&self, file: &str) -> io::Result<()> {
        fs::remove_file(self.0.join(file))
    }

    fn exists(&self, file: &str) -> bool {
        self.0.join(file).exists()
    }

    fn list(&self, folder: &str) -> Vec<String> {
        let found = fs::read_dir(self.0.join(folder)).into_iter().flatten();
        found
            .flatten()
            .filter_map(|f| f.file_name().into_string().ok())
            .collect()
    }
}

/// Writes the whole file or nothing, so a crash can't leave half of it.
/// If it is a link, that stays, and what it links to changes.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let mut path = path.to_owned();
    for _ in 0..MOST_LINKS {
        let Ok(to) = fs::read_link(&path) else { break };
        path = path.parent().unwrap_or(Path::new("")).join(to);
    }
    fs::create_dir_all(path.parent().expect("settings are in a folder"))?;
    let partial = path.with_extension(format!("{}.partial", std::process::id()));
    fs::write(&partial, text)?;
    if let Ok(old) = fs::metadata(&path) {
        fs::set_permissions(&partial, old.permissions())?;
    }
    fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_replaces_the_file_and_leaves_nothing_behind() {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("terminal-acid-storage-{id}"));
        let files = Folder(folder.clone());
        assert!(files.list("new").is_empty() && !files.exists("new/a.txt"));
        for text in ["a longer first version", "short"] {
            files.write("new/a.txt", text).unwrap();
            assert_eq!(files.read("new/a.txt").unwrap(), text);
        }
        assert_eq!(files.list("new"), ["a.txt"]);
        files.rename("new/a.txt", "new/b.txt").unwrap();
        assert!(files.exists("new/b.txt") && !files.exists("new/a.txt"));
        files.remove("new/b.txt").unwrap();
        assert!(files.list("new").is_empty() && files.read("new/b.txt").is_err());
        #[cfg(unix)]
        {
            files.write("dotfiles/real.toml", "old").unwrap();
            std::os::unix::fs::symlink("../dotfiles/real.toml", folder.join("new/link.toml"))
                .unwrap();
            files.write("new/link.toml", "new").unwrap();
            assert_eq!(files.read("dotfiles/real.toml").unwrap(), "new");
            assert!(folder.join("new/link.toml").is_symlink());
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
