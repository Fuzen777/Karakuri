//! Unpacking a release's zip or 7z into the staging folder.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sevenz_rust2::{ArchiveEntry, ArchiveReader, EntryDecision, Error as SevenError, Password};
use zip::ZipArchive;

use crate::error::{AtPath, EngineError, Result};
use crate::paths::{join, key, safe_relative};
use crate::workspace::{Lock, Workspace};

/// Far above any real app, and low enough that an archive made to fill the drive is refused.
const MAX_UNPACKED: u64 = 64 * 1024 * 1024 * 1024;
/// A 7z says itself how much memory unpacking it takes. 7-Zip's strongest setting needs a quarter of this.
const MAX_MEMORY_KB: usize = 1024 * 1024;

fn bad(error: impl ToString) -> EngineError {
    EngineError::BadArchive(error.to_string())
}

fn bad_seven(error: SevenError) -> EngineError {
    match error {
        SevenError::PasswordRequired | SevenError::MaybeBadPassword(_) => EngineError::NeedsPassword,
        // The library is built without decryption, so an encrypted list of files looks like this.
        SevenError::UnsupportedCompressionMethod(method) if method.contains("AES") => EngineError::NeedsPassword,
        error => bad(error),
    }
}

enum Archive {
    Zip(ZipArchive<BufReader<File>>),
    Seven(Box<ArchiveReader<BufReader<File>>>),
}

/// One file of an archive.
struct Entry {
    /// Its position in the archive.
    index: usize,
    /// As the archive has it.
    name: String,
    /// Inside the app's folder.
    relative: String,
    size: u64,
}

/// What an archive holds, checked before anything is unpacked.
pub struct Contents {
    archive: Archive,
    entries: Vec<Entry>,
    pub unpacked_size: u64,
}

/// What is known of an entry before it's checked.
struct Raw {
    name: String,
    size: u64,
    is_folder: bool,
    is_link: bool,
}

impl Contents {
    /// Goes by what the file holds, not by its name.
    pub fn read(file: &Path) -> Result<Self> {
        const SEVEN: [u8; 6] = [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C];
        let mut source = BufReader::new(File::open(file).at(file)?);
        let mut start = Vec::new();
        source.by_ref().take(SEVEN.len() as u64).read_to_end(&mut start).at(file)?;
        source.rewind().at(file)?;
        if start == SEVEN { Self::read_seven(source) } else { Self::read_zip(source) }
    }

    fn read_zip(source: BufReader<File>) -> Result<Self> {
        let mut archive = ZipArchive::new(source).map_err(bad)?;
        let mut found = Vec::with_capacity(archive.len());
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(bad)?;
            if entry.encrypted() {
                return Err(EngineError::NeedsPassword);
            }
            found.push(Raw {
                name: entry.name().to_owned(),
                size: entry.size(),
                is_folder: entry.is_dir(),
                is_link: entry.is_symlink(),
            });
        }
        Self::check(Archive::Zip(archive), found)
    }

    fn read_seven(source: BufReader<File>) -> Result<Self> {
        let reader =
            ArchiveReader::new_with_memory_limit(source, Password::empty(), MAX_MEMORY_KB).map_err(bad_seven)?;
        let archive = reader.archive();
        if (0..archive.files.len()).any(|index| archive.is_file_encrypted(index)) {
            return Err(EngineError::NeedsPassword);
        }
        if let Some(entry) = archive.files.iter().find(|entry| entry.is_anti_item) {
            return Err(bad(format!("{:?} is there to delete a file", entry.name)));
        }
        let found = archive.files.iter().map(|entry| Raw {
            name: entry.name.clone(),
            size: if entry.has_stream { entry.size } else { 0 },
            is_folder: entry.is_directory,
            is_link: is_link(entry),
        });
        let found = found.collect();
        Self::check(Archive::Seven(Box::new(reader)), found)
    }

    fn check(archive: Archive, found: Vec<Raw>) -> Result<Self> {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut unpacked_size = 0u64;
        for (index, Raw { name, size, is_folder, is_link }) in found.into_iter().enumerate() {
            let relative = safe_relative(&name).ok_or_else(|| bad(format!("unsafe path {name:?}")))?;
            if is_link {
                return Err(bad(format!("{name:?} is a link")));
            }
            if is_folder {
                continue;
            }
            if !seen.insert(key(&relative)) {
                return Err(bad(format!("{name:?} is in it twice")));
            }
            unpacked_size = unpacked_size.saturating_add(size);
            entries.push(Entry { index, name, relative, size });
        }
        if entries.is_empty() {
            return Err(bad("it's empty"));
        }
        if unpacked_size > MAX_UNPACKED {
            return Err(bad("it unpacks to more than 64 GB"));
        }
        strip_wrapper(&mut entries);
        Ok(Self { archive, entries, unpacked_size })
    }

    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.relative.as_str())
    }

    /// Unpacks everything into the staging folder, emptied first. Every file is on the disk when this returns.
    ///
    /// Refused while an earlier update is unfinished: what is missing from the staging folder is how
    /// [`crate::apply::recover`] knows which files had been put in place.
    pub fn unpack(
        &mut self,
        workspace: &Workspace,
        _lock: &Lock,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<()> {
        if workspace.journal().exists() {
            return Err(EngineError::Unfinished);
        }
        let target = workspace.staging();
        if target.exists() {
            fs::remove_dir_all(&target).at(&target)?;
        }
        fs::create_dir_all(&target).at(&target)?;
        let total = self.unpacked_size;
        let mut writer = Writer { target, cancel, progress, buffer: vec![0u8; 256 * 1024], done: 0, total };
        match &mut self.archive {
            Archive::Zip(archive) => {
                for entry in &self.entries {
                    writer.write(entry, &mut archive.by_index(entry.index).map_err(bad)?)?;
                }
                Ok(())
            }
            Archive::Seven(reader) => unpack_seven(reader, &self.entries, &mut writer),
        }
    }
}

