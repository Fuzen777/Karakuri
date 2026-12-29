//! The updater's own folder inside an app's folder. It has to be there: moving files is only instant, and safe to
//! interrupt, on the same drive.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use crate::error::{AtPath, EngineError, Result};

pub const FOLDER: &str = ".karakuri";
/// From when Karakuri was called Apps Updater. Backups made then can still be restored.
pub const FORMER_FOLDER: &str = ".apps-updater";

#[derive(Debug, Clone)]
pub struct Workspace {
    pub app: PathBuf,
    root: PathBuf,
}

/// Keeps other updates of the same folder out until dropped.
#[derive(Debug)]
pub struct Lock(#[allow(dead_code)] File);

impl Workspace {
    pub fn new(app: impl Into<PathBuf>) -> Self {
        let app = app.into();
        let mut root = app.join(FOLDER);
        let former = app.join(FORMER_FOLDER);
        if !root.exists() && former.is_dir() {
            root = former;
        }
        Self { app, root }
    }

    /// Gives a folder from before the new name its current one. It's used as it is while that isn't possible.
    pub fn adopt_former(app: &Path) {
        let current = app.join(FOLDER);
        if !current.exists() {
            let _ = fs::rename(app.join(FORMER_FOLDER), current);
        }
    }

    /// For apps whose folder can't be written to. Nothing can be moved from here in one step, only run.
    pub fn elsewhere(app: impl Into<PathBuf>, root: impl Into<PathBuf>) -> Self {
        Self { app: app.into(), root: root.into() }
    }

    pub fn create(&self) -> Result<()> {
        fs::create_dir_all(&self.root).at(&self.root)
    }

    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }

    pub fn staging(&self) -> PathBuf {
        self.root.join("new")
    }

    pub fn download(&self) -> PathBuf {
        self.root.join("download.zip")
    }

    /// Present while files are being moved. Whoever finds it has an unfinished update to undo.
    pub fn journal(&self) -> PathBuf {
        self.root.join("journal.json")
    }

    /// The last finished update: what it installed, and which backup undoes it.
    pub fn record(&self) -> PathBuf {
        self.root.join("last-update.json")
    }

    pub fn inside(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn lock(&self) -> Result<Lock> {
        self.create()?;
        let path = self.root.join("lock");
        let mut options = File::options();
        options.create(true).truncate(false).write(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        match options.open(&path) {
            Ok(file) => Ok(Lock(file)),
            Err(error) if is_in_use(&error) => Err(EngineError::Busy),
            Err(error) => Err(EngineError::io(path, error)),
        }
    }
}

/// Another program has the file open.
pub fn is_in_use(error: &std::io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    matches!(error.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}
