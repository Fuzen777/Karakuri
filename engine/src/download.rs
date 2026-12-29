//! Downloading a release's file and checking it's the one GitHub has.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AtPath, EngineError, Result};
use crate::release::{Asset, agent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// The checksum GitHub publishes matches.
    Checksum,
    /// GitHub has no checksum for this file, so only its size was compared.
    SizeOnly,
}

/// What a partial download is part of, kept beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Origin {
    asset: Asset,
    /// Tells GitHub which file the first part came from, in case it was replaced since.
    etag: Option<String>,
}

/// One answer from GitHub: the file from `start` on.
struct Opened {
    body: Chunks,
    start: u64,
    etag: Option<String>,
}

type Open<'a> = &'a dyn Fn(u64, Option<&str>) -> Result<Opened>;

/// Between tries after a lost connection. Any progress starts them over.
const WAITS: [Duration; 5] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(30),
];

/// Downloads `asset`, going on from what an earlier try left in `target`.
///
/// `resuming` is for a download nobody asked for just now. It never starts over by itself, and is patient with a
/// connection that isn't there yet.
pub fn download(
    asset: &Asset,
    target: &Path,
    resuming: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Checked> {
    fetch(&|start, etag| request(asset, start, etag), asset, target, resuming, &WAITS, cancel, progress)
}

fn request(asset: &Asset, start: u64, etag: Option<&str>) -> Result<Opened> {
    let mut request = agent().get(&asset.url);
    if start > 0 {
        request = request.header("Range", format!("bytes={start}-"));
        if let Some(etag) = etag {
            request = request.header("If-Range", etag);
        }
    }
    let response = request.call().map_err(|error| EngineError::Network(error.to_string()))?;
    let header = |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
    let etag = header("etag");
    let start = match response.status().as_u16() {
        200 => 0,
        206 if header("content-range").is_some_and(|range| continues(&range, start, asset.size)) => start,
        206 | 416 => return Err(EngineError::CannotResume("GitHub sent another part of the file".to_owned())),
        other => return Err(EngineError::Network(format!("the download answered {other}"))),
    };
    let limit = asset.size.saturating_sub(start).saturating_add(1);
    let body = response.into_body().into_with_config().limit(limit).reader();
    Ok(Opened { body: Chunks::of(body), start, etag })
}

/// Reads `bytes 100-199/200`.
fn continues(range: &str, start: u64, size: u64) -> bool {
    range
        .strip_prefix("bytes ")
        .and_then(|range| range.split_once('/'))
        .and_then(|(part, total)| Some((part.split_once('-')?.0.parse().ok()?, total.parse().ok()?)))
        == Some((start, size))
}

fn origin_path(target: &Path) -> PathBuf {
    target.with_extension("json")
}

/// Deletes a download, finished or not.
pub fn discard(target: &Path) {
    let _ = fs::remove_file(target);
    let _ = fs::remove_file(origin_path(target));
}

/// What an earlier try left of this very file.
enum Left {
    Nothing,
    Part(Origin, u64),
    Unusable(&'static str),
}

fn left(asset: &Asset, target: &Path) -> Left {
    let Ok(bytes) = fs::read(origin_path(target)) else {
        return Left::Nothing;
    };
    let Ok(origin) = serde_json::from_slice::<Origin>(&bytes) else {
        return Left::Unusable("the note beside it can't be read");
    };
    if origin.asset != *asset {
        return Left::Nothing;
    }
    // Its end may be damaged after a power cut, and without a checksum nobody would notice.
    if asset.digest.is_none() {
        return Left::Unusable("GitHub has no checksum for this file");
    }
    match fs::metadata(target) {
        Ok(file) if file.len() <= asset.size => Left::Part(origin, file.len()),
        _ => Left::Unusable("the first part is gone"),
    }
}

/// Whether [`download`] would go on from an earlier try.
pub fn is_partly_here(asset: &Asset, target: &Path) -> bool {
    matches!(left(asset, target), Left::Part(_, size) if size > 0)
}

/// Whether an earlier, cancelled update already left this very file. Only a checksum can tell.
pub fn is_here(asset: &Asset, target: &Path) -> bool {
    let Some(expected) = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")) else {
        return false;
    };
    let Ok(mut file) = File::open(target) else {
        return false;
    };
    if file.metadata().map(|data| data.len()).ok() != Some(asset.size) {
        return false;
    }
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).is_ok() && hex(hasher).eq_ignore_ascii_case(expected)
}

