//! Paths inside an app's folder, written `lib/file.dll`, and the rules that keep them there.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{AtPath, EngineError, Result};

/// Windows ignores case, so paths are compared through this.
pub fn key(relative: &str) -> String {
    relative.replace('\\', "/").trim_matches('/').to_lowercase()
}

/// Whether a name means the same file to Windows as it says. `db.` opens `db`, and `a:b` opens a hidden stream of `a`.
fn is_plain_name(name: &str) -> bool {
    const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_lowercase();
    let numbered_device = (stem.starts_with("com") || stem.starts_with("lpt"))
        && stem.chars().count() == 4
        && stem.chars().last().is_some_and(|last| last.is_ascii_digit() || "¹²³".contains(last));
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| c.is_control() || r#"<>:"|?*"#.contains(c))
        && !DEVICES.contains(&stem.as_str())
        && !numbered_device
}

/// The path with `/` separators, or `None` if it could point outside the folder or at something else than it says.
pub fn safe_relative(raw: &str) -> Option<String> {
    let unified = raw.replace('\\', "/");
    let path = unified.strip_suffix('/').unwrap_or(&unified);
    path.split('/').all(is_plain_name).then(|| path.to_owned())
}

/// Files and folders an update must never touch.
#[derive(Debug, Clone, Default)]
pub struct Protected(HashSet<String>);

impl Protected {
    pub fn new<S: AsRef<str>>(paths: impl IntoIterator<Item = S>) -> Self {
        Self(paths.into_iter().map(|path| key(path.as_ref())).filter(|path| !path.is_empty()).collect())
    }

    /// Whether `relative` is protected or inside something that is.
    pub fn covers(&self, relative: &str) -> bool {
        let key = key(relative);
        self.0.contains(&key) || key.match_indices('/').any(|(end, _)| self.0.contains(&key[..end]))
    }
}

/// Every file in a folder. Links to other places are listed apart and never followed.
#[derive(Debug, Default)]
pub struct Listing {
    pub files: Vec<String>,
    pub links: Vec<String>,
}

/// Junctions count as links too. Cloud placeholders don't, although Windows stores them alike.
fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

pub fn list(root: &Path, skip: &dyn Fn(&str) -> bool) -> Result<Listing> {
    let mut listing = Listing::default();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = pending.pop() {
        for entry in fs::read_dir(&folder).at(&folder)? {
            let entry = entry.at(&folder)?;
            let name = entry.file_name().into_string().map_err(|_| EngineError::LeavesFolder(entry.path()))?;
            let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if skip(&relative) {
                continue;
            }
            let metadata = fs::symlink_metadata(entry.path()).at(entry.path())?;
            if is_link(&metadata) {
                listing.links.push(relative);
            } else if metadata.is_dir() {
                pending.push((entry.path(), relative));
            } else {
                listing.files.push(relative);
            }
        }
    }
    listing.files.sort();
    listing.links.sort();
    Ok(listing)
}

pub fn join(root: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
}

/// Refuses paths that Windows would resolve to another place: through a link, or through a short name such as `DB~1`.
pub fn check_stays_put<'a>(root: &Path, relatives: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let real_root = fs::canonicalize(root).at(root)?;
    let mut checked = HashSet::new();
    for relative in relatives {
        let ends = relative.match_indices('/').map(|(end, _)| end).chain([relative.len()]);
        for end in ends {
            let part = &relative[..end];
            if !checked.insert(key(part)) {
                continue;
            }
            let path = join(root, part);
            if fs::symlink_metadata(&path).is_err() {
                break;
            }
            let real = fs::canonicalize(&path).at(&path)?;
            let stays = real.strip_prefix(&real_root).is_ok_and(|inside| key(&inside.to_string_lossy()) == key(part));
            if !stays {
                return Err(EngineError::LeavesFolder(path));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_paths_that_leave_the_folder_or_lie() {
        for bad in [
            "../x",
            "a/../b",
            "/x",
            "\\x",
            "C:/x",
            "C:x",
            "a//b",
            "db./x",
            "db /x",
            "a:b",
            "nul",
            "lib/COM1.txt",
            "",
            "a\0b",
            ".",
        ] {
            assert_eq!(safe_relative(bad), None, "{bad:?}");
        }
        assert_eq!(safe_relative("lib\\a.dll").as_deref(), Some("lib/a.dll"));
        assert_eq!(safe_relative("lib/").as_deref(), Some("lib"));
        assert_eq!(safe_relative("console/common.txt").as_deref(), Some("console/common.txt"));
    }

    #[test]
    fn protects_whole_folders_whatever_the_case() {
        let protected = Protected::new(["db", "Config\\user.ini", ""]);
        assert!(protected.covers("DB"));
        assert!(protected.covers("db/client.db"));
        assert!(protected.covers("config/User.ini"));
        assert!(!protected.covers("db2/client.db"));
        assert!(!protected.covers("lib/db"));
        assert!(!protected.covers("config/other.ini"));
    }
}
