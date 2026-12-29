//! Working out every file an update will move, before moving any.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{AtPath, Result};
use crate::paths::{Protected, check_stays_put, join, key, list};
use crate::workspace::{FOLDER, FORMER_FOLDER};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateType {
    /// Replaces the app's own files and leaves the rest alone.
    #[default]
    Merge,
    /// Moves everything that isn't protected into the backup first.
    Clean,
}

/// Every list holds paths inside the app's folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// New files where there was nothing.
    pub added: Vec<String>,
    /// Existing files that go into the backup, their new version taking their place.
    pub replaced: Vec<String>,
    /// Existing files that go into the backup with nothing taking their place.
    pub removed: Vec<String>,
    /// Files of the release that are left out because their place is protected.
    pub skipped: Vec<String>,
    /// Files that stay although the updater doesn't know them. Only listed outside protected folders.
    pub unknown: Vec<String>,
    /// Links to other places, which are never followed or moved.
    pub links: Vec<String>,
}

impl Plan {
    /// Files that leave the app's folder for the backup.
    pub fn displaced(&self) -> impl Iterator<Item = &String> {
        self.replaced.iter().chain(&self.removed)
    }

    /// Files that come from the release.
    pub fn installed(&self) -> impl Iterator<Item = &String> {
        self.added.iter().chain(&self.replaced)
    }
}

/// File types only a program's own files have. Anything else might be the user's.
const PROGRAM_FILES: [&str; 13] =
    ["dll", "exe", "pyd", "pyc", "py", "so", "node", "pak", "asar", "qm", "qml", "qmltypes", "qmlc"];

fn is_program_file(relative: &str) -> bool {
    Path::new(relative)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| PROGRAM_FILES.contains(&extension.to_lowercase().as_str()))
}

/// The folder's own look in Explorer: `desktop.ini`, and the icon it names. Never part of the app.
fn explorer_look(app: &Path) -> Vec<String> {
    let mut paths = vec!["desktop.ini".to_owned()];
    if let Ok(bytes) = fs::read(app.join("desktop.ini")) {
        // It's often UTF-16. Its names matter here only when they are plain, so dropping the zero bytes is enough.
        let text: String = bytes.iter().filter(|byte| **byte != 0).map(|byte| *byte as char).collect();
        for line in text.lines() {
            if let Some((name, value)) = line.split_once('=')
                && matches!(name.trim().to_lowercase().as_str(), "iconresource" | "iconfile")
            {
                let icon = value.split(',').next().unwrap_or_default().trim().trim_start_matches(".\\");
                // Not when it names the app's own program, which has to be updated.
                if icon.to_lowercase().ends_with(".ico") {
                    paths.push(icon.to_owned());
                }
            }
        }
    }
    paths
}

/// Whether a file, or the folder it's in, sits at the top of the app's folder with a name starting with a dot. Such
/// names are mostly settings made by tools and by the user. A dot folder the release also has is the app's own.
fn is_loose_dotfile(file_key: &str, coming: &HashSet<String>) -> bool {
    let in_release =
        |folder: &str| coming.iter().any(|file| file.split_once('/').is_some_and(|(top, _)| top == folder));
    file_key.starts_with('.') && file_key.split_once('/').is_none_or(|(folder, _)| !in_release(folder))
}

/// `release` is what the zip holds. `previous` is what the last update installed, or `None` the first time.
pub fn make(
    app: &Path,
    release: &[String],
    previous: Option<&[String]>,
    protected: &Protected,
    update_type: UpdateType,
    keep_dotfiles: bool,
) -> Result<Plan> {
    let look = Protected::new(explorer_look(app));
    let is_own = |name: &str| name == FOLDER || name == FORMER_FOLDER;
    let untouchable = |relative: &str| protected.covers(relative) || look.covers(relative) || is_own(&key(relative));
    let listing = list(app, &untouchable)?;

    let mut plan = Plan { links: listing.links, ..Default::default() };
    let existing: HashMap<String, &String> = listing.files.iter().map(|file| (key(file), file)).collect();
    let coming: HashSet<String> = release.iter().map(|file| key(file)).collect();
    for file in release {
        if untouchable(file) || key(file).split_once('/').is_some_and(|(first, _)| is_own(first)) {
            plan.skipped.push(file.clone());
        } else if let Some(current) = existing.get(&key(file)) {
            // Keeps the existing spelling, so the backup and the folder agree.
            plan.replaced.push((*current).clone());
        } else {
            plan.added.push(file.clone());
        }
    }
    check_stays_put(app, plan.installed().map(String::as_str))?;
    // A folder of the app where the release has a file would only fail once files are moving.
    for file in &plan.added {
        let path = join(app, file);
        if path.is_dir() {
            return Err(std::io::Error::other("a folder is in the way of a file")).at(path);
        }
    }

    let previous: Option<HashSet<String>> = previous.map(|files| files.iter().map(|file| key(file)).collect());
    let shared_folders: HashSet<String> =
        coming.iter().filter_map(|file| file.split_once('/')).map(|(folder, _)| folder.to_owned()).collect();
    for file in &listing.files {
        let file_key = key(file);
        if coming.contains(&file_key) {
            continue;
        }
        let leftover = match (&previous, update_type) {
            (previous, UpdateType::Clean) => {
                let installed = previous.as_ref().is_some_and(|previous| previous.contains(&file_key));
                installed || !keep_dotfiles || !is_loose_dotfile(&file_key, &coming)
            }
            (Some(previous), UpdateType::Merge) => previous.contains(&file_key),
            // No list yet: only what is plainly part of the program, in folders the release also has.
            (None, UpdateType::Merge) => {
                file_key.split_once('/').is_some_and(|(folder, _)| shared_folders.contains(folder))
                    && is_program_file(file)
            }
        };
        if leftover { plan.removed.push(file.clone()) } else { plan.unknown.push(file.clone()) }
    }
    Ok(plan)
}

/// The plan for a release that is a single program. Everything else in the folder stays, whatever the update type.
pub fn make_single(app: &Path, program: &str, protected: &Protected) -> Result<Plan> {
    make(app, &[program.to_owned()], Some(&[]), protected, UpdateType::Merge, true)
}

/// Folders of the app that a release doesn't have. They may hold the user's data, so they're worth protecting.
pub fn suggest_protected(app: &Path, release: &[String]) -> Result<Vec<String>> {
    let coming: HashSet<String> =
        release.iter().filter_map(|file| file.split_once('/')).map(|(folder, _)| key(folder)).collect();
    let mut folders = Vec::new();
    for entry in fs::read_dir(app).at(app)? {
        let entry = entry.at(app)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let name_key = key(&name);
        const DATA_NAMES: [&str; 14] = [
            "db",
            "data",
            "database",
            "config",
            "configs",
            "settings",
            "user",
            "userdata",
            "user data",
            "profile",
            "profiles",
            "saves",
            "cache",
            "portable-data",
        ];
        let suspicious = !coming.contains(&name_key) || DATA_NAMES.contains(&name_key.as_str());
        if entry.path().is_dir() && name_key != FOLDER && name_key != FORMER_FOLDER && suspicious {
            folders.push(name);
        }
    }
    folders.sort();
    Ok(folders)
}