fn hex(hasher: Sha256) -> String {
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Reads on a thread of its own. A connection that goes silent blocks its reader for good, and this way the
/// download can still be cancelled, or given up.
struct Chunks(Receiver<std::io::Result<Vec<u8>>>);

const LOOK_EVERY: Duration = Duration::from_millis(200);
const SILENCE_LIMIT: Duration = Duration::from_secs(60);

impl Chunks {
    fn of(mut body: impl Read + Send + 'static) -> Self {
        let (sender, receiver) = sync_channel(8);
        std::thread::spawn(move || {
            loop {
                let mut buffer = vec![0u8; 128 * 1024];
                let chunk = body.read(&mut buffer).map(|count| {
                    buffer.truncate(count);
                    buffer
                });
                let last = !matches!(&chunk, Ok(bytes) if !bytes.is_empty());
                if sender.send(chunk).is_err() || last {
                    return;
                }
            }
        });
        Self(receiver)
    }

    /// The next bytes, or none at the end.
    fn next(&self, cancel: &AtomicBool, silence_limit: Duration) -> Result<Vec<u8>> {
        let asked = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(EngineError::Cancelled);
            }
            match self.0.recv_timeout(LOOK_EVERY.min(silence_limit)) {
                Ok(chunk) => return chunk.map_err(|error| EngineError::Network(error.to_string())),
                Err(RecvTimeoutError::Timeout) if asked.elapsed() < silence_limit => {}
                Err(_) => return Err(EngineError::Network("the download stopped".to_owned())),
            }
        }
    }
}

/// A file being downloaded, and the checksum of what it has so far.
struct Partial {
    file: File,
    hasher: Sha256,
    done: u64,
    etag: Option<String>,
}

impl Partial {
    /// Emptied before the note is written, so the note never stands beside another file's bytes.
    fn start(asset: &Asset, target: &Path, etag: Option<String>) -> Result<Self> {
        let file = File::create(target).at(target)?;
        let note = origin_path(target);
        let origin = Origin { asset: asset.clone(), etag: etag.clone() };
        let bytes = serde_json::to_vec(&origin).map_err(|error| EngineError::io(&note, error.into()))?;
        fs::write(&note, bytes).at(&note)?;
        Ok(Self { file, hasher: Sha256::new(), done: 0, etag })
    }

    fn reopen(target: &Path, etag: Option<String>) -> Result<Self> {
        let mut file = File::options().read(true).append(true).open(target).at(target)?;
        let mut hasher = Sha256::new();
        let done = std::io::copy(&mut file, &mut hasher).at(target)?;
        Ok(Self { file, hasher, done, etag })
    }
}

fn fetch(
    open: Open<'_>,
    asset: &Asset,
    target: &Path,
    resuming: bool,
    waits: &[Duration],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Checked> {
    let mut partial = match left(asset, target) {
        Left::Part(origin, _) => Some(Partial::reopen(target, origin.etag)?),
        Left::Unusable(reason) if resuming => {
            discard(target);
            return Err(EngineError::CannotResume(reason.to_owned()));
        }
        Left::Unusable(_) | Left::Nothing => None,
    };
    // Someone who just asked for the update expects a download. Later, starting over would be a second one.
    let mut may_start_over = !resuming;
    let mut tries = 0;
    let result = loop {
        let before = partial.as_ref().map_or(0, |partial| partial.done);
        let error = match go_on(open, asset, target, &mut partial, may_start_over, cancel, progress) {
            Ok(()) => break partial.map_or(Err(EngineError::Cancelled), |partial| check(asset, partial)),
            Err(EngineError::Network(error)) => error,
            Err(error) => break Err(error),
        };
        let done = partial.as_ref().map_or(0, |partial| partial.done);
        if done == 0 && !resuming {
            break Err(EngineError::Network(error));
        }
        if done > before {
            tries = 0;
            may_start_over = false;
        }
        let Some(wait) = waits.get(tries) else {
            break Err(EngineError::Interrupted(error));
        };
        tries += 1;
        let asked = Instant::now();
        while asked.elapsed() < *wait {
            if cancel.load(Ordering::Relaxed) {
                return Err(EngineError::Cancelled);
            }
            std::thread::sleep(LOOK_EVERY.min(*wait));
        }
    };
    if matches!(result, Err(EngineError::BadDownload(_) | EngineError::CannotResume(_))) {
        discard(target);
    }
    result
}

/// Asks for what is missing, and saves it until the end or a lost connection.
fn go_on(
    open: Open<'_>,
    asset: &Asset,
    target: &Path,
    partial: &mut Option<Partial>,
    may_start_over: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<()> {
    let start = partial.as_ref().map_or(0, |partial| partial.done);
    if start == asset.size && start > 0 {
        return Ok(());
    }
    let etag = partial.as_ref().and_then(|partial| partial.etag.clone());
    let cannot = |reason: &str| EngineError::CannotResume(reason.to_owned());
    if start > 0 && etag.is_none() && asset.digest.is_none() {
        return Err(cannot("nothing tells whether it's still the same file"));
    }
    let opened = match open(start, etag.as_deref()) {
        Err(EngineError::CannotResume(_)) if may_start_over => open(0, None)?,
        opened => opened?,
    };
    if opened.start != start && !may_start_over {
        return Err(cannot("GitHub only sends the whole file"));
    }
    if opened.start != start || partial.is_none() {
        // Closed first, so that it can be emptied.
        *partial = None;
        *partial = Some(Partial::start(asset, target, opened.etag)?);
    }
    let Some(partial) = partial else { return Ok(()) };
    progress(partial.done, asset.size);
    loop {
        let bytes = opened.body.next(cancel, SILENCE_LIMIT)?;
        if bytes.is_empty() {
            break;
        }
        if partial.done + bytes.len() as u64 > asset.size {
            return Err(EngineError::BadDownload("it's larger than GitHub says".to_owned()));
        }
        partial.file.write_all(&bytes).at(target)?;
        partial.hasher.update(&bytes);
        partial.done += bytes.len() as u64;
        progress(partial.done, asset.size);
    }
    if partial.done < asset.size {
        return Err(EngineError::Network(format!("only {} of {} bytes arrived", partial.done, asset.size)));
    }
    Ok(())
}

fn check(asset: &Asset, partial: Partial) -> Result<Checked> {
    let Some(expected) = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")) else {
        return Ok(Checked::SizeOnly);
    };
    if hex(partial.hasher).eq_ignore_ascii_case(expected) {
        Ok(Checked::Checksum)
    } else {
        Err(EngineError::BadDownload("its checksum doesn't match GitHub's".to_owned()))
    }
}

/// Free space on the drive of `folder`.
pub fn free_space(folder: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::PCWSTR;
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: the path is null-terminated and outlives the call.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None) }
        .map_err(|error| EngineError::io(folder, std::io::Error::from_raw_os_error(error.code().0 & 0xffff)))?;
    Ok(free)
}

