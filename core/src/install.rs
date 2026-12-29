//! Installing an app that isn't on this PC yet.
//!
//! It only ever goes into a new or an empty folder. What was started is noted in the library first, so a failed,
//! cancelled or interrupted install is taken away again, at the latest when Karakuri starts next.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use update_engine::paths::{Protected, join};
use update_engine::plan::{self, UpdateType};
use update_engine::release::{self, Kind};
use update_engine::workspace::Workspace;
use update_engine::{EngineError, apply};

use crate::folder;
use crate::manager::{Control, Event, Manager, explain, lock, pause};
use crate::model::{Available, Draft, FoundProgram, InstallView, Installed, Shortcuts, Step, UnfinishedInstall};
use crate::program;
use crate::shortcut::{self, Place};

const IS_INSTALLER: &str = "This app comes with its own installer. Run that first, then add the app here.";

/// The install being worked on.
#[derive(Debug)]
pub(crate) struct Installing {
    pub view: InstallView,
    pub control: Arc<Control>,
    pub chosen: Option<String>,
}

enum Stop {
    Engine(EngineError),
    Said(String),
}

impl From<EngineError> for Stop {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<String> for Stop {
    fn from(message: String) -> Self {
        Self::Said(message)
    }
}

impl Manager {
    /// Downloads an app, puts it in `draft.folder` and adds it to the library. `None` when it was cancelled.
    pub fn install_app(&self, draft: Draft, shortcuts: Shortcuts) -> Result<Option<Installed>, String> {
        let repository = release::parse_repository(&draft.repository).ok_or("This isn't a GitHub page.")?;
        let releases = self.releases(&repository);
        let (release, asset) = release::newest(&releases, draft.wanted(), draft.pre_releases)
            .ok_or("No file on GitHub matches this pattern, so there would be nothing to download.")?;
        if release::kind(asset) == Some(Kind::Installer) {
            return Err(IS_INSTALLER.into());
        }
        let latest = Available { tag: release.tag.clone(), asset: asset.clone() };
        let target = PathBuf::from(draft.folder.trim());
        self.neighbor.check(&target, None)?;
        let made = folder::missing_parts(&target)?;

        let control = Arc::new(Control::default());
        {
            let mut live = lock(&self.live);
            if live.installing.is_some() {
                return Err("Another app is being installed. Wait for it to finish.".into());
            }
            let view = InstallView::new(&draft.name);
            live.installing = Some(Installing { view, control: Arc::clone(&control), chosen: None });
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.undo_install()?;
            let unfinished = UnfinishedInstall { folder: target.clone(), made: made.clone() };
            self.edit(|library| library.installing = Some(unfinished))?;
            self.run_install(&draft, &latest, &control)
        }))
        .unwrap_or_else(|_| Err(Stop::Said("Something went wrong in Karakuri. Try again.".into())));
        let undone = if result.is_err() { self.undo_install() } else { Ok(()) };
        self.end_change(&control);
        lock(&self.live).installing = None;
        (self.tell)(Event::Changed);

