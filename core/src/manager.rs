//! Runs checks and updates, and keeps the library.
//!
//! Each update runs on its own thread, but only one at a time downloads or moves files. Nothing is changed in an app's
//! folder until the app is closed, and an update can be cancelled up to that point.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread::{self, sleep};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use update_engine::archive::Contents;
use update_engine::download::{self, Checked, check_space};
use update_engine::executable::installer_maker;
use update_engine::paths::{Protected, join, key, safe_relative};
use update_engine::plan::{self, Plan, UpdateType};
use update_engine::release::{self, Fetched, Kind, Page, Release, Wanted};
use update_engine::version::{compare, is_newer};
use update_engine::workspace::{Lock, Workspace, is_in_use};
use update_engine::{EngineError, apply, executable, installer, processes};

use crate::finder::{self, Candidate};
use crate::folder;
use crate::history::{Entry, History, Outcome};
use crate::icon::{self, Icon};
use crate::install::Installing;
use crate::model::{
    AppView, Available, Detected, DetectedFile, Draft, Files, IconChoice, Icons, Inspected, InstallerReview, Notes,
    PatternMatch, Profile, Review, Settings, Snapshot, Status, Step, Unfinished,
};
use crate::neighbor::Neighbor;
use crate::post_update::{CommandResult, CommandSettings, SavedCommand, Started};
use crate::program;
use crate::source::Source;
use crate::store::{Cache, Library, Store};

/// What a downloaded installer is called while it runs.
const INSTALLER_NAMES: [&str; 2] = ["setup.exe", "setup.msi"];
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// How long an app may take to close before the user hears about it. The wait itself goes on.
const CLOSE_PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Changed,
    UpdatesFound { names: Vec<String> },
    Installed { id: String, name: String },
    NeedsReview { id: String, name: String },
    Blocked { id: String, name: String },
    Finished { id: String, name: String, to: String, restored: bool },
    CommandWarning { id: String, name: String, message: String },
    Failed { id: String, name: String, message: String, interrupted: bool },
}

/// One update or restore being worked on.
#[derive(Debug, Default)]
pub(crate) struct Control {
    pub(crate) cancel: AtomicBool,
    confirmed: AtomicBool,
    ask_again: AtomicBool,
    /// Karakuri goes on with it by itself.
    resumed: AtomicBool,
    /// Counted among the running changes.
    changing: AtomicBool,
    command: Mutex<Option<CommandResult>>,
}

#[derive(Default)]
pub(crate) struct Live {
    pub(crate) installing: Option<Installing>,
    status: HashMap<String, Status>,
    running: HashMap<String, Arc<Control>>,
    problems: HashMap<String, String>,
    checking: bool,
}

/// The updates that can't be cut short: files being replaced, and installers running.
#[derive(Default)]
struct Changes {
    running: usize,
    /// No new one starts, because Karakuri is about to be replaced itself.
    held: bool,
}

pub struct Manager {
    store: Store,
    source: Box<dyn Source>,
    pub(crate) neighbor: Neighbor,
    pub(crate) tell: Box<dyn Fn(Event) + Send + Sync>,
    pub(crate) library: Mutex<Library>,
    cache: Mutex<Cache>,
    pub(crate) live: Mutex<Live>,
    /// Held while downloading and moving files.
    turn: Mutex<()>,
    changes: Mutex<Changes>,
    history: Mutex<History>,
}

/// A failure, in words for the user, with the technical cause apart.
#[derive(Debug)]
struct Failure {
    message: String,
    detail: String,
    interrupted: bool,
}

impl Failure {
    fn interrupted(message: String, detail: String) -> Self {
        Self { message, detail, interrupted: true }
    }
}

/// A release that is downloaded and lies ready beside the app.
pub(crate) struct Staged {
    pub(crate) kind: Kind,
    pub(crate) files: Vec<String>,
    checked: Checked,
}

type Progress<'a> = Box<dyn FnMut(u64, u64) + 'a>;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn protected_of(draft: &Draft) -> Protected {
    Protected::new(&draft.protected)
}

/// A protected program could never be updated.
fn check_program_is_free(protected: &[String], program: &str) -> Result<(), String> {
    match Protected::new(protected).covers(program) {
        true => Err(format!("{program} is the app's program. It has to be updated, so it can't be protected.")),
        false => Ok(()),
    }
}

fn megabytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", bytes.div_ceil(1_000_000))
    }
}

/// The sentence shown for an engine error.
pub(crate) fn explain(error: &EngineError, name: &str) -> String {
    match error {
        EngineError::Io { source, .. }
            if is_in_use(source) || source.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            format!("Windows won't let go of one of {name}'s files. Close anything using it, then try again.")
        }
        EngineError::Io { .. } => "Windows couldn't read or write a file.".into(),
        EngineError::BadArchive(_) => "The downloaded file can't be used. Nothing was replaced.".into(),
        EngineError::NeedsPassword => {
            "The downloaded file is protected by a password, so it can't be opened. Nothing was replaced.".into()
        }
        EngineError::IsInstaller => "The downloaded file is an installer. Nothing was replaced.".into(),
        EngineError::InstallerFailed(code) => {
            format!("{name}'s installer stopped with code {code}. Try again, or run it yourself from GitHub.")
        }
        EngineError::InstallerChangedNothing => {
            format!("The installer finished, but {name} is still the same. It may have gone to another folder.")
        }
        EngineError::BadDownload(_) => "The download was damaged, so it was thrown away. Try again.".into(),
        EngineError::Network(_) => "Couldn't reach GitHub. Check your connection, then try again.".into(),
        EngineError::Interrupted(_) => {
            "The connection to GitHub was lost. The update goes on where it stopped when you try again, or when Karakuri starts next.".into()
        }
        EngineError::CannotResume(_) => {
            "The download couldn't go on where it stopped. Try again to download the whole file.".into()
        }
        EngineError::RateLimited { resets_at } => {
            match resets_at.map(|time| time.saturating_sub(now()).div_ceil(60).max(1)) {
                Some(1) => "GitHub's hourly limit is reached. Try again in a minute.".into(),
                Some(minutes) => format!("GitHub's hourly limit is reached. Try again in {minutes} minutes."),
                None => "GitHub's hourly limit is reached. Try again later.".into(),
            }
        }
        EngineError::NotFound(_) => "This GitHub page doesn't exist, or is private.".into(),
        EngineError::NotEnoughSpace { needed, free } => {
            format!("There isn't enough free space: {} needed, {} free.", megabytes(*needed), megabytes(*free))
        }
        EngineError::FilesInUse(_) => {
            format!("Another program is using {name}'s files. Close it, then try again. Nothing was replaced.")
        }
        EngineError::LeavesFolder(_) => {
            "The new version has files for a linked or protected place, so nothing was replaced.".into()
        }
        EngineError::Busy => "Another copy of Karakuri is updating this app.".into(),
        EngineError::Unfinished => "An earlier update has to be undone first. Try again.".into(),
        EngineError::NothingToRestore => "There is no previous version to restore.".into(),
        EngineError::Cancelled => "Cancelled.".into(),
        EngineError::Refused(reason) => reason.clone(),
        EngineError::RolledBack(cause) => {
            format!("Every file was put back. {}", explain(cause, name).replace(" Nothing was replaced.", ""))
        }
        EngineError::RollbackIncomplete { .. } => {
            format!(
                "Some files couldn't be put back yet. They are safe in the backup: close anything using {name}, then try again."
            )
        }
    }
}

fn detail(error: &EngineError) -> String {
    match error {
        EngineError::FilesInUse(files) => {
            files.iter().take(5).map(|file| file.display().to_string()).collect::<Vec<_>>().join("\n")
        }
        EngineError::RolledBack(cause) => detail(cause),
        EngineError::Refused(_) => String::new(),
        other => other.to_string(),
    }
}

impl Manager {
    pub fn new(
        store: Store,
        source: Box<dyn Source>,
        neighbor: Neighbor,
        tell: Box<dyn Fn(Event) + Send + Sync>,
    ) -> std::io::Result<Arc<Self>> {
        let mut library = store.library()?;
        for profile in &mut library.apps {
            if let Some(command) = &mut profile.post_update {
                command.verify(&profile.id, &profile.draft, &neighbor);
            }
        }
        neighbor.publish(&library);
        for profile in &library.apps {
            let folder = Path::new(&profile.draft.folder);
            if neighbor.check(folder, None).is_ok() {
                Workspace::adopt_former(folder);
            }
        }
        let manager = Self {
            library: Mutex::new(library),
            cache: Mutex::new(store.cache()),
            history: Mutex::new(History::open(store.history_file())),
            store,
            source,
            neighbor,
            tell,
            live: Mutex::default(),
            turn: Mutex::default(),
            changes: Mutex::default(),
        };
        Ok(Arc::new(manager))
    }

