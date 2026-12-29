//! Moving the files of an update, and undoing it.
//!
//! The journal is written once, before the first move, and lists every move to come. Which of them happened is read from
//! the disk: a file is always either in its old place or in its new one. That makes undoing safe to repeat, so an update
//! cut short by a crash is simply undone at the next start.
//!
//! An update moves the old files into a backup, then the new ones from a source folder into place. Restoring is the same
//! update the other way round, with the backup as the source.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::download;
use crate::error::{AtPath, EngineError, Result};
use crate::paths::{Protected, check_stays_put, join, key, list};
use crate::plan::Plan;
use crate::workspace::{Lock, Workspace, is_in_use};

/// One update, as written to the journal while it runs and to the record once it's done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub from: String,
    pub to: String,
    /// Folder names inside the workspace.
    source: String,
    backup: String,
    /// Moved into the backup.
    displaced: Vec<String>,
    /// Moved from the source into the app's folder.
    installed: Vec<String>,
}

impl Change {
    pub fn installed(&self) -> &[String] {
        &self.installed
    }

    /// Whether `file` is all that moved.
    pub fn is_only(&self, file: &str) -> bool {
        self.installed.iter().chain(&self.displaced).all(|moved| key(moved) == key(file))
    }
}

fn read(path: &Path) -> Result<Option<Change>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| EngineError::io(path, error.into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(EngineError::io(path, error)),
    }
}

/// The last finished update of this folder.
pub fn last_change(workspace: &Workspace) -> Result<Option<Change>> {
    read(&workspace.record())
}

/// The version [`restore`] would bring back, while its files are still there.
pub fn restorable(workspace: &Workspace) -> Option<String> {
    let last = last_change(workspace).ok()??;
    workspace.inside(&last.backup).is_dir().then_some(last.from)
}

fn write_journal(workspace: &Workspace, change: &Change) -> Result<()> {
    let path = workspace.journal();
    let draft = workspace.inside("journal.tmp");
    let bytes = serde_json::to_vec(change).map_err(|error| EngineError::io(&path, error.into()))?;
    let mut file = File::create(&draft).at(&draft)?;
    file.write_all(&bytes).at(&draft)?;
    file.sync_all().at(&draft)?;
    drop(file);
    fs::rename(&draft, &path).at(&path)
}

/// Moves a file, giving antivirus scanners a moment to let go of it. Never overwrites.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    const TRIES: u32 = 12;
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).at(parent)?;
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(EngineError::io(to, io::Error::new(io::ErrorKind::AlreadyExists, "a file is in the way")));
    }
    let mut attempt = 1;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if attempt < TRIES && (is_in_use(&error) || error.kind() == io::ErrorKind::PermissionDenied) => {
                attempt += 1;
                sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(EngineError::io(from, error)),
        }
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// The files another program has open. Nothing is changed.
pub fn files_in_use<'a>(app: &Path, files: impl IntoIterator<Item = &'a String>) -> Vec<std::path::PathBuf> {
    let mut in_use = Vec::new();
    for file in files {
        let path = join(app, file);
        let mut options = File::options();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const READ: u32 = 0x8000_0000;
            const DELETE: u32 = 0x0001_0000;
            options.access_mode(READ | DELETE).share_mode(0);
        }
        #[cfg(not(windows))]
        options.read(true);
        if let Err(error) = options.open(&path)
            && is_in_use(&error)
        {
            in_use.push(path);
        }
    }
    in_use
}

/// Puts everything back as it was before `change`. Repeating it does no harm.
fn undo(workspace: &Workspace, change: &Change) -> Result<()> {
    let (source, backup) = (workspace.inside(&change.source), workspace.inside(&change.backup));
    for file in change.installed.iter().rev() {
        let (origin, place) = (join(&source, file), join(&workspace.app, file));
        // Still in the source: it was never put in place, and what is there now is the old file.
        if !exists(&origin) && exists(&place) {
            move_file(&place, &origin)?;
        }
    }
    for file in change.displaced.iter().rev() {
        let (kept, place) = (join(&backup, file), join(&workspace.app, file));
        if exists(&kept) {
            // Made since the update was cut short. It may matter, so it stays beside the old file.
            if exists(&place) {
                move_file(&place, &free_name(&place))?;
            }
            move_file(&kept, &place)?;
        }
    }
    remove_empty_parents(&workspace.app, &change.installed);
    // Only now that every file is back.
    fs::remove_file(workspace.journal()).at(workspace.journal())?;
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}

fn free_name(path: &Path) -> std::path::PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    (1..)
        .map(|number| path.with_file_name(format!("{name}.kept-{number}")))
        .find(|path| !exists(path))
        .unwrap_or_default()
}

fn remove_empty_parents(app: &Path, files: &[String]) {
    let mut folders: Vec<&str> = files
        .iter()
        .flat_map(|file| file.match_indices('/').map(|(end, _)| &file[..end]))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    // Deepest first. `remove_dir` refuses folders that still hold something.
    folders.sort_by_key(|folder| std::cmp::Reverse(folder.len()));
    for folder in folders {
        let _ = fs::remove_dir(join(app, folder));
    }
}

