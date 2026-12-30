//! The two files Karakuri keeps: the user's library, and what GitHub said last.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use update_engine::release::Release;

use crate::model::{Profile, Settings, UnfinishedInstall};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub settings: Settings,
    pub apps: Vec<Profile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
    /// Still set at the next start if an install was cut short.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installing: Option<UnfinishedInstall>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cache {
    pub checked_at: Option<u64>,
    /// By `owner/name` in lowercase.
    pub repositories: HashMap<String, Repository>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Repository {
    pub etag: Option<String>,
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> io::Result<Self> {
        let folder = folder.into();
        fs::create_dir_all(&folder)?;
        Ok(Self { folder })
    }

    /// An unreadable library is an error: starting empty would overwrite the user's apps at the next change.
    pub fn library(&self) -> io::Result<Library> {
        Ok(read(&self.folder.join("library.json"))?.unwrap_or_default())
    }

    pub fn save_library(&self, library: &Library) -> io::Result<()> {
        write(&self.folder.join("library.json"), library)
    }

    pub fn history_file(&self) -> PathBuf {
        self.folder.join("history.jsonl")
    }

    /// Where a picture the user chose as an app's icon is kept.
    pub fn picture(&self, name: &str) -> PathBuf {
        self.folder.join("icons").join(name)
    }

    /// Where an app's installer is kept until it has run.
    pub fn installer_folder(&self, id: &str) -> PathBuf {
        self.folder.join("installers").join(id)
    }

    /// Only a cache: anything wrong with it means asking GitHub again.
    pub fn cache(&self) -> Cache {
        read(&self.folder.join("releases.json")).ok().flatten().unwrap_or_default()
    }

    pub fn save_cache(&self, cache: &Cache) -> io::Result<()> {
        write(&self.folder.join("releases.json"), cache)
    }
}

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Written beside the old file, then swapped, so a crash leaves one or the other whole.
pub(crate) fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let draft = path.with_extension("tmp");
    let mut file = File::create(&draft)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(draft, path)
}
