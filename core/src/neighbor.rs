//! Karakuri Dev runs beside the daily version, and must never change an app the daily version looks after.
//!
//! A portable copy keeps its library beside itself, where Dev can't find it. So every daily copy writes down its folders
//! in one fixed place, and Dev reads them there before each change. Without that list, Dev changes nothing.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::folder::overlap;
use crate::store::{Library, read, write};

#[derive(Debug, Clone)]
pub enum Neighbor {
    /// Tells Dev which apps are its own. `data` is where this copy's library is.
    Daily { list: PathBuf, data: PathBuf },
    /// Stays out of what the daily copies listed.
    Dev { list: PathBuf },
}

/// By the folder each daily copy keeps its library in.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct List {
    copies: BTreeMap<PathBuf, Vec<Tracked>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Tracked {
    folder: PathBuf,
    /// Empty for a folder that isn't an app's in the library.
    #[serde(default)]
    repository: String,
}

const UNKNOWN: &str = "Karakuri Dev can't tell which apps belong to Karakuri, so it doesn't change any. Update and open Karakuri once, then try again.";

impl Neighbor {
    pub(crate) fn publish(&self, library: &Library) {
        let Self::Daily { list, data } = self else { return };
        let unlisted = |folder: PathBuf| Tracked { folder, repository: String::new() };
        let own = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
        let installing = library.installing.as_ref().map(|unfinished| unfinished.folder.clone());
        let tracked = library.apps.iter().map(|profile| Tracked {
            folder: PathBuf::from(&profile.draft.folder),
            repository: profile.draft.repository.to_lowercase(),
        });
        let tracked = tracked.chain(own.into_iter().chain(installing).map(unlisted)).collect();

        let known: Option<List> = read(list).ok().flatten();
        let mut copies = known.as_ref().map(|known| known.copies.clone()).unwrap_or_default();
        copies.retain(|other, _| other.is_dir());
        copies.insert(data.clone(), tracked);
        let current = List { copies };
        if known.as_ref() == Some(&current) {
            return;
        }
        let made = list.parent().map_or(Ok(()), fs::create_dir_all);
        if made.and_then(|()| write(list, &current)).is_err() {
            // Better no list than an old one.
            let _ = fs::remove_file(list);
        }
    }

    /// Whether another copy of Karakuri looks after something in `folder`, as far as is known.
    pub(crate) fn has(&self, folder: &Path) -> bool {
        let (list, own) = match self {
            Self::Daily { list, data } => (list, Some(data)),
            Self::Dev { list } => (list, None),
        };
        let known: List = read(list).ok().flatten().unwrap_or_default();
        let others = known.copies.iter().filter(|(data, _)| Some(*data) != own);
        others.flat_map(|(_, tracked)| tracked).any(|tracked| overlap(folder, &tracked.folder))
    }

    /// Whether files in `folder` may be changed. `installer_of` is the repository of an installer about to run: it
    /// decides by itself where it goes, which may be the daily copy's folder.
    pub(crate) fn check(&self, folder: &Path, installer_of: Option<&str>) -> Result<(), String> {
        let Self::Dev { list } = self else { return Ok(()) };
        let known: List = read(list).ok().flatten().ok_or(UNKNOWN)?;
        let installer_of = installer_of.map(str::to_lowercase);
        for tracked in known.copies.values().flatten() {
            if overlap(folder, &tracked.folder) {
                return Err("This folder belongs to Karakuri, so Karakuri Dev doesn't change it.".into());
            }
            if installer_of.as_ref() == Some(&tracked.repository) {
                return Err(
                    "Karakuri has this app too. Its installer could change that copy, so Karakuri Dev doesn't run it."
                        .into(),
                );
            }
        }
        Ok(())
    }
}