    /// Undoes whatever a crash or a power cut left half done. Call it once, before anything else.
    pub fn recover_all(&self) {
        // When it can't be done yet, the next install or the next start tries again.
        let _ = self.undo_install();
        let profiles = lock(&self.library).apps.clone();
        for profile in profiles {
            if self.neighbor.check(Path::new(&profile.draft.folder), None).is_err() {
                continue;
            }
            if let Some(started) = &profile.command_started {
                let to = &profile.draft.installed;
                let recorded = lock(&self.history).entries().iter().skip(started.history_length).any(|entry| {
                    entry.app.as_ref() == Some(&profile.id)
                        && entry.from == started.from
                        && &entry.to == to
                        && entry.command.is_some()
                });
                if !recorded {
                    let message =
                        "Karakuri closed before the command result was saved. It won't run again.".to_string();
                    self.record(&profile, &started.from, to, Outcome::Updated, Some(CommandResult::failed(&message)));
                    (self.tell)(Event::CommandWarning {
                        id: profile.id.clone(),
                        name: profile.draft.name.clone(),
                        message,
                    });
                }
                let _ = self.change(&profile.id, |saved| saved.command_started = None);
            }
            if let Some(unfinished) = profile.unfinished.as_ref().filter(|unfinished| unfinished.installing) {
                let _ = self.change(&profile.id, |saved| saved.pending = None);
                let name = &profile.draft.name;
                let message = format!(
                    "Karakuri closed while {name}'s installer was running, so {name} may be incomplete. If something is wrong with it, try again to run the installer once more."
                );
                let to = Some(unfinished.latest.tag.as_str());
                self.fail(&profile, false, to, Failure::interrupted(message, String::new()));
                continue;
            }
            if profile.pending.is_some() {
                // Files were being replaced. Whatever went wrong there could go wrong at every start.
                let _ = self.change(&profile.id, |saved| saved.unfinished = None);
            }
            let workspace = Workspace::new(&profile.draft.folder);
            if !workspace.exists() && profile.pending.is_some() {
                // An installer was running. Its version is read at the next check.
                let _ = self.change(&profile.id, |saved| saved.pending = None);
            }
            if !workspace.exists() || (profile.pending.is_none() && !workspace.journal().exists()) {
                continue;
            }
            let recovered = workspace.lock().and_then(|lock| apply::recover(&workspace, &lock));
            match recovered {
                Ok(undone) => {
                    let finished = undone.is_none()
                        && apply::last_change(&workspace)
                            .ok()
                            .flatten()
                            .is_some_and(|last| Some(&last.to) == profile.pending.as_ref());
                    if finished && let Some(version) = &profile.pending {
                        let restored = is_newer(&profile.draft.installed, version);
                        let outcome = if restored { Outcome::Restored } else { Outcome::Updated };
                        self.record(&profile, &profile.draft.installed, version, outcome, None);
                    }
                    let _ = self.change(&profile.id, |saved| {
                        // Every file was in place, and only the note about it was missing.
                        if finished && let Some(version) = saved.pending.take() {
                            saved.draft.installed = version;
                        }
                        saved.pending = None;
                    });
                    if undone.is_some() {
                        let message = "The last update was interrupted, so every file was put back.".into();
                        self.fail(
                            &profile,
                            false,
                            profile.pending.as_deref(),
                            Failure::interrupted(message, String::new()),
                        );
                    }
                }
                Err(error) => {
                    let message = format!(
                        "The last update was interrupted, and some files couldn't be put back yet. Close {}, then try again.",
                        profile.draft.name
                    );
                    self.fail(
                        &profile,
                        false,
                        profile.pending.as_deref(),
                        Failure::interrupted(message, detail(&error)),
                    );
                }
            }
        }
    }

    /// Goes on with the updates that were running when Karakuri closed. Call it once, after [`Self::recover_all`].
    pub fn resume_all(self: &Arc<Self>) {
        let profiles = lock(&self.library).apps.clone();
        for profile in profiles {
            let Some(unfinished) = profile.unfinished.filter(|unfinished| !unfinished.installing) else { continue };
            // Updated by other means since.
            if !is_newer(&unfinished.latest.tag, &profile.draft.installed) {
                let _ = self.change(&profile.id, |saved| saved.unfinished = None);
                continue;
            }
            let _ = self.run(&profile.id, Some(unfinished.latest), unfinished.once, true);
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let library = lock(&self.library).clone();
        let updated: HashMap<String, u64> = lock(&self.history)
            .entries()
            .iter()
            .filter(|entry| entry.outcome == Outcome::Updated)
            .filter_map(|entry| Some((place_of(entry, &library.apps)?, entry.at)))
            .collect();
        let cache = lock(&self.cache);
        let checked_at = cache.checked_at;
        let released: Vec<Option<String>> = library
            .apps
            .iter()
            .map(|profile| {
                let latest = &profile.available.as_ref()?.tag;
                let known = cache.repositories.get(&profile.draft.repository.to_lowercase())?;
                known.releases.iter().find(|release| release.tag == *latest)?.published_at.clone()
            })
            .collect();
        drop(cache);
        let live = lock(&self.live);
        let apps = library
            .apps
            .iter()
            .zip(released)
            .map(|(profile, released_at)| {
                let skipped =
                    profile.available.as_ref().is_some_and(|latest| profile.skipped.as_ref() == Some(&latest.tag));
                AppView {
                    post_update: profile.post_update.as_ref().map(|command| command.settings.clone()),
                    command_approved: profile.post_update.as_ref().is_some_and(|command| command.approved),
                    id: profile.id.clone(),
                    draft: profile.draft.clone(),
                    icon: profile.icon.clone(),
                    latest: profile.available.as_ref().map(|latest| latest.tag.clone()),
                    released_at,
                    updated_at: updated.get(&profile.id).copied(),
                    download_size: profile.available.as_ref().map(|latest| latest.asset.size),
                    kind: profile.available.as_ref().and_then(|latest| release::kind(&latest.asset)),
                    has_update: has_update(profile),
                    skipped,
                    restorable: apply::restorable(&Workspace::new(&profile.draft.folder)),
                    status: live.status.get(&profile.id).cloned().unwrap_or(if has_update(profile) && !skipped {
                        Status::Update
                    } else {
                        Status::Current
                    }),
                    check_problem: live.problems.get(&profile.id).cloned(),
                }
            })
            .collect();
        let installing = live.installing.as_ref().map(|installing| installing.view.clone());
        Snapshot {
            apps,
            installing,
            suggestions: library.suggestions,
            settings: library.settings,
            checking: live.checking,
            checked_at,
        }
    }

    pub fn settings(&self) -> Settings {
        lock(&self.library).settings.clone()
    }

    pub fn set_settings(&self, settings: Settings) -> Result<(), String> {
        self.edit(|library| library.settings = settings)
    }

    /// Whether files are being moved, which must not be cut short.
    pub fn is_replacing(&self) -> bool {
        let live = lock(&self.live);
        live.installing.as_ref().is_some_and(|installing| installing.view.step == Step::Replacing)
            || live
                .status
                .values()
                .any(|status| matches!(status, Status::Working { step: Step::Replacing | Step::PostUpdate, .. }))
    }

    /// Whether an app is being updated, restored or installed, even one that waits for the user.
    pub fn is_working(&self) -> bool {
        let live = lock(&self.live);
        live.installing.is_some() || !live.running.is_empty()
    }

    /// Lets the changes being made end, and starts no new one until [`Self::let_go`]. Downloads can be cut short, since
    /// they go on at the next start.
    pub fn hold_still(&self) {
        lock(&self.changes).held = true;
        while lock(&self.changes).running > 0 {
            sleep(LOOK_EVERY);
        }
    }

    pub fn let_go(&self) {
        lock(&self.changes).held = false;
    }

    /// Asked right before files change. It counts until [`Self::end_change`].
    pub(crate) fn begin_change(&self, control: &Control) -> Result<(), EngineError> {
        loop {
            {
                let mut changes = lock(&self.changes);
                if !changes.held {
                    changes.running += 1;
                    control.changing.store(true, Ordering::Relaxed);
                    return Ok(());
                }
            }
            pause(control)?;
        }
    }

    /// Called once the outcome is written down, so that it isn't lost when Karakuri was waiting to leave.
    pub(crate) fn end_change(&self, control: &Control) {
        if control.changing.swap(false, Ordering::Relaxed) {
            lock(&self.changes).running -= 1;
        }
    }

    /// The app whose own installer is running, if there is one.
    pub fn running_installer(&self) -> Option<String> {
        let live = lock(&self.live);
        let is_installing = |status: &Status| matches!(status, Status::Working { step: Step::Installing, .. });
        let id = live.status.iter().find(|(_, status)| is_installing(status))?.0.clone();
        drop(live);
        self.profile(&id).ok().map(|profile| profile.draft.name)
    }

    // --- The library -------------------------------------------------------------------------------------------------

    /// Saves before anyone sees the change, so what the window shows is what the disk has.
    pub(crate) fn edit(&self, change: impl FnOnce(&mut Library)) -> Result<(), String> {
        {
            let mut library = lock(&self.library);
            let mut changed = library.clone();
            change(&mut changed);
            if !changed.suggestions.is_empty() {
                changed
                    .suggestions
                    .retain(|name| !changed.apps.iter().any(|app| app.draft.repository.eq_ignore_ascii_case(name)));
            }
            self.store.save_library(&changed).map_err(|error| format!("Couldn't save your apps: {error}"))?;
            self.neighbor.publish(&changed);
            *library = changed;
        }
        (self.tell)(Event::Changed);
        Ok(())
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Profile)) -> Result<(), String> {
        self.edit(|library| {
            if let Some(profile) = library.apps.iter_mut().find(|profile| profile.id == id) {
                change(profile);
            }
        })
    }