/// Files packed together can only be read in the order they were packed in.
fn unpack_seven(reader: &mut ArchiveReader<BufReader<File>>, entries: &[Entry], writer: &mut Writer<'_>) -> Result<()> {
    let mut left: HashMap<&str, &Entry> = entries.iter().map(|entry| (entry.name.as_str(), entry)).collect();
    let mut problem = None;
    // Checksums are compared once each file has been read.
    let result = reader.for_each_entries_with_decision(|found, data| {
        if found.is_directory {
            return Ok(EntryDecision::Continue);
        }
        let written = match left.remove(found.name.as_str()) {
            Some(entry) => writer.write(entry, data),
            None => Err(bad(format!("{:?} wasn't expected", found.name))),
        };
        Ok(match written {
            Ok(()) => EntryDecision::Continue,
            Err(error) => {
                problem = Some(error);
                EntryDecision::Stop
            }
        })
    });
    if let Some(problem) = problem {
        return Err(problem);
    }
    result.map_err(bad_seven)?;
    match left.into_keys().next() {
        Some(missing) => Err(bad(format!("{missing:?} is missing"))),
        None => Ok(()),
    }
}

struct Writer<'a> {
    target: PathBuf,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(u64, u64),
    buffer: Vec<u8>,
    done: u64,
    total: u64,
}

impl Writer<'_> {
    fn write(&mut self, entry: &Entry, data: &mut dyn Read) -> Result<()> {
        let Entry { relative, size, .. } = entry;
        let path = join(&self.target, relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).at(parent)?;
        }
        let mut file = File::create_new(&path).at(&path)?;
        let mut written = 0u64;
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(EngineError::Cancelled);
            }
            // Also checks a zip's own checksum once the last byte is read.
            let count = data.read(&mut self.buffer).map_err(|error| bad(format!("{relative}: {error}")))?;
            if count == 0 {
                break;
            }
            written += count as u64;
            if written > *size {
                return Err(bad(format!("{relative} is larger than it says")));
            }
            file.write_all(&self.buffer[..count]).at(&path)?;
            self.done += count as u64;
            (self.progress)(self.done, self.total);
        }
        if written != *size {
            return Err(bad(format!("{relative} is incomplete")));
        }
        // A power cut must not leave a file that is there but empty.
        file.sync_all().at(&path)
    }
}

/// Made on Windows, or on a system that keeps its own kind of file in the upper half.
fn is_link(entry: &ArchiveEntry) -> bool {
    const REPARSE_POINT: u32 = 0x400;
    const HAS_UNIX_MODE: u32 = 0x8000;
    let attributes = entry.windows_attributes;
    let unix_link = attributes & HAS_UNIX_MODE != 0 && (attributes >> 16) & 0o170_000 == 0o120_000;
    entry.has_windows_attributes && (attributes & REPARSE_POINT != 0 || unix_link)
}

/// Many archives hold a single folder with the app inside. That folder isn't part of the app.
fn strip_wrapper(entries: &mut [Entry]) {
    let Some(wrapper) = entries[0].relative.split_once('/').map(|(first, _)| format!("{first}/")) else {
        return;
    };
    if entries.iter().all(|entry| entry.relative.starts_with(&wrapper)) {
        for entry in entries {
            entry.relative.drain(..wrapper.len());
        }
    }
}