        let (id, draft) = match result {
            Ok(added) => added,
            Err(Stop::Engine(EngineError::Cancelled)) => return undone.map(|()| None),
            Err(Stop::Engine(error)) => return Err(explain(&error, &draft.name).replace("replaced", "installed")),
            Err(Stop::Said(message)) => return Err(message),
        };
        let program = join(Path::new(&draft.folder), &draft.program);
        let wanted = [(shortcuts.start_menu, Place::StartMenu), (shortcuts.desktop, Place::Desktop)];
        let missed_shortcuts = wanted
            .into_iter()
            .filter(|(is_wanted, _)| *is_wanted)
            .any(|(_, place)| shortcut::create(place, &draft.name, &program).is_err());
        (self.tell)(Event::Installed { id: id.clone(), name: draft.name });
        Ok(Some(Installed { id, missed_shortcuts }))
    }

    fn run_install(&self, draft: &Draft, latest: &Available, control: &Control) -> Result<(String, Draft), Stop> {
        let target = Path::new(draft.folder.trim());
        fs::create_dir_all(target).map_err(|error| format!("Windows couldn't create this folder: {error}"))?;
        folder::check(target)?;
        if !folder::is_writable(target) {
            return Err(Stop::Said("Windows doesn't allow changes in this folder. Choose another one.".into()));
        }
        self.check_overlap(target, None)?;
        let turn = self.take_turn(control)?;
        let workspace = Workspace::new(target);
        let lock_file = workspace.lock()?;
        let own_name = target.file_name().unwrap_or_default().to_string_lossy();
        let show = |step| -> Box<dyn FnMut(u64, u64) + '_> {
            Box::new(self.steps(move |done, total| self.show_install(step, done, total)))
        };
        let staged = self.stage(latest, &format!("{own_name}.exe"), &workspace, &lock_file, control, &show)?;
        drop(turn);
        let program = match staged.kind {
            Kind::Program => staged.files[0].clone(),
            Kind::Archive => self.choose_program(draft, &staged.files, &workspace.staging(), control)?,
            Kind::Installer => return Err(Stop::Said(IS_INSTALLER.into())),
        };

        let turn = self.take_turn(control)?;
        self.begin_change(control)?;
        let mut progress = show(Step::Replacing);
        let nothing = Protected::default();
        let plan = plan::make(target, &staged.files, Some(&[]), &nothing, UpdateType::Merge, true)?;
        if plan.displaced().next().is_some() || !plan.unknown.is_empty() || !plan.links.is_empty() {
            return Err(Stop::Said(
                "Something else was put in this folder in the meantime. Choose another one.".into(),
            ));
        }
        apply::install(&workspace, &lock_file, &plan, &nothing, &latest.tag, &latest.tag, &mut |done, total| {
            progress(done as u64, total as u64)
        })?;
        drop(turn);
        let draft = Draft { program, installed: latest.tag.clone(), protected: Vec::new(), ..draft.clone() };
        Ok(self.insert(draft)?)
    }

    /// The app's program. The user is only asked when several look equally likely.
    fn choose_program(
        &self,
        draft: &Draft,
        files: &[String],
        staging: &Path,
        control: &Control,
    ) -> Result<String, Stop> {
        let mut programs: Vec<(i32, u64, &String)> = files
            .iter()
            .filter(|file| file.to_lowercase().ends_with(".exe"))
            .map(|file| {
                let (score, size) = folder::likelihood(staging, file, &draft.name);
                (score, size, file)
            })
            .collect();
        programs.sort_by_key(|(score, size, _)| std::cmp::Reverse((*score, *size)));
        match programs.as_slice() {
            [] => return Err(Stop::Said("There is no program in this download. Choose another file.".into())),
            [(_, _, only)] => return Ok((*only).clone()),
            [first, second, ..] if first.0 > second.0 => return Ok(first.2.clone()),
            _ => {}
        }
        let found =
            |file: &String| FoundProgram { path: file.clone(), version: program::version(&join(staging, file)) };
        let found: Vec<FoundProgram> = programs.into_iter().take(30).map(|(_, _, file)| found(file)).collect();
        if let Some(installing) = &mut lock(&self.live).installing {
            installing.view.programs = found;
        }
        (self.tell)(Event::Changed);
        loop {
            pause(control)?;
            if let Some(installing) = &mut lock(&self.live).installing
                && let Some(chosen) = installing.chosen.take()
                && installing.view.programs.iter().any(|program| program.path == chosen)
            {
                installing.view.programs.clear();
                return Ok(chosen);
            }
        }
    }

    fn show_install(&self, step: Step, done: u64, total: u64) {
        if let Some(installing) = &mut lock(&self.live).installing {
            installing.view = InstallView { step, done, total, ..installing.view.clone() };
        }
        (self.tell)(Event::Changed);
    }

    pub fn pick_program(&self, path: String) {
        if let Some(installing) = &mut lock(&self.live).installing {
            installing.chosen = Some(path);
        }
    }

    /// Stops an install that isn't putting files in place yet.
    pub fn cancel_install(&self) {
        if let Some(installing) = &lock(&self.live).installing {
            installing.control.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Takes away what an install that didn't finish left behind. Only what it made itself.
    pub(crate) fn undo_install(&self) -> Result<(), String> {
        let Some(UnfinishedInstall { folder, made }) = lock(&self.library).installing.clone() else {
            return Ok(());
        };
        self.neighbor.check(&folder, None)?;
        let workspace = Workspace::new(&folder);
        if workspace.exists() {
            let undone = workspace.lock().and_then(|lock_file| {
                apply::recover(&workspace, &lock_file)?;
                apply::discard_install(&workspace, &lock_file)
            });
            undone.map_err(|error| {
                format!("Some files are left in {}. {}", folder.display(), explain(&error, "the app"))
            })?;
            let _ = fs::remove_dir_all(workspace.root());
        }
        // Refused by Windows for a folder that holds something by now.
        for folder in made.iter().rev() {
            let _ = fs::remove_dir(folder);
        }
        self.edit(|library| library.installing = None)
    }
}