    fn profile(&self, id: &str) -> Result<Profile, String> {
        lock(&self.library)
            .apps
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or_else(|| "This app isn't in the library anymore.".into())
    }

    /// Two apps can't share files.
    pub(crate) fn check_overlap(&self, folder: &Path, own_id: Option<&str>) -> Result<(), String> {
        for other in lock(&self.library).apps.iter().filter(|other| Some(other.id.as_str()) != own_id) {
            if folder::overlap(folder, Path::new(&other.draft.folder)) {
                return Err(format!(
                    "This folder overlaps with {}'s, which is already in the library.",
                    other.draft.name
                ));
            }
        }
        Ok(())
    }

    fn valid(&self, draft: Draft, own_id: Option<&str>) -> Result<Draft, String> {
        let repository = release::parse_repository(&draft.repository).ok_or("This isn't a GitHub page.")?;
        let name = draft.name.trim().to_owned();
        if name.is_empty() {
            return Err("The app needs a name.".into());
        }
        let folder = PathBuf::from(draft.folder.trim());
        folder::check(&folder)?;
        let program = safe_relative(&draft.program).ok_or("Choose the app's program.")?;
        if !join(&folder, &program).is_file() {
            return Err(format!("{program} isn't in this folder."));
        }
        if draft.installed.trim().is_empty() {
            return Err("Choose the installed version.".into());
        }
        let pattern = draft.pattern.trim().to_owned();
        let mut avoid: Vec<String> = Vec::new();
        for word in draft.avoid.iter().map(|word| word.trim().to_lowercase()).filter(|word| !word.is_empty()) {
            if !avoid.contains(&word) {
                avoid.push(word);
            }
        }
        // One that stopped matching must not get in the way of changing something else.
        let is_known = own_id.and_then(|id| self.profile(id).ok()).is_some_and(|own| {
            own.draft.repository == repository && own.draft.pattern == pattern && own.draft.avoid == avoid
        });
        let wanted = Wanted { pattern: &pattern, avoid: &avoid };
        let releases = self.releases(&repository);
        if !is_known && !releases.is_empty() && !releases.iter().any(|release| wanted.pick(release).is_some()) {
            return Err("No file on GitHub matches this pattern, so there would be nothing to download.".into());
        }
        // Known from the newest release. Until GitHub was asked, the file's ending has to do.
        let picked = releases.iter().find_map(|release| wanted.pick(release)).and_then(release::kind);
        let by_installer = picked == Some(Kind::Installer) || (picked.is_none() && !release::is_archive(&pattern));
        if !by_installer && !folder::is_writable(&folder) {
            return Err(folder::NOT_WRITABLE.into());
        }
        let mut protected = Vec::new();
        for path in &draft.protected {
            let path = safe_relative(path)
                .ok_or_else(|| format!("{path} can't be protected: it isn't inside the app's folder."))?;
            if !protected.iter().any(|known: &String| key(known) == key(&path)) {
                protected.push(path);
            }
        }
        check_program_is_free(&protected, &program)?;
        self.check_overlap(&folder, own_id)?;
        let folder = folder.display().to_string();
        Ok(Draft {
            name,
            repository,
            pattern,
            avoid,
            folder,
            program,
            protected,
            installed: draft.installed.trim().to_owned(),
            ..draft
        })
    }

    pub fn add(&self, draft: Draft) -> Result<String, String> {
        self.insert(draft).map(|(id, _)| id)
    }

    /// Gives back the app's ID, and its draft as it was saved.
    pub(crate) fn insert(&self, draft: Draft) -> Result<(String, Draft), String> {
        let draft = self.valid(draft, None)?;
        let saved = draft.clone();
        let read = program::version(&join(Path::new(&draft.folder), &draft.program));
        let reads_version = read.is_some_and(|version| compare(&version, &draft.installed).is_eq());
        let mut id = String::new();
        self.edit(|library| {
            library.installing = None;
            // Never the place of an app that was removed, whose history is still there.
            let history = lock(&self.history);
            let past = history.entries().iter().filter_map(|entry| entry.app.as_ref());
            let taken = library.apps.iter().map(|profile| &profile.id).chain(past);
            let highest = taken.filter_map(|id| id.parse::<u64>().ok()).max().unwrap_or(0);
            id = (highest + 1).to_string();
            library.apps.push(Profile {
                post_update: None,
                command_started: None,
                id: id.clone(),
                draft,
                icon: IconChoice::default(),
                reads_version,
                available: None,
                skipped: None,
                reviewed: false,
                reviewed_installer: false,
                announced: None,
                pending: None,
                unfinished: None,
            });
        })?;
        self.refresh_available();
        self.save_releases();
        // The user is looking at it, so there's nothing to announce.
        let _ =
            self.change(&id, |profile| profile.announced = profile.available.as_ref().map(|latest| latest.tag.clone()));
        Ok((id, saved))
    }

    pub fn update_draft(&self, id: &str, draft: Draft) -> Result<(), String> {
        let settings = self.profile(id)?.post_update.map(|command| command.settings);
        self.edit_app(id, draft, settings, |_| false)
    }

    pub fn edit_app(
        &self,
        id: &str,
        draft: Draft,
        settings: Option<CommandSettings>,
        confirm: impl FnOnce(String) -> bool,
    ) -> Result<(), String> {
        self.not_running(id)?;
        let draft = self.valid(draft, Some(id))?;
        let previous = self.profile(id)?.post_update;
        let command = settings
            .map(|settings| SavedCommand::approve(settings, previous, id, &draft, &self.neighbor, confirm))
            .transpose()?;
        self.not_running(id)?;
        self.change(id, |profile| {
            profile.post_update = command;
            // Another folder or repository has its own first update.
            if profile.draft.folder != draft.folder || profile.draft.repository != draft.repository {
                profile.reviewed = false;
                profile.reviewed_installer = false;
                profile.skipped = None;
                profile.unfinished = None;
            }
            profile.draft = draft;
        })?;
        self.refresh_available();
        self.save_releases();
        Ok(())
    }

