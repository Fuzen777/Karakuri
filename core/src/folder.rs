//! Looking into a folder before it is tracked.

use std::fs;
use std::path::{Component, Path, PathBuf};

use update_engine::paths::join;
use update_engine::plan::suggest_protected;
use update_engine::workspace::{FOLDER, FORMER_FOLDER};

use crate::model::{FoundProgram, Inspected};
use crate::program;

/// Why a folder can't be tracked, as a sentence for the user.
pub fn check(folder: &Path) -> Result<(), String> {
    if !folder.is_absolute() || !folder.is_dir() {
        return Err("This folder doesn't exist.".into());
    }
    if !folder.components().any(|part| matches!(part, Component::Normal(_))) {
        return Err("Choose the app's own folder, not a whole drive.".into());
    }
    if let Ok(own) = std::env::current_exe().and_then(|exe| exe.canonicalize())
        && folder.canonicalize().is_ok_and(|folder| own.starts_with(folder))
    {
        return Err("Karakuri is in this folder, and can't replace itself.".into());
    }
    Ok(())
}

/// Whether a known command path points at or into a protected location.
pub(crate) fn inside(path: &Path, root: &Path) -> bool {
    real(path).starts_with(real(root))
}

/// Whether one is the other, or inside it.
pub fn overlap(left: &Path, right: &Path) -> bool {
    let (left, right) = (real(left), real(right));
    left.starts_with(&right) || right.starts_with(&left)
}

/// Without links or short names, and in lowercase. What doesn't exist yet goes by the folder it would be in.
fn real(path: &Path) -> PathBuf {
    let found = path.canonicalize().unwrap_or_else(|_| match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real(parent).join(name),
        _ => path.to_path_buf(),
    });
    found.to_string_lossy().to_lowercase().into()
}

pub const NOT_WRITABLE: &str =
    "Windows doesn't allow changes in this folder. Move the app out of Program Files, for example.";

pub fn is_writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".karakuri-{}", std::process::id()));
    let made = fs::create_dir(&probe).is_ok();
    if made {
        let _ = fs::remove_dir(&probe);
    }
    made
}

/// For installing: the folders that have to be made, outermost first. Refuses a folder that holds something.
pub fn missing_parts(folder: &Path) -> Result<Vec<PathBuf>, String> {
    if !folder.is_absolute() || folder.components().any(|part| matches!(part, Component::ParentDir)) {
        return Err(r"Choose where the app goes, such as D:\Apps\Name.".into());
    }
    match fs::read_dir(folder).map(|mut entries| entries.next().is_none()) {
        Ok(true) => return Ok(Vec::new()),
        Ok(false) => return Err("This folder isn't empty. Choose a new or an empty one.".into()),
        Err(_) if fs::symlink_metadata(folder).is_ok() => return Err("This folder can't be used.".into()),
        Err(_) => {}
    }
    let mut missing: Vec<PathBuf> =
        folder.ancestors().take_while(|part| !part.exists()).map(Path::to_path_buf).collect();
    if missing.iter().any(|part| part.parent().is_none()) {
        return Err("This drive doesn't exist.".into());
    }
    missing.reverse();
    Ok(missing)
}

pub fn inspect(folder: &Path, app_name: &str, selected_program: Option<&str>) -> Result<Inspected, String> {
    check(folder)?;
    let folders = folders_in(folder);
    let mut programs = programs(folder, app_name);
    if let Some(selected) = selected_program {
        let index = programs
            .iter()
            .position(|name| name.eq_ignore_ascii_case(selected))
            .ok_or("The chosen program is no longer in this folder.")?;
        programs[..=index].rotate_right(1);
    }
    if programs.is_empty() {
        return Err("There is no program in this folder.".into());
    }
    let programs = programs
        .into_iter()
        .take(30)
        .map(|path| FoundProgram { version: program::version(&join(folder, &path)), path })
        .collect();
    // Without the release at hand, only names can tell. The review of the first update looks again.
    let all: Vec<String> = folders.iter().map(|name| format!("{name}/")).collect();
    let worth_protecting = suggest_protected(folder, &all).map_err(|error| error.to_string())?;
    Ok(Inspected { programs, folders, worth_protecting, writable: is_writable(folder) })
}

/// Those in the folder itself and in the folders right inside it, most likely first.
pub fn programs(folder: &Path, app_name: &str) -> Vec<String> {
    let mut programs = programs_in(folder, "");
    for name in folders_in(folder) {
        programs.extend(programs_in(&folder.join(&name), &format!("{name}/")));
    }
    programs.sort_by_cached_key(|path| std::cmp::Reverse(likelihood(folder, path, app_name)));
    programs
}

fn programs_in(folder: &Path, prefix: &str) -> Vec<String> {
    entries(folder)
        .filter(|(name, is_folder)| !is_folder && name.to_lowercase().ends_with(".exe"))
        .map(|(name, _)| format!("{prefix}{name}"))
        .collect()
}

pub fn folders_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = entries(folder)
        .filter(|(name, is_folder)| *is_folder && !name.starts_with(FOLDER) && name != FORMER_FOLDER)
        .map(|(name, _)| name)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Links are left out: they lead outside the app.
fn entries(folder: &Path) -> impl Iterator<Item = (String, bool)> {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| {
        let kind = entry.file_type().ok()?;
        (kind.is_dir() || kind.is_file()).then(|| (entry.file_name().to_string_lossy().into_owned(), kind.is_dir()))
    })
}

/// How likely a program is the app itself, then its size.
pub fn likelihood(folder: &Path, path: &str, app_name: &str) -> (i32, u64) {
    let letters = |text: &str| text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let name = letters(path.rsplit('/').next().unwrap_or(path).trim_end_matches(".exe"));
    let wanted = letters(app_name);
    let mut score = 0;
    if name == wanted {
        score += 6;
    } else if !wanted.is_empty() && (name.contains(&wanted) || wanted.contains(&name)) {
        score += 3;
    }
    if !path.contains('/') {
        score += 4;
    }
    if ["unins", "setup", "install", "update", "crash", "helper", "server", "report", "elevate", "sqlite"]
        .iter()
        .any(|word| name.contains(word))
    {
        score -= 5;
    }
    (score, join(folder, path).metadata().map_or(0, |data| data.len()))
}
