use std::io;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, EngineError>;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("the download can't be used: {0}")]
    BadArchive(String),
    #[error("the download needs a password")]
    NeedsPassword,
    #[error("the download is an installer")]
    IsInstaller,
    #[error("the installer stopped with code {0}")]
    InstallerFailed(u32),
    #[error("the installer changed nothing in the app's folder")]
    InstallerChangedNothing,
    #[error("the download is damaged: {0}")]
    BadDownload(String),
    #[error("GitHub couldn't be reached: {0}")]
    Network(String),
    /// The connection was lost for good. What had arrived is kept, and the next try goes on from there.
    #[error("the download was interrupted: {0}")]
    Interrupted(String),
    /// What had arrived can't be trusted, or GitHub only sends the whole file. It would all have to be downloaded again.
    #[error("the download can't go on where it stopped: {0}")]
    CannotResume(String),
    #[error("GitHub's hourly limit is reached")]
    RateLimited { resets_at: Option<u64> },
    #[error("{0} wasn't found on GitHub")]
    NotFound(String),
    #[error("not enough free space: {needed} bytes needed, {free} free")]
    NotEnoughSpace { needed: u64, free: u64 },
    #[error("{} files are in use", .0.len())]
    FilesInUse(Vec<PathBuf>),
    #[error("{0} leads outside the app's folder")]
    LeavesFolder(PathBuf),
    #[error("another update of this folder is running")]
    Busy,
    #[error("an earlier update of this folder didn't finish")]
    Unfinished,
    #[error("there is no previous version to restore")]
    NothingToRestore,
    #[error("cancelled")]
    Cancelled,
    /// Whoever asked for the update no longer allows it, for this reason.
    #[error("{0}")]
    Refused(String),
    /// The update failed and every file is back where it was.
    #[error("the update was undone: {0}")]
    RolledBack(Box<EngineError>),
    /// The update failed and some files couldn't be put back yet. The backup and the journal are kept, so
    /// [`crate::apply::recover`] can finish the job.
    #[error("the update failed ({cause}) and couldn't be fully undone: {undo}")]
    RollbackIncomplete { cause: Box<EngineError>, undo: Box<EngineError> },
}

impl EngineError {
    pub fn io(path: impl AsRef<Path>, source: io::Error) -> Self {
        Self::Io { path: path.as_ref().to_path_buf(), source }
    }
}

/// Adds the path to an I/O error, which never says it by itself.
pub trait AtPath<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T>;
}

impl<T> AtPath<T> for io::Result<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T> {
        self.map_err(|source| EngineError::io(path, source))
    }
}