    /// Forgets the app. Its folder stays as it is, except for the updater's own files.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.not_running(id)?;
        let profile = self.profile(id)?;
        let workspace = Workspace::new(&profile.draft.folder);
        let is_ours = self.neighbor.check(&workspace.app, None).is_ok();
        if is_ours && workspace.journal().exists() {
            return Err("An interrupted update has to be undone first. Use Try Again, then remove the app.".into());
        }
        self.edit(|library| library.apps.retain(|profile| profile.id != id))?;
        lock(&self.live).status.remove(id);
        self.forget_picture(&profile.icon);
        let _ = std::fs::remove_dir_all(self.store.installer_folder(id));
        if is_ours && workspace.exists() {
            let _ = std::fs::remove_dir_all(workspace.root());
        }
        (self.tell)(Event::Changed);
        Ok(())
    }

    pub fn skip(&self, id: &str, skip: bool) -> Result<(), String> {
        self.change(id, |profile| {
            profile.skipped = profile.available.as_ref().filter(|_| skip).map(|latest| latest.tag.clone());
            if skip {
                profile.unfinished = None;
            }
        })
    }

    // --- Finding releases --------------------------------------------------------------------------------------------

    pub(crate) fn releases(&self, repository: &str) -> Vec<Release> {
        lock(&self.cache)
            .repositories
            .get(&repository.to_lowercase())
            .map(|known| known.releases.clone())
            .unwrap_or_default()
    }

    fn fetch(&self, repository: &str) -> Result<(), EngineError> {
        let id = repository.to_lowercase();
        let etag = lock(&self.cache).repositories.get(&id).and_then(|known| known.etag.clone());
        if let Fetched::Releases { releases, etag } = self.source.fetch(repository, etag.as_deref())? {
            let mut cache = lock(&self.cache);
            let known = cache.repositories.entry(id).or_default();
            known.releases = releases;
            known.etag = etag;
        }
        Ok(())
    }

    /// Keeps what GitHub said about the apps in the library, so it's still there after a restart.
    fn save_releases(&self) {
        let used: HashSet<String> =
            lock(&self.library).apps.iter().map(|profile| profile.draft.repository.to_lowercase()).collect();
        let cache = lock(&self.cache);
        let mut kept = cache.clone();
        kept.repositories.retain(|repository, _| used.contains(repository));
        // Only a cache: without it, GitHub is asked again.
        let _ = self.store.save_cache(&kept);
    }

    pub fn detect(&self, page: &str) -> Result<Detected, String> {
        let repository = release::parse_repository(page)
            .ok_or("This isn't a GitHub page. It looks like https://github.com/owner/app.")?;
        self.fetch(&repository).map_err(|error| explain(&error, "the app"))?;
        let releases = self.releases(&repository);
        let usable = |pre_releases: bool| {
            release::newest(&releases, Wanted::ANY, pre_releases).map(|(release, _)| release.clone())
        };
        let (release, pre_release) = match usable(false) {
            Some(release) => (release, false),
            None => match usable(true) {
                Some(release) => (release, true),
                None if releases.is_empty() => return Err("This app has no releases on GitHub.".into()),
                None => {
                    return Err(
                        "This app's releases have nothing that can be used here: no zip or 7z, no program and no installer."
                            .into(),
                    );
                }
            },
        };
        let mut assets: Vec<_> = release.assets.iter().map(|asset| (release::rank(asset), asset)).collect();
        assets.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        let files: Vec<DetectedFile> = assets
            .into_iter()
            .map(|(_, asset)| DetectedFile {
                name: asset.name.clone(),
                size: asset.size,
                pattern: release::pattern_for(&asset.name, &release.tag),
                kind: release::kind(asset),
            })
            .collect();
        let name = repository.split('/').next_back().unwrap_or_default().to_owned();
        let tags = releases.iter().filter(|release| !release.draft).map(|release| release.tag.clone()).collect();
        Ok(Detected { repository, name, tag: release.tag.clone(), files, tags, pre_release })
    }

    /// The files of release `tag` that a pattern would find, among those GitHub listed last.
    pub fn try_pattern(&self, repository: &str, tag: &str, pattern: &str, avoid: &[String]) -> PatternMatch {
        let releases = self.releases(repository);
        let release = releases.iter().find(|release| release.tag == tag);
        let wanted = Wanted { pattern: pattern.trim(), avoid };
        PatternMatch {
            matching: release
                .iter()
                .flat_map(|release| &release.assets)
                .filter(|asset| wanted.fits(asset))
                .map(|asset| asset.name.clone())
                .collect(),
            picked: release.and_then(|release| wanted.pick(release)).map(|asset| asset.name.clone()),
        }
    }

    pub fn inspect(&self, path: &str, app_name: &str) -> Result<Inspected, String> {
        self.inspect_program(path, app_name, None)
    }

    pub fn inspect_program(
        &self,
        path: &str,
        app_name: &str,
        selected_program: Option<&str>,
    ) -> Result<Inspected, String> {
        folder::inspect(Path::new(path.trim()), app_name, selected_program)
    }

    /// The apps in the folders right inside `root` that neither this copy of Karakuri nor another one looks after.
    pub fn find_apps(&self, root: &str) -> Result<Vec<Candidate>, String> {
        finder::find(Path::new(root.trim()), &self.taken_folders())
    }

    pub fn find_program(&self, file: &str) -> Result<Candidate, String> {
        finder::find_program(Path::new(file), &self.taken_folders())
    }

    fn taken_folders(&self) -> impl Fn(&Path) -> bool + Sync + '_ {
        let own: Vec<PathBuf> =
            lock(&self.library).apps.iter().map(|profile| PathBuf::from(&profile.draft.folder)).collect();
        move |folder: &Path| own.iter().any(|other| folder::overlap(folder, other)) || self.neighbor.has(folder)
    }

    /// Pages on GitHub with a similar name.
    pub fn search(&self, name: &str) -> Result<Vec<Page>, String> {
        self.source.search(name.trim()).map_err(|error| explain(&error, "the app"))
    }

    /// Works out every app's newest version from what GitHub said last.
    fn refresh_available(&self) {
        let _ = self.edit(|library| {
            for profile in &mut library.apps {
                let releases = self.releases(&profile.draft.repository);
                if releases.is_empty() {
                    continue;
                }
                let newest = release::newest(&releases, profile.draft.wanted(), profile.draft.pre_releases);
                profile.available =
                    newest.map(|(release, asset)| Available { tag: release.tag.clone(), asset: asset.clone() });
                // Updated by hand in the meantime.
                if profile.reads_version
                    && let Some(version) =
                        program::version(&join(Path::new(&profile.draft.folder), &profile.draft.program))
                    && !compare(&version, &profile.draft.installed).is_eq()
                    && let Some(release) = releases.iter().find(|release| compare(&release.tag, &version).is_eq())
                {
                    profile.draft.installed = release.tag.clone();
                }
            }
        });
    }

    /// Asks GitHub about every app.
    pub fn check(&self) {
        {
            let mut live = lock(&self.live);
            if std::mem::replace(&mut live.checking, true) {
                return;
            }
        }
        (self.tell)(Event::Changed);
        let profiles = lock(&self.library).apps.clone();
        let mut answers: HashMap<String, Option<String>> = HashMap::new();
        let mut limited = None;
        for profile in &profiles {
            let repository = profile.draft.repository.to_lowercase();
            if answers.contains_key(&repository) {
                continue;
            }
            let problem = limited.clone().or_else(|| {
                self.fetch(&profile.draft.repository).err().map(|error| {
                    let message = explain(&error, &profile.draft.name);
                    if matches!(error, EngineError::RateLimited { .. }) {
                        limited = Some(message.clone());
                    }
                    message
                })
            });
            answers.insert(repository, problem);
        }
        lock(&self.cache).checked_at = Some(now());
        self.save_releases();
        self.refresh_available();
        {
            let mut live = lock(&self.live);
            live.checking = false;
            live.problems = profiles
                .iter()
                .filter_map(|profile| {
                    let problem = answers.get(&profile.draft.repository.to_lowercase()).cloned().flatten();
                    let gone = || {
                        let program = join(Path::new(&profile.draft.folder), &profile.draft.program);
                        (!program.is_file()).then(|| {
                            format!(
                                "{} isn't in its folder anymore. Edit the app to choose it again.",
                                profile.draft.program
                            )
                        })
                    };
                    Some((profile.id.clone(), problem.or_else(gone)?))
                })
                .collect();
        }
        self.announce();
        (self.tell)(Event::Changed);
    }

    fn announce(&self) {
        let new = |profile: &Profile| {
            let tag = profile.available.as_ref().map(|latest| &latest.tag);
            has_update(profile) && profile.announced.as_ref() != tag && profile.skipped.as_ref() != tag
        };
        let names: Vec<String> = lock(&self.library)
            .apps
            .iter()
            .filter(|profile| new(profile))
            .map(|profile| profile.draft.name.clone())
            .collect();
        if names.is_empty() {
            return;
        }
        let _ = self.edit(|library| {
            for profile in library.apps.iter_mut().filter(|profile| new(profile)) {
                profile.announced = profile.available.as_ref().map(|latest| latest.tag.clone());
            }
        });
        (self.tell)(Event::UpdatesFound { names });
    }

    /// Whether the time set in Settings has passed since the last check.
    pub fn is_check_due(&self) -> bool {
        let hours = u64::from(self.settings().check_hours);
        let last = lock(&self.cache).checked_at.unwrap_or(0);
        // A clock set back must not stop the checks.
        let elapsed = now().checked_sub(last).unwrap_or(u64::MAX);
        hours > 0 && elapsed >= hours * 3600 && !lock(&self.library).apps.is_empty()
    }

    /// The notes of every version an update brings, newest first, or of the installed version when there is none.
    pub fn notes(&self, id: &str) -> Result<Vec<Notes>, String> {
        let profile = self.profile(id)?;
        let known = self.known_notes(&profile);
        if !known.is_empty() {
            return Ok(known);
        }
        self.fetch(&profile.draft.repository).map_err(|error| explain(&error, &profile.draft.name))?;
        self.save_releases();
        Ok(self.known_notes(&profile))
    }

    fn known_notes(&self, profile: &Profile) -> Vec<Notes> {
        let installed = &profile.draft.installed;
        let target = profile.available.as_ref().map(|latest| latest.tag.clone()).filter(|tag| is_newer(tag, installed));
        let mut releases: Vec<Release> = self
            .releases(&profile.draft.repository)
            .into_iter()
            .filter(|release| match &target {
                Some(target) => {
                    is_newer(&release.tag, installed)
                        && compare(&release.tag, target).is_le()
                        && (profile.draft.pre_releases || !release.prerelease)
                        && !release.draft
                }
                None => compare(&release.tag, installed).is_eq(),
            })
            .collect();
        releases.sort_by(|left, right| compare(&right.tag, &left.tag));
        releases
            .into_iter()
            .map(|release| Notes {
                tag: release.tag,
                date: release.published_at,
                body: release.body.unwrap_or_default(),
            })
            .collect()
    }

    fn record(&self, profile: &Profile, from: &str, to: &str, outcome: Outcome, command: Option<CommandResult>) {
        let entry = Entry {
            at: now(),
            app: Some(profile.id.clone()),
            name: profile.draft.name.clone(),
            repository: profile.draft.repository.clone(),
            from: from.to_owned(),
            to: to.to_owned(),
            outcome,
            command,
        };
        // Not worth failing an update that worked.
        let _ = lock(&self.history).add(entry);
    }

    /// Everything that was updated, newest first.
    pub fn history(&self) -> Vec<Entry> {
        let apps = lock(&self.library).apps.clone();
        let mut entries = lock(&self.history).entries().to_vec();
        entries.reverse();
        for entry in &mut entries {
            entry.app = place_of(entry, &apps);
        }
        entries
    }

    // --- Updating ----------------------------------------------------------------------------------------------------

    fn not_running(&self, id: &str) -> Result<(), String> {
        if lock(&self.live).running.contains_key(id) { Err("This app is being updated.".into()) } else { Ok(()) }
    }

    fn set(&self, id: &str, status: Option<Status>) {
        {
            let mut live = lock(&self.live);
            match status {
                Some(status) => live.status.insert(id.to_owned(), status),
                None => live.status.remove(id),
            };
        }
        (self.tell)(Event::Changed);
    }

    /// `to` is the version it was about.
    fn fail(&self, profile: &Profile, restoring: bool, to: Option<&str>, failure: Failure) {
        let Failure { message, detail, interrupted } = failure;
        if let Some(to) = to {
            let outcome = Outcome::Failed { message: message.clone(), restoring };
            let repeats = lock(&self.history)
                .entries()
                .iter()
                .rfind(|entry| entry.app.as_ref() == Some(&profile.id))
                .is_some_and(|last| last.to == to && last.outcome == outcome);
            // An interrupted installer is told about at every start until it's dealt with.
            if !(repeats && interrupted) {
                self.record(profile, &profile.draft.installed, to, outcome, None);
            }
        }
        self.set(&profile.id, Some(Status::Failed { message: message.clone(), detail, restoring, interrupted }));
        (self.tell)(Event::Failed { id: profile.id.clone(), name: profile.draft.name.clone(), message, interrupted });
    }

    fn start(
        self: &Arc<Self>,
        id: &str,
        restoring: bool,
        to: Option<String>,
        work: impl FnOnce(&Self, &Profile, &Control) -> Result<Option<Status>, Failure> + Send + 'static,
    ) -> Result<(), String> {
        let profile = self.profile(id)?;
        self.neighbor.check(Path::new(&profile.draft.folder), None)?;
        let control = Arc::new(Control::default());
        {
            let mut live = lock(&self.live);
            if live.running.contains_key(id) {
                return Ok(());
            }
            live.running.insert(id.to_owned(), Arc::clone(&control));
            live.status.insert(id.to_owned(), Status::Working { step: Step::Waiting, done: 0, total: 0, restoring });
        }
        (self.tell)(Event::Changed);
        let manager = Arc::clone(self);
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&manager, &profile, &control)))
                .unwrap_or_else(|_| {
                    Err(Failure {
                        message: "Something went wrong in Karakuri. Try again.".into(),
                        detail: String::new(),
                        interrupted: false,
                    })
                });
            lock(&manager.live).running.remove(&profile.id);
            match result {
                Ok(status) => {
                    if let Some(Status::Done { from, to, restored }) = &status {
                        let outcome = if *restored { Outcome::Restored } else { Outcome::Updated };
                        let command = lock(&control.command).take();
                        let warning = command.as_ref().and_then(|result| result.problem.clone());
                        let attempted = command.is_some();
                        manager.record(&profile, from, to, outcome, command);
                        if attempted {
                            let _ = manager.change(&profile.id, |saved| saved.command_started = None);
                        }
                        let (id, name) = (profile.id.clone(), profile.draft.name.clone());
                        if let Some(message) = warning {
                            (manager.tell)(Event::CommandWarning { id, name, message });
                        } else {
                            (manager.tell)(Event::Finished { id, name, to: to.clone(), restored: *restored });
                        }
                    }
                    manager.set(&profile.id, status);
                }
                Err(failure) => manager.fail(&profile, restoring, to.as_deref(), failure),
            }
            manager.end_change(&control);
        });
        Ok(())
    }

    /// `once` updates with another type than the app's own, this time only.
    pub fn update(self: &Arc<Self>, id: &str, once: Option<UpdateType>) -> Result<(), String> {
        let profile = self.profile(id)?;
        // An interrupted installer can be run again even when the app already says it's new.
        let again = profile.unfinished.clone().filter(|unfinished| unfinished.installing);
        let latest = match again {
            Some(unfinished) => Some(unfinished.latest),
            None => profile.available.clone().filter(|_| has_update(&profile)),
        };
        self.run(id, latest, once, false)
    }

    fn run(
        self: &Arc<Self>,
        id: &str,
        latest: Option<Available>,
        once: Option<UpdateType>,
        resumed: bool,
    ) -> Result<(), String> {
        let to = latest.as_ref().map(|latest| latest.tag.clone());
        self.start(id, false, to, move |manager, profile, control| {
            control.resumed.store(resumed, Ordering::Relaxed);
            let unfinished = latest.clone().map(|latest| Unfinished { latest, once, installing: false });
            let _ = manager.change(&profile.id, |saved| saved.unfinished = unfinished);
            let result = manager.run_update(profile, latest, once, control);
            if !matches!(result, Err(EngineError::Interrupted(_))) {
                let _ = manager.change(&profile.id, |saved| saved.unfinished = None);
            }
            result.or_else(|error| cancelled_or_failed(error, profile))
        })
    }

    pub fn update_all(self: &Arc<Self>) {
        let waiting: Vec<String> =
            self.snapshot().apps.into_iter().filter(|app| app.status == Status::Update).map(|app| app.id).collect();
        for id in waiting {
            let _ = self.update(&id, None);
        }
    }

    pub fn restore(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let to = apply::restorable(&Workspace::new(&self.profile(id)?.draft.folder));
        self.start(id, true, to, |manager, profile, control| {
            manager.run_restore(profile, control).or_else(|error| cancelled_or_failed(error, profile))
        })
    }

    fn control(&self, id: &str) -> Option<Arc<Control>> {
        lock(&self.live).running.get(id).cloned()
    }

    /// Stops an update that hasn't started replacing files, or dismisses the result of one.
    pub fn cancel(&self, id: &str) {
        match self.control(id) {
            Some(control) => control.cancel.store(true, Ordering::Relaxed),
            None => {
                if self.profile(id).is_ok_and(|profile| profile.unfinished.is_some()) {
                    let _ = self.change(id, |profile| profile.unfinished = None);
                }
                self.set(id, None);
            }
        }
    }

    pub fn confirm(&self, id: &str) {
        if let Some(control) = self.control(id) {
            control.confirmed.store(true, Ordering::Relaxed);
        }
    }

    pub fn ask_again(&self, id: &str) {
        if let Some(control) = self.control(id) {
            control.ask_again.store(true, Ordering::Relaxed);
        }
    }

    /// Protects one more file or folder. A review that is open is worked out again.
    pub fn protect(&self, id: &str, path: &str) -> Result<(), String> {
        let path = safe_relative(path).ok_or("This isn't inside the app's folder.")?;
        check_program_is_free(std::slice::from_ref(&path), &self.profile(id)?.draft.program)?;
        self.change(id, |profile| {
            if !profile.draft.protected.iter().any(|known| key(known) == key(&path)) {
                profile.draft.protected.push(path);
            }
        })
    }

    /// Waits for the other updates to finish theirs.
    pub(crate) fn take_turn(&self, control: &Control) -> Result<MutexGuard<'_, ()>, EngineError> {
        loop {
            match self.turn.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(TryLockError::Poisoned(guard)) => return Ok(guard.into_inner()),
                Err(TryLockError::WouldBlock) => pause(control)?,
            }
        }
    }

    /// Shows the start of a step at once, and how far it is a few times a second.
    pub(crate) fn steps<'a>(&'a self, show: impl Fn(u64, u64) + 'a) -> impl FnMut(u64, u64) + 'a {
        show(0, 0);
        let mut shown = Instant::now();
        move |done, total| {
            if shown.elapsed() >= Duration::from_millis(100) {
                shown = Instant::now();
                show(done, total);
            }
        }
    }

    fn step(&self, id: &str, step: Step, restoring: bool) -> impl FnMut(u64, u64) + '_ {
        let id = id.to_owned();
        self.steps(move |done, total| self.set(&id, Some(Status::Working { step, done, total, restoring })))
    }

    /// Downloads a release, checks it and lays its files ready beside the app. `program` is the name a single program
    /// gets.
    pub(crate) fn stage<'a>(
        &'a self,
        latest: &Available,
        program: &str,
        workspace: &Workspace,
        lock_file: &Lock,
        control: &Control,
        show: &dyn Fn(Step) -> Progress<'a>,
    ) -> Result<Staged, EngineError> {
        let folder = workspace.root();
        let checked = if download::is_here(&latest.asset, &workspace.download()) {
            Checked::Checksum
        } else {
            check_space(folder, latest.asset.size)?;
            let goes_on = download::is_partly_here(&latest.asset, &workspace.download());
            let mut progress = show(if goes_on { Step::Resuming } else { Step::Downloading });
            let resuming = control.resumed.load(Ordering::Relaxed);
            self.source.download(&latest.asset, &workspace.download(), resuming, &control.cancel, &mut progress)?
        };
        let mut progress = show(Step::Unpacking);
        let kind = release::kind(&latest.asset).unwrap_or(Kind::Archive);
        let files = match kind {
            Kind::Archive => {
                let mut contents = Contents::read(&workspace.download())?;
                check_space(folder, contents.unpacked_size)?;
                contents.unpack(workspace, lock_file, &control.cancel, &mut progress)?;
                contents.files().map(str::to_owned).collect()
            }
            Kind::Program => {
                check_space(folder, latest.asset.size)?;
                match executable::stage(workspace, lock_file, program) {
                    // Its name didn't say so.
                    Err(EngineError::IsInstaller) => {
                        return Ok(Staged { kind: Kind::Installer, files: Vec::new(), checked });
                    }
                    staged => staged?,
                }
                vec![program.to_owned()]
            }
            Kind::Installer => Vec::new(),
        };
        Ok(Staged { kind, files, checked })
    }

    fn run_update(
        &self,
        profile: &Profile,
        latest: Option<Available>,
        once: Option<UpdateType>,
        control: &Control,
    ) -> Result<Option<Status>, EngineError> {
        let id = &profile.id;
        let turn = self.take_turn(control)?;
        let mut workspace = Workspace::new(&profile.draft.folder);
        let folder = Path::new(&profile.draft.folder);
        if !folder.is_dir() {
            return Err(EngineError::io(folder, std::io::ErrorKind::NotFound.into()));
        }
        let by_installer = latest.as_ref().is_some_and(|latest| release::kind(&latest.asset) == Some(Kind::Installer));
        // Left by a time when this app came as an archive.
        if by_installer && workspace.exists() {
            apply::recover(&workspace, &workspace.lock()?)?;
        }
        if by_installer {
            workspace = Workspace::elsewhere(folder, self.store.installer_folder(id));
        }
        let lock_file = workspace.lock()?;
        apply::recover(&workspace, &lock_file)?;
        let Some(latest) = latest else { return Ok(None) };
        for name in INSTALLER_NAMES {
            // Karakuri closed while it ran.
            if !workspace.download().exists() {
                let _ = std::fs::rename(workspace.inside(name), workspace.download());
            }
        }

        let show = |step| -> Progress<'_> { Box::new(self.step(id, step, false)) };
        let staged = self.stage(&latest, &profile.draft.program, &workspace, &lock_file, control, &show)?;
        if staged.kind == Kind::Installer {
            let result = self.finish_by_installer(profile, &latest, &staged, &workspace, turn, control);
            drop(lock_file);
            if matches!(result, Ok(Some(_))) {
                // Nothing in there leads back to the old version anymore.
                let _ = std::fs::remove_dir_all(workspace.root());
                let _ = std::fs::remove_dir_all(Workspace::new(folder).root());
            }
            return result;
        }
        // From here, a cancelled update leaves nothing but its download, so starting it again is quick.
        let result = self.finish_update(profile, &latest, &staged, once, &workspace, &lock_file, turn, control);
        if result.is_err() && !workspace.journal().exists() {
            let _ = std::fs::remove_dir_all(workspace.staging());
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_update<'a>(
        &'a self,
        profile: &Profile,
        latest: &Available,
        staged: &Staged,
        once: Option<UpdateType>,
        workspace: &Workspace,
        lock_file: &Lock,
        turn: MutexGuard<'a, ()>,
        control: &Control,
    ) -> Result<Option<Status>, EngineError> {
        let id = &profile.id;
        let update_type = match staged.kind {
            Kind::Archive => once.or(profile.draft.update_type).unwrap_or_else(|| self.settings().default_update_type),
            Kind::Program | Kind::Installer => UpdateType::Merge,
        };
        // The wrong archive or the wrong folder would replace something else entirely.
        if !staged.files.iter().any(|file| key(file) == key(&profile.draft.program)) {
            return Err(EngineError::BadArchive(format!("{} isn't in it", profile.draft.program)));
        }
        // Others may go on while the user reads, or while the app takes its time to close.
        drop(turn);
        if !profile.reviewed || once.is_some() {
            self.review(profile, staged, update_type, workspace, control)?;
        }
        let was_open = self.close(profile, staged.kind == Kind::Program, false, control)?;

        let turn = self.take_turn(control)?;
        self.still_allowed(profile, false)?;
        self.begin_change(control)?;
        let mut progress = self.step(id, Step::Replacing, false);
        // Planned again, because the app may have changed its files since.
        let draft = self.profile(id).map_or_else(|_| profile.draft.clone(), |profile| profile.draft);
        let protected = protected_of(&draft);
        let plan =
            make_plan(workspace, staged, update_type, &draft.program, &protected, self.settings().keep_dotfiles)?;
        let _ = self.change(id, |profile| profile.pending = Some(latest.tag.clone()));
        let result = apply::install(
            workspace,
            lock_file,
            &plan,
            &protected,
            &draft.installed,
            &latest.tag,
            &mut |done, total| progress(done as u64, total as u64),
        );
        drop(turn);
        let change = result.inspect_err(|error| self.forget_pending(id, error))?;

        let program = join(Path::new(&draft.folder), &draft.program);
        let command = profile.post_update.as_ref();
        let saved = self.change(id, |profile| {
            profile.pending = None;
            profile.unfinished = None;
            profile.command_started = command
                .map(|_| Started { from: change.from.clone(), history_length: lock(&self.history).entries().len() });
            profile.reviewed = true;
            profile.skipped = None;
            profile.reads_version =
                program::version(&program).is_some_and(|version| compare(&version, &change.to).is_eq());
            profile.draft.installed = change.to.clone();
        });
        if let Some(command) = command {
            drop(self.step(id, Step::PostUpdate, false));
            let result = if saved.is_ok() {
                command.run(id, &draft, &self.neighbor)
            } else {
                CommandResult::failed("Couldn't save the installed version, so the command was skipped.")
            };
            let success = result.problem.is_none();
            *lock(&control.command) = Some(result);
            if success {
                reopen(&draft, was_open);
            }
        } else {
            reopen(&draft, was_open);
        }
        Ok(Some(Status::Done { from: change.from, to: change.to, restored: false }))
    }

    /// Runs the app's own installer. It can't be undone, so all that's left to do is see whether it worked.
    fn finish_by_installer<'a>(
        &'a self,
        profile: &Profile,
        latest: &Available,
        staged: &Staged,
        workspace: &Workspace,
        turn: MutexGuard<'a, ()>,
        control: &Control,
    ) -> Result<Option<Status>, EngineError> {
        let id = &profile.id;
        self.still_allowed(profile, true)?;
        let download = workspace.download();
        let maker = installer_maker(&download)?;
        drop(turn);
        let folder = Path::new(&profile.draft.folder);
        // Started by itself after a restart, it would come out of nowhere.
        if !profile.reviewed_installer || control.resumed.load(Ordering::Relaxed) {
            let review = Review {
                update_type: UpdateType::Merge,
                installed: Files::default(),
                replaced: 0,
                removed: Files::default(),
                unknown: Files::default(),
                links: Vec::new(),
                protected: Vec::new(),
                worth_protecting: Vec::new(),
                backup_size: 0,
                running: !processes::running_in(folder).is_empty(),
                checksum: staged.checked == Checked::Checksum,
                installer: Some(InstallerReview { silent: installer::is_silent(maker) }),
            };
            self.set(id, Some(Status::Review { review: Box::new(review) }));
            (self.tell)(Event::NeedsReview { id: id.clone(), name: profile.draft.name.clone() });
            while !control.confirmed.load(Ordering::Relaxed) {
                pause(control)?;
            }
        }
        let was_open = self.close(profile, false, false, control)?;

        let turn = self.take_turn(control)?;
        self.still_allowed(profile, true)?;
        self.begin_change(control)?;
        drop(self.step(id, Step::Installing, false));
        // Checked when it was downloaded, but it may have been lying there for a while since.
        if latest.asset.digest.is_some() && !download::is_here(&latest.asset, &download) {
            download::discard(&download);
            return Err(EngineError::BadDownload("it changed after it was downloaded".into()));
        }
        let program = join(folder, &profile.draft.program);
        let look = || {
            let file = program.metadata().ok();
            (
                program::version(&program),
                file.as_ref().map(|file| file.len()),
                file.and_then(|file| file.modified().ok()),
            )
        };
        let before = look();
        // Windows goes by the ending.
        let [program_name, package_name] = INSTALLER_NAMES;
        let name = if maker == Some(executable::Maker::Msi) { package_name } else { program_name };
        let ready = workspace.inside(name);
        std::fs::rename(&download, &ready).map_err(|error| EngineError::io(&download, error))?;
        let _ = self.change(id, |profile| {
            profile.pending = Some(latest.tag.clone());
            profile.unfinished = Some(Unfinished { latest: latest.clone(), once: None, installing: true });
        });
        let result = self.source.run_installer(&ready, maker);
        // Some hand over to another program and end first.
        let ended = Instant::now();
        let mut after = look();
        while result.is_ok() && (after == before || after.1.is_none()) && ended.elapsed() < installer::SETTLES_WITHIN {
            sleep(LOOK_EVERY);
            after = look();
        }
        drop(turn);
        let _ = self.change(id, |profile| profile.pending = None);
        // Kept for the next try.
        let _ = std::fs::rename(&ready, &download);
        result?;
        let is_new = after.0.as_ref().is_some_and(|version| compare(version, &latest.tag).is_eq());
        if after.1.is_none() || (after == before && !is_new) {
            return Err(EngineError::InstallerChangedNothing);
        }
        let from = profile.draft.installed.clone();
        let _ = self.change(id, |profile| {
            profile.reviewed_installer = true;
            profile.skipped = None;
            profile.reads_version = is_new;
            profile.draft.installed = latest.tag.clone();
        });
        // Many installers open the app by themselves.
        if processes::running_in(folder).is_empty() {
            reopen(&profile.draft, was_open);
        }
        Ok(Some(Status::Done { from, to: latest.tag.clone(), restored: false }))
    }

    /// Asked again right before files change: the daily version may have been given the app since.
    fn still_allowed(&self, profile: &Profile, by_installer: bool) -> Result<(), EngineError> {
        let installer_of = by_installer.then_some(profile.draft.repository.as_str());
        self.neighbor.check(Path::new(&profile.draft.folder), installer_of).map_err(EngineError::Refused)
    }

    fn forget_pending(&self, id: &str, error: &EngineError) {
        // Kept when files are still out of place, so the next start knows there's something left to undo.
        if !matches!(error, EngineError::RollbackIncomplete { .. }) {
            let _ = self.change(id, |profile| profile.pending = None);
        }
    }

    /// Shows what the first update would do, and waits for the user's word.
    fn review(
        &self,
        profile: &Profile,
        staged: &Staged,
        update_type: UpdateType,
        workspace: &Workspace,
        control: &Control,
    ) -> Result<(), EngineError> {
        let folder = Path::new(&profile.draft.folder);
        let program = &profile.draft.program;
        let mut shown: Option<Vec<String>> = None;
        while !control.confirmed.load(Ordering::Relaxed) {
            let protected_now = self.profile(&profile.id).map(|profile| profile.draft.protected).unwrap_or_default();
            if shown.as_ref() != Some(&protected_now) {
                let protected = Protected::new(&protected_now);
                let plan =
                    make_plan(workspace, staged, update_type, program, &protected, self.settings().keep_dotfiles)?;
                let mut worth_protecting = plan::suggest_protected(folder, &staged.files)?;
                // A clean update only endangers what it moves away, and a single program only itself.
                let stays = |name: &String| {
                    let inside = format!("{}/", key(name));
                    (update_type == UpdateType::Clean || staged.kind == Kind::Program)
                        && !plan.displaced().any(|file| key(file).starts_with(&inside))
                };
                worth_protecting.retain(|name| !protected.covers(name) && !plan.links.contains(name) && !stays(name));
                let backup_size =
                    plan.displaced().filter_map(|file| join(folder, file).metadata().ok()).map(|data| data.len()).sum();
                let review = Review {
                    update_type,
                    installed: Files::of(plan.installed()),
                    replaced: plan.replaced.len(),
                    removed: Files::of(&plan.removed),
                    unknown: Files::of(&plan.unknown),
                    links: plan.links.clone(),
                    protected: protected_now.clone(),
                    worth_protecting,
                    backup_size,
                    running: !processes::running_in(&in_the_way(profile, staged.kind == Kind::Program)).is_empty(),
                    checksum: staged.checked == Checked::Checksum,
                    installer: None,
                };
                self.set(&profile.id, Some(Status::Review { review: Box::new(review) }));
                if shown.is_none() {
                    (self.tell)(Event::NeedsReview { id: profile.id.clone(), name: profile.draft.name.clone() });
                }
                shown = Some(protected_now);
            }
            pause(control)?;
        }
        Ok(())
    }

    /// Asks the app to close, and waits for as long as it takes. `true` when it was open.
    fn close(
        &self,
        profile: &Profile,
        only_program: bool,
        restoring: bool,
        control: &Control,
    ) -> Result<bool, EngineError> {
        let place = in_the_way(profile, only_program);
        let running = processes::running_in(&place);
        if running.is_empty() {
            return Ok(false);
        }
        drop(self.step(&profile.id, Step::Closing, restoring));
        processes::ask_to_close(&running);
        let mut asked = Instant::now();
        let mut told = false;
        let mut blocked = false;
        loop {
            pause(control)?;
            let running = processes::running_in(&place);
            if running.is_empty() {
                return Ok(true);
            }
            if control.ask_again.swap(false, Ordering::Relaxed) {
                drop(self.step(&profile.id, Step::Closing, restoring));
                processes::ask_to_close(&running);
                asked = Instant::now();
                blocked = false;
            }
            if !blocked && asked.elapsed() >= CLOSE_PATIENCE {
                blocked = true;
                self.set(&profile.id, Some(Status::Blocked { restoring }));
                if !std::mem::replace(&mut told, true) {
                    (self.tell)(Event::Blocked { id: profile.id.clone(), name: profile.draft.name.clone() });
                }
            }
        }
    }

    fn run_restore(&self, profile: &Profile, control: &Control) -> Result<Option<Status>, EngineError> {
        let id = &profile.id;
        let workspace = Workspace::new(&profile.draft.folder);
        let lock_file = workspace.lock()?;
        apply::recover(&workspace, &lock_file)?;
        let version = apply::restorable(&workspace).ok_or(EngineError::NothingToRestore)?;
        let only_program = apply::last_change(&workspace)?.is_some_and(|last| last.is_only(&profile.draft.program));
        let was_open = self.close(profile, only_program, true, control)?;
        let turn = self.take_turn(control)?;
        self.still_allowed(profile, false)?;
        self.begin_change(control)?;
        let mut progress = self.step(id, Step::Replacing, true);
        let _ = self.change(id, |profile| profile.pending = Some(version.clone()));
        let result = apply::restore(&workspace, &lock_file, &protected_of(&profile.draft), &mut |done, total| {
            progress(done as u64, total as u64)
        });
        drop(turn);
        let change = result.inspect_err(|error| self.forget_pending(id, error))?;
        let _ = self.change(id, |profile| {
            profile.pending = None;
            profile.draft.installed = change.to.clone();
            // Going back was a choice, so the version that was left isn't offered again.
            profile.skipped = is_newer(&change.from, &change.to).then(|| change.from.clone());
        });
        reopen(&profile.draft, was_open);
        Ok(Some(Status::Done { from: change.from, to: change.to, restored: true }))
    }

    pub fn open_app(&self, id: &str) -> Result<(), String> {
        let profile = self.profile(id)?;
        program::open(&join(Path::new(&profile.draft.folder), &profile.draft.program))
            .map_err(|error| format!("Couldn't open {}: {error}", profile.draft.name))
    }

    pub fn icon(&self, id: &str) -> Option<String> {
        let Profile { icon: choice, draft, .. } = self.profile(id).ok()?;
        let chosen = match choice {
            IconChoice::Automatic => None,
            IconChoice::Folder => Icon::of_folder(Path::new(&draft.folder)).and_then(|icon| icon.address()),
            IconChoice::Program => program_icon(&draft).and_then(|icon| icon.address()),
            IconChoice::Picture { file } => icon::kept_picture(&self.store.picture(&file)),
        };
        chosen.or_else(|| automatic_icon(program_icon(&draft), Icon::of_folder(Path::new(&draft.folder)))?.address())
    }

    pub fn icons(&self, id: &str) -> Result<Icons, String> {
        let Profile { icon: choice, draft, .. } = self.profile(id)?;
        let address = |icon: Option<Icon>| icon.and_then(|icon| icon.address());
        let folder = || Icon::of_folder(Path::new(&draft.folder));
        Ok(Icons {
            automatic: address(automatic_icon(program_icon(&draft), folder())),
            folder: address(folder()),
            program: address(program_icon(&draft)),
            picture: match choice {
                IconChoice::Picture { file } => icon::kept_picture(&self.store.picture(&file)),
                _ => None,
            },
        })
    }

    /// Never touches the app's own files.
    pub fn choose_icon(&self, id: &str, choice: IconChoice) -> Result<(), String> {
        if matches!(choice, IconChoice::Picture { .. }) {
            return Err("Choose the picture itself.".into());
        }
        self.change_icon(id, choice)
    }

    pub fn choose_picture(&self, id: &str, picture: &Path) -> Result<(), String> {
        let png = icon::import(picture)?;
        // Another name each time, so the window sees that it changed.
        let moment = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        let file = format!("{id}-{moment}.png");
        let target = self.store.picture(&file);
        let kept = target.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&target, png));
        kept.map_err(|error| format!("Couldn't keep a copy of this picture: {error}"))?;
        self.change_icon(id, IconChoice::Picture { file })
    }

    fn change_icon(&self, id: &str, choice: IconChoice) -> Result<(), String> {
        let before = self.profile(id)?.icon;
        self.change(id, |profile| profile.icon = choice.clone())?;
        if before != choice {
            self.forget_picture(&before);
        }
        Ok(())
    }

    fn forget_picture(&self, icon: &IconChoice) {
        if let IconChoice::Picture { file } = icon {
            let _ = std::fs::remove_file(self.store.picture(file));
        }
    }
}

