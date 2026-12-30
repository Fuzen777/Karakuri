//! What is saved, and what the window is shown.

use std::path::PathBuf;

use crate::post_update::{CommandSettings, SavedCommand, Started};
use serde::{Deserialize, Serialize};
use update_engine::plan::UpdateType;
use update_engine::release::{Asset, Kind, Wanted};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Backdrop {
    #[default]
    Solid,
    Mica,
    MicaAlt,
    Acrylic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    List,
    #[default]
    Cards,
    Tiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    #[default]
    Name,
    LastUpdated,
    LatestRelease,
    Author,
}

/// The parts of the library, by what they ask of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Pending,
    NeedsYou,
    Updates,
    Current,
}

/// What Karakuri does about its own new versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SelfUpdate {
    Manual,
    Notify,
    Download,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    /// What both themes showed before the window kept a choice for each. It only starts those off now.
    pub backdrop: Backdrop,
    /// How clear it was, in percent.
    pub backdrop_strength: u8,
    pub view: View,
    pub sort: Sort,
    pub collapsed_groups: Vec<Group>,
    pub default_update_type: UpdateType,
    /// A Clean update leaves files and folders starting with a dot alone, at the top of the app's folder.
    pub keep_dotfiles: bool,
    /// Hours between checks. 0 only checks when asked.
    pub check_hours: u32,
    pub notify: bool,
    pub watch_clipboard: bool,
    /// Closing the window keeps the app in the tray, so it can go on checking.
    pub keep_in_tray: bool,
    pub start_with_windows: bool,
    /// Where new apps get their own folder. Asked for at the first install.
    pub apps_folder: Option<String>,
    /// What an install starts out with.
    pub shortcuts: Shortcuts,
    pub self_update: SelfUpdate,
    /// Opens What's New by itself after an update.
    pub show_whats_new: bool,
    /// The version whose What's New was last seen. `None` in a library from before it was kept.
    pub seen_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcuts {
    pub start_menu: bool,
    pub desktop: bool,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self { start_menu: true, desktop: true }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            backdrop: Backdrop::Solid,
            backdrop_strength: 80,
            view: View::Cards,
            sort: Sort::Name,
            collapsed_groups: Vec::new(),
            default_update_type: UpdateType::Merge,
            keep_dotfiles: true,
            check_hours: 12,
            notify: true,
            watch_clipboard: false,
            keep_in_tray: true,
            start_with_windows: false,
            apps_folder: None,
            shortcuts: Shortcuts::default(),
            self_update: SelfUpdate::Notify,
            show_whats_new: true,
            seen_version: None,
        }
    }
}

/// What the user decides about an app, when adding it or later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub name: String,
    /// `owner/name`
    pub repository: String,
    /// The release file's name, `*` standing for its version.
    pub pattern: String,
    /// Text the release file's name must not have.
    #[serde(default)]
    pub avoid: Vec<String>,
    pub folder: String,
    /// Inside the folder.
    pub program: String,
    pub protected: Vec<String>,
    /// `None` follows Settings.
    pub update_type: Option<UpdateType>,
    pub reopen: bool,
    pub pre_releases: bool,
    pub installed: String,
}

impl Draft {
    pub fn wanted(&self) -> Wanted<'_> {
        Wanted { pattern: &self.pattern, avoid: &self.avoid }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub tag: String,
    pub asset: Asset,
}

/// Where an app's icon comes from.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IconChoice {
    /// The program's, or the folder's when the program only has a stand-in.
    #[default]
    Automatic,
    Folder,
    Program,
    /// A copy of the user's picture, by its name among Karakuri's own files.
    Picture {
        file: String,
    },
}

/// What there is to choose from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Icons {
    pub automatic: Option<String>,
    pub folder: Option<String>,
    pub program: Option<String>,
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_update: Option<SavedCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_started: Option<Started>,
    pub id: String,
    #[serde(flatten)]
    pub draft: Draft,
    #[serde(default)]
    pub icon: IconChoice,
    /// The program says which version it is, and was right about it so far.
    #[serde(default)]
    pub reads_version: bool,
    #[serde(default)]
    pub available: Option<Available>,
    #[serde(default)]
    pub skipped: Option<String>,
    /// Its first update was reviewed. Later ones only take a click.
    #[serde(default)]
    pub reviewed: bool,
    /// The same, for an update by an installer: it changes other things.
    #[serde(default)]
    pub reviewed_installer: bool,
    /// Already announced, so each version is only announced once.
    #[serde(default)]
    pub announced: Option<String>,
    /// The version being put in place. Still set at the next start if the updater was cut short.
    #[serde(default)]
    pub pending: Option<String>,
    /// The update the user asked for, until it ends one way or another.
    #[serde(default)]
    pub unfinished: Option<Unfinished>,
}