/// Leaves a margin, because a full system drive causes trouble well before the last byte.
pub fn check_space(folder: &Path, needed: u64) -> Result<()> {
    const MARGIN: u64 = 200 * 1024 * 1024;
    let free = free_space(folder)?;
    if free < needed.saturating_add(MARGIN) { Err(EngineError::NotEnoughSpace { needed, free }) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(size: u64, digest: Option<&str>) -> Asset {
        Asset { name: "a.zip".into(), size, url: String::new(), digest: digest.map(str::to_owned) }
    }

    const ABC: &str = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// A server that has "abc" and closes the connection after `at_once` bytes.
    fn server(at_once: usize, continues: bool) -> impl Fn(u64, Option<&str>) -> Result<Opened> {
        move |start, _| {
            let start = if continues { start as usize } else { 0 };
            let part = b"abc"[start..].iter().take(at_once).copied().collect::<Vec<_>>();
            let body = Chunks::of(std::io::Cursor::new(part));
            Ok(Opened { body, start: start as u64, etag: Some("e".into()) })
        }
    }

    const NOT_LONG: [Duration; 2] = [Duration::from_millis(1); 2];

    fn try_it(open: Open<'_>, asset: &Asset, target: &Path, resuming: bool) -> Result<Checked> {
        fetch(open, asset, target, resuming, &NOT_LONG, &AtomicBool::new(false), &mut |_, _| {})
    }

    fn save_abc(asset: &Asset, cancel: bool) -> (Result<Checked>, bool) {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.zip");
        let cancel = AtomicBool::new(cancel);
        let result = fetch(&server(9, true), asset, &target, false, &NOT_LONG, &cancel, &mut |_, _| {});
        (result, target.exists())
    }

    #[test]
    fn accepts_only_what_github_has() {
        assert!(matches!(save_abc(&asset(3, Some(ABC)), false), (Ok(Checked::Checksum), true)));
        assert!(matches!(save_abc(&asset(3, None), false), (Ok(Checked::SizeOnly), true)));
        assert!(matches!(save_abc(&asset(3, Some("sha256:00")), false), (Err(EngineError::BadDownload(_)), false)));
        assert!(matches!(save_abc(&asset(4, Some(ABC)), false), (Err(EngineError::Interrupted(_)), true)));
        assert!(matches!(save_abc(&asset(2, Some(ABC)), false), (Err(EngineError::BadDownload(_)), false)));
        assert!(matches!(save_abc(&asset(3, Some(ABC)), true), (Err(EngineError::Cancelled), true)));
    }

    #[test]
    fn a_lost_connection_goes_on_where_it_stopped() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.zip");
        assert!(matches!(try_it(&server(1, true), &asset(3, Some(ABC)), &target, false), Ok(Checked::Checksum)));
        assert_eq!(fs::read(&target).unwrap(), b"abc");
        // Without a checksum it's still the same file by its tag.
        discard(&target);
        assert!(matches!(try_it(&server(1, true), &asset(3, None), &target, false), Ok(Checked::SizeOnly)));
        // Going on by starting over isn't.
        discard(&target);
        let whole = try_it(&server(2, false), &asset(3, Some(ABC)), &target, false);
        assert!(matches!(whole, Err(EngineError::CannotResume(_))) && !target.exists());
    }

    /// Leaves "a", as if Karakuri had been closed there.
    fn leave_a(asset: &Asset, target: &Path) {
        let mut partial = Partial::start(asset, target, Some("e".into())).unwrap();
        partial.file.write_all(b"a").unwrap();
    }

    #[test]
    fn a_later_start_only_downloads_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.zip");
        let abc = asset(3, Some(ABC));
        leave_a(&abc, &target);
        assert!(is_partly_here(&abc, &target) && !is_here(&abc, &target));
        let asked = std::cell::RefCell::new(Vec::new());
        let open = |start, etag: Option<&str>| {
            asked.borrow_mut().push((start, etag.map(str::to_owned)));
            server(9, true)(start, etag)
        };
        assert!(matches!(try_it(&open, &abc, &target, true), Ok(Checked::Checksum)));
        assert_eq!(*asked.borrow(), [(1, Some("e".to_owned()))]);
        assert!(is_here(&abc, &target));
    }

    #[test]
    fn nothing_is_downloaded_twice_unless_asked() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.zip");
        let abc = asset(3, Some(ABC));
        let refused = |result| matches!(result, Err(EngineError::CannotResume(_)));

        leave_a(&abc, &target);
        assert!(refused(try_it(&server(9, false), &abc, &target, true)) && !target.exists());
        leave_a(&abc, &target);
        assert!(try_it(&server(9, false), &abc, &target, false).is_ok(), "asked for just now");

        let unknown = asset(3, None);
        leave_a(&unknown, &target);
        assert!(!is_partly_here(&unknown, &target));
        assert!(refused(try_it(&server(9, true), &unknown, &target, true)));

        leave_a(&abc, &target);
        fs::remove_file(&target).unwrap();
        assert!(refused(try_it(&server(9, true), &abc, &target, true)));

        // Another release's leftovers: nothing of this one was downloaded before.
        leave_a(&asset(5, Some("sha256:00")), &target);
        assert!(try_it(&server(9, true), &abc, &target, true).is_ok());
    }

    #[test]
    fn only_a_later_start_waits_for_a_connection() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.zip");
        let tries = std::cell::Cell::new(0);
        let offline = |_, _: Option<&str>| {
            tries.set(tries.get() + 1);
            Err(EngineError::Network("offline".into()))
        };
        let abc = asset(3, Some(ABC));
        assert!(matches!(try_it(&offline, &abc, &target, false), Err(EngineError::Network(_))));
        assert_eq!(tries.replace(0), 1);
        assert!(matches!(try_it(&offline, &abc, &target, true), Err(EngineError::Interrupted(_))));
        assert_eq!(tries.get(), 3);
    }

    #[test]
    fn reads_which_part_github_sent() {
        assert!(continues("bytes 1-2/3", 1, 3));
        assert!(!continues("bytes 0-2/3", 1, 3) && !continues("bytes 1-2/4", 1, 3) && !continues("bytes */3", 1, 3));
    }

    #[test]
    fn a_silent_connection_can_be_cancelled_and_is_given_up() {
        struct Silent;
        impl Read for Silent {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                std::thread::sleep(Duration::from_secs(3));
                Ok(0)
            }
        }
        let chunks = Chunks::of(Silent);
        let started = Instant::now();
        let cancelled = chunks.next(&AtomicBool::new(true), SILENCE_LIMIT);
        let silent = chunks.next(&AtomicBool::new(false), Duration::from_millis(50));
        assert!(matches!(cancelled, Err(EngineError::Cancelled)));
        assert!(matches!(silent, Err(EngineError::Network(_))));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn refuses_when_the_drive_is_too_full() {
        let folder = tempfile::tempdir().unwrap();
        assert!(check_space(folder.path(), 1).is_ok());
        assert!(matches!(check_space(folder.path(), u64::MAX), Err(EngineError::NotEnoughSpace { .. })));
    }
}