fn program_icon(draft: &Draft) -> Option<Icon> {
    Icon::read(&join(Path::new(&draft.folder), &draft.program), 0)
}

fn automatic_icon(program: Option<Icon>, folder: Option<Icon>) -> Option<Icon> {
    match program {
        Some(own) if !own.is_stand_in() => Some(own),
        stand_in => folder.or(stand_in),
    }
}

/// An app that was removed and added again takes its history back.
fn place_of(entry: &Entry, apps: &[Profile]) -> Option<String> {
    let same_place = apps.iter().find(|profile| Some(&profile.id) == entry.app.as_ref());
    let same_page = || apps.iter().find(|profile| profile.draft.repository.eq_ignore_ascii_case(&entry.repository));
    same_place.or_else(same_page).map(|profile| profile.id.clone())
}

fn has_update(profile: &Profile) -> bool {
    profile.available.as_ref().is_some_and(|latest| is_newer(&latest.tag, &profile.draft.installed))
}

/// Where running programs have to close. When only the app's program is replaced, others in its folder can stay open:
/// single programs are often kept together.
fn in_the_way(profile: &Profile, only_program: bool) -> PathBuf {
    let folder = Path::new(&profile.draft.folder);
    if only_program { join(folder, &profile.draft.program) } else { folder.to_path_buf() }
}