/// Undoes an update that was cut short. `None` when there was none.
pub fn recover(workspace: &Workspace, _lock: &Lock) -> Result<Option<Change>> {
    let Some(change) = read(&workspace.journal())? else {
        return Ok(None);
    };
    undo(workspace, &change)?;
    Ok(Some(change))
}

/// Deletes what a first install put in place, for when it can't be kept after all. There was nothing there before it.
pub fn discard_install(workspace: &Workspace, _lock: &Lock) -> Result<()> {
    let Some(change) = last_change(workspace)? else {
        return Ok(());
    };
    if !change.displaced.is_empty() {
        return Err(EngineError::NothingToRestore);
    }
    for file in &change.installed {
        let path = join(&workspace.app, file);
        if exists(&path) {
            fs::remove_file(&path).at(&path)?;
        }
    }
    remove_empty_parents(&workspace.app, &change.installed);
    fs::remove_file(workspace.record()).at(workspace.record())
}

fn move_all(workspace: &Workspace, change: &Change, progress: &mut dyn FnMut(usize, usize)) -> Result<()> {
    let (source, backup) = (workspace.inside(&change.source), workspace.inside(&change.backup));
    let total = change.displaced.len() + change.installed.len();
    let mut done = 0;
    let mut step = || {
        done += 1;
        progress(done, total);
    };
    for file in &change.displaced {
        move_file(&join(&workspace.app, file), &join(&backup, file))?;
        step();
    }
    for file in &change.installed {
        move_file(&join(&source, file), &join(&workspace.app, file))?;
        step();
    }
    Ok(())
}

fn run(
    workspace: &Workspace,
    change: Change,
    protected: &Protected,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Change> {
    if exists(&workspace.journal()) {
        return Err(EngineError::Unfinished);
    }
    // The plan already left these out. Checked again here because this is the last step that can stop.
    if let Some(file) = change.displaced.iter().chain(&change.installed).find(|file| protected.covers(file)) {
        return Err(EngineError::LeavesFolder(join(&workspace.app, file)));
    }
    check_stays_put(&workspace.app, change.displaced.iter().chain(&change.installed).map(String::as_str))?;
    let source = workspace.inside(&change.source);
    for file in &change.installed {
        let path = join(&source, file);
        fs::symlink_metadata(&path).at(&path)?;
    }
    let in_use = files_in_use(&workspace.app, &change.displaced);
    if !in_use.is_empty() {
        return Err(EngineError::FilesInUse(in_use));
    }

    write_journal(workspace, &change)?;
    // Renaming the journal is what finishes the update: before it, a crash undoes everything, and after it, nothing.
    let finished = move_all(workspace, &change, progress)
        .and_then(|()| fs::rename(workspace.journal(), workspace.record()).at(workspace.record()));
    if let Err(cause) = finished {
        return Err(match undo(workspace, &change) {
            Ok(()) => EngineError::RolledBack(Box::new(cause)),
            Err(undo) => EngineError::RollbackIncomplete { cause: Box::new(cause), undo: Box::new(undo) },
        });
    }
    remove_empty_parents(&workspace.app, &change.displaced);
    clean_up(workspace, &change.backup);
    Ok(change)
}

/// Deletes older backups and what's left of the source. A failure only leaves files behind for the next time.
fn clean_up(workspace: &Workspace, kept_backup: &str) {
    download::discard(&workspace.download());
    let Ok(entries) = fs::read_dir(workspace.root()) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name() != kept_backup && entry.path().is_dir() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn new_backup_name(workspace: &Workspace) -> String {
    (1..).map(|number| format!("backup-{number}")).find(|name| !exists(&workspace.inside(name))).unwrap_or_default()
}

/// Moves the staged release into place, following `plan`.
pub fn install(
    workspace: &Workspace,
    _lock: &Lock,
    plan: &Plan,
    protected: &Protected,
    from: &str,
    to: &str,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Change> {
    let change = Change {
        from: from.to_owned(),
        to: to.to_owned(),
        source: "new".to_owned(),
        backup: new_backup_name(workspace),
        displaced: plan.displaced().cloned().collect(),
        installed: plan.installed().cloned().collect(),
    };
    run(workspace, change, protected, progress)
}

/// Brings the program files from before the last update back. The files it replaces become the new backup, so restoring
/// again returns to the newer version.
pub fn restore(
    workspace: &Workspace,
    _lock: &Lock,
    protected: &Protected,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Change> {
    let last = last_change(workspace)?.ok_or(EngineError::NothingToRestore)?;
    let source = workspace.inside(&last.backup);
    if !source.is_dir() {
        return Err(EngineError::NothingToRestore);
    }
    let mut installed = list(&source, &|_| false)?.files;
    // Protected since that update: it stays as it is now.
    installed.retain(|file| !protected.covers(file));
    let mut displaced = last.installed.clone();
    let known: HashSet<String> = displaced.iter().map(|file| key(file)).collect();
    // Made by the app since then, where an old file has to return.
    displaced.extend(installed.iter().filter(|file| !known.contains(&key(file))).cloned());
    displaced.retain(|file| !protected.covers(file) && join(&workspace.app, file).is_file());
    let change = Change {
        from: last.to,
        to: last.from,
        source: last.backup,
        backup: new_backup_name(workspace),
        displaced,
        installed,
    };
    run(workspace, change, protected, progress)
}