/// An update to go on with at the next start, if Karakuri closes before it ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unfinished {
    pub latest: Available,
    /// See [`crate::manager::Manager::update`].
    pub once: Option<UpdateType>,
    /// The app's own installer was started. It's never run again without asking.
    #[serde(default)]
    pub installing: bool,
}

/// A sample of a list too long to show whole.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Files {
    pub count: usize,
    pub first: Vec<String>,
}

impl Files {
    pub fn of<'a>(files: impl IntoIterator<Item = &'a String>) -> Self {
        const SHOWN: usize = 200;
        let mut all = Self::default();
        for file in files {
            all.count += 1;
            if all.first.len() < SHOWN {
                all.first.push(file.clone());
            }
        }
        all
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub update_type: UpdateType,
    pub installed: Files,
    pub replaced: usize,
    pub removed: Files,
    /// Kept although they aren't part of the new version. Only dotfiles in a Clean update.
    pub unknown: Files,
    pub links: Vec<String>,
    pub protected: Vec<String>,
    /// Folders that aren't protected and may hold the user's data.
    pub worth_protecting: Vec<String>,
    pub backup_size: u64,
    pub running: bool,
    /// GitHub publishes a checksum for this file, and it matched.
    pub checksum: bool,
    /// Set when an installer does the work. Every list of files is empty then: only the installer knows them.
    pub installer: Option<InstallerReview>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerReview {
    /// Otherwise it opens a window of its own.
    pub silent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Waiting,
    Downloading,
    /// Downloading only what an earlier try left out.
    Resuming,
    Unpacking,
    Closing,
    Replacing,
    PostUpdate,
    /// The app's own installer is running.
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Status {
    Current,
    Update,
    Working {
        step: Step,
        done: u64,
        total: u64,
        restoring: bool,
    },
    Review {
        review: Box<Review>,
    },
    /// Asked to close, and still open.
    Blocked {
        restoring: bool,
    },
    Failed {
        message: String,
        detail: String,
        restoring: bool,
        /// It was cut short, rather than refused or impossible.
        interrupted: bool,
    },
    Done {
        from: String,
        to: String,
        restored: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    pub post_update: Option<CommandSettings>,
    pub command_approved: bool,
    pub id: String,
    #[serde(flatten)]
    pub draft: Draft,
    pub icon: IconChoice,
    pub latest: Option<String>,
    /// When GitHub got it, like `2026-12-28T18:00:00Z`.
    pub released_at: Option<String>,
    /// Seconds since 1970. `None` when it never was while the history was kept.
    pub updated_at: Option<u64>,
    pub download_size: Option<u64>,
    pub kind: Option<Kind>,
    /// The latest version is newer than the installed one, skipped or not.
    pub has_update: bool,
    pub skipped: bool,
    /// The version that can be brought back.
    pub restorable: Option<String>,
    pub status: Status,
    /// Why the last check of this app failed.
    pub check_problem: Option<String>,
}

/// An install that isn't finished, and what to take away again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnfinishedInstall {
    pub folder: PathBuf,
    /// Folders made for it, outermost first.
    pub made: Vec<PathBuf>,
}

/// How far an install is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallView {
    pub name: String,
    pub step: Step,
    pub done: u64,
    pub total: u64,
    /// The user has to pick one before it goes on. Empty otherwise.
    pub programs: Vec<FoundProgram>,
}

impl InstallView {
    pub fn new(name: &str) -> Self {
        Self { name: name.trim().to_owned(), step: Step::Waiting, done: 0, total: 0, programs: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub id: String,
    /// A shortcut that was asked for couldn't be made.
    pub missed_shortcuts: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub suggestions: Vec<String>,
    pub apps: Vec<AppView>,
    pub installing: Option<InstallView>,
    pub settings: Settings,
    pub checking: bool,
    /// Seconds since 1970.
    pub checked_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    pub tag: String,
    pub date: Option<String>,
    pub body: String,
}

/// What a GitHub page offers, for adding an app.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub repository: String,
    pub name: String,
    pub tag: String,
    /// Most likely first.
    pub files: Vec<DetectedFile>,
    /// Newest first, to pick the installed one from.
    pub tags: Vec<String>,
    /// Only pre-releases have been published so far.
    pub pre_release: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedFile {
    pub name: String,
    pub size: u64,
    pub pattern: String,
    /// `None` when it can't be used.
    pub kind: Option<Kind>,
}

/// What a pattern finds in one release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatternMatch {
    pub matching: Vec<String>,
    pub picked: Option<String>,
}

/// What a folder holds, for adding an app.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspected {
    /// Most likely first.
    pub programs: Vec<FoundProgram>,
    pub folders: Vec<String>,
    pub worth_protecting: Vec<String>,
    /// Only installers can update an app in a folder that isn't.
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundProgram {
    pub path: String,
    pub version: Option<String>,
}