fn make_plan(
    workspace: &Workspace,
    staged: &Staged,
    update_type: UpdateType,
    program: &str,
    protected: &Protected,
    keep_dotfiles: bool,
) -> Result<Plan, EngineError> {
    if staged.kind == Kind::Program {
        return plan::make_single(&workspace.app, program, protected);
    }
    let last = apply::last_change(workspace)?;
    let installed = last.as_ref().map(apply::Change::installed);
    plan::make(&workspace.app, &staged.files, installed, protected, update_type, keep_dotfiles)
}

pub(crate) fn pause(control: &Control) -> Result<(), EngineError> {
    if control.cancel.load(Ordering::Relaxed) {
        return Err(EngineError::Cancelled);
    }
    sleep(LOOK_EVERY);
    Ok(())
}

fn cancelled_or_failed(error: EngineError, profile: &Profile) -> Result<Option<Status>, Failure> {
    match error {
        EngineError::Cancelled => Ok(None),
        EngineError::BadArchive(reason) if reason.contains(&profile.draft.program) => Err(Failure {
            message: format!(
                "The new version has no {}. It may be the wrong file or folder, so nothing was replaced.",
                profile.draft.program
            ),
            detail: String::new(),
            interrupted: false,
        }),
        error => Err(Failure {
            message: explain(&error, &profile.draft.name),
            detail: detail(&error),
            interrupted: matches!(error, EngineError::Interrupted(_) | EngineError::CannotResume(_)),
        }),
    }
}

fn reopen(draft: &Draft, was_open: bool) {
    if was_open && draft.reopen {
        let _ = program::open(&join(Path::new(&draft.folder), &draft.program));
    }
}
