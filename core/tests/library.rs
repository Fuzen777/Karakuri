//! The library and its updates, with releases made up on the spot and throwaway folders.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tempfile::TempDir;
use update_engine::download::Checked;
use update_engine::executable::Maker;
use update_engine::plan::UpdateType;
use update_engine::release::{Asset, Fetched, Page, Release};
use update_engine::{EngineError, Result as EngineResult};
use updater_core::history::Outcome;
use updater_core::manager::{Event, Manager};
use updater_core::model::{Draft, IconChoice, Review, Shortcuts, Status, Step};
use updater_core::neighbor::Neighbor;
use updater_core::post_update::CommandSettings;
use updater_core::source::Source;
use updater_core::store::Store;
use zip::write::SimpleFileOptions;

type Published = Arc<Mutex<Vec<(Release, Vec<u8>)>>>;

type Install = Box<dyn FnMut(&Path, Option<Maker>) -> EngineResult<()> + Send>;

#[derive(Clone, Default)]
struct Fake {
    published: Published,
    offline: Arc<AtomicBool>,
    downloads: Arc<Mutex<u32>>,
    /// How the next download ends, when not well.
    trouble: Arc<Mutex<Option<EngineError>>>,
    /// Whether each download was one Karakuri went on with by itself.
    resumed: Arc<Mutex<Vec<bool>>>,
    /// Stands for what an installer does.
    installs: Arc<Mutex<Option<Install>>>,
}

impl Source for Fake {
    fn fetch(&self, _: &str, etag: Option<&str>) -> EngineResult<Fetched> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(EngineError::Network("offline".into()));
        }
        let published = self.published.lock().unwrap();
        let current = published.len().to_string();
        if etag == Some(&current) {
            return Ok(Fetched::NotModified);
        }
        Ok(Fetched::Releases {
            releases: published.iter().map(|(release, _)| release.clone()).collect(),
            etag: Some(current),
        })
    }

    fn search(&self, name: &str) -> EngineResult<Vec<Page>> {
        Ok(vec![Page { repository: format!("maker/{name}"), about: None, stars: 1 }])
    }

    fn download(
        &self,
        asset: &Asset,
        target: &Path,
        resuming: bool,
        _: &AtomicBool,
        _: &mut dyn FnMut(u64, u64),
    ) -> EngineResult<Checked> {
        self.resumed.lock().unwrap().push(resuming);
        if let Some(trouble) = self.trouble.lock().unwrap().take() {
            return Err(trouble);
        }
        *self.downloads.lock().unwrap() += 1;
        let published = self.published.lock().unwrap();
        let (_, bytes) = published.iter().find(|(release, _)| release.assets[0].name == asset.name).unwrap();
        fs::write(target, bytes).unwrap();
        Ok(Checked::Checksum)
    }

    fn run_installer(&self, file: &Path, maker: Option<Maker>) -> EngineResult<()> {
        self.installs.lock().unwrap().as_mut().unwrap()(file, maker)
    }
}

impl Fake {
    fn publish(&self, tag: &str, files: &[(&str, &str)]) {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut bytes);
        for (name, text) in files {
            zip.start_file(format!("App {tag}/{name}"), SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        self.publish_file(tag, "zip", bytes.into_inner());
    }

    fn publish_file(&self, tag: &str, extension: &str, bytes: Vec<u8>) {
        let digest: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        let asset = Asset {
            name: format!("App-{}-win.{extension}", tag.trim_start_matches('v')),
            size: bytes.len() as u64,
            url: String::new(),
            digest: Some(format!("sha256:{digest}")),
        };
        let body = Some(format!("Notes of {tag}"));
        let release =
            Release { tag: tag.into(), draft: false, prerelease: false, published_at: None, body, assets: vec![asset] };
        self.published.lock().unwrap().insert(0, (release, bytes));
    }
}

struct World {
    temp: TempDir,
    fake: Fake,
    events: Arc<Mutex<Vec<Event>>>,
    manager: Arc<Manager>,
}

const FILES: &[(&str, &str)] = &[("app.exe", "app 2"), ("lib/core.dll", "core 2")];

impl World {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("App");
        for (path, text) in [
            ("app.exe", "app 1"),
            ("lib/core.dll", "core 1"),
            ("lib/old.dll", "old"),
            ("db/data.db", "mine"),
            ("notes.txt", "mine"),
        ] {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let fake = Fake::default();
        fake.publish("v1", FILES);
        fake.publish("v2", FILES);
        let events = Arc::default();
        let manager = open(&temp, &fake, &events);
        Self { temp, fake, events, manager }
    }

    fn folder(&self) -> PathBuf {
        self.temp.path().join("App")
    }

    fn draft(&self) -> Draft {
        Draft {
            name: "App".into(),
            repository: "https://github.com/someone/app".into(),
            pattern: "App-*-win.zip".into(),
            avoid: vec![],
            folder: self.folder().display().to_string(),
            program: "app.exe".into(),
            protected: vec!["db".into()],
            update_type: None,
            reopen: true,
            pre_releases: false,
            installed: "v1".into(),
        }
    }

    fn draft_for(&self, folder: &Path) -> Draft {
        Draft { folder: folder.display().to_string(), ..self.draft() }
    }

    fn tracked(&self) -> String {
        let id = self.manager.add(self.draft()).unwrap();
        self.manager.check();
        id
    }

    fn status(&self) -> Status {
        self.manager.snapshot().apps[0].status.clone()
    }

    fn wait_for(&self, what: &str, wanted: impl Fn(&Status) -> bool) -> Status {
        let started = Instant::now();
        loop {
            let status = self.status();
            if wanted(&status) {
                return status;
            }
            assert!(started.elapsed() < Duration::from_secs(15), "never {what}: {status:?}");
            sleep(Duration::from_millis(20));
        }
    }

    fn review(&self) -> Review {
        match self.wait_for("reviewed", |status| matches!(status, Status::Review { .. })) {
            Status::Review { review } => *review,
            _ => unreachable!(),
        }
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.folder().join(path)).unwrap_or_default()
    }
}

fn open(temp: &TempDir, fake: &Fake, events: &Arc<Mutex<Vec<Event>>>) -> Arc<Manager> {
    let data = temp.path().join("data");
    open_as(Neighbor::Daily { list: temp.path().join("tracked.json"), data: data.clone() }, &data, fake, events)
}

fn open_as(neighbor: Neighbor, data: &Path, fake: &Fake, events: &Arc<Mutex<Vec<Event>>>) -> Arc<Manager> {
    let events = Arc::clone(events);
    let store = Store::new(data).unwrap();
    let tell = move |event| {
        if event != Event::Changed {
            events.lock().unwrap().push(event);
        }
    };
    Manager::new(store, Box::new(fake.clone()), neighbor, Box::new(tell)).unwrap()
}

fn is_done(status: &Status) -> bool {
    matches!(status, Status::Done { .. })
}

fn test_command() -> CommandSettings {
    CommandSettings {
        executable: std::env::current_exe().unwrap().display().to_string(),
        arguments: vec!["--exact".into(), "command_fixture".into(), "--nocapture".into()],
        directory: None,
        timeout_seconds: 60,
    }
}

// Invoked as a child of the tests below, in a disposable working directory.
#[test]
fn command_fixture() {
    let Ok(mode) = fs::read_to_string("command-fixture.txt") else { return };
    match mode.as_str() {
        "wait" => sleep(Duration::from_secs(30)),
        "fail" => {
            print!("{}stdout end", "a".repeat(9000));
            eprint!("{}stderr end", "b".repeat(9000));
            std::process::exit(7);
        }
        _ => panic!("unexpected fixture"),
    }
}

#[test]
fn command_approval_is_specific_and_updates_keep_the_result_even_on_failure() {
    let world = World::new();
    let id = world.tracked();
    let manager = &world.manager;
    let edit = |command, approve| {
        manager.edit_app(&id, world.draft(), Some(command), |prompt| {
            assert!(prompt.contains("Windows permissions"));
            approve
        })
    };
    let mut command = test_command();
    assert!(edit(command.clone(), false).is_err());
    assert!(manager.snapshot().apps[0].post_update.is_none());
    command.directory = Some(world.temp.path().display().to_string());
    fs::write(world.temp.path().join("command-fixture.txt"), "fail").unwrap();
    edit(command.clone(), true).unwrap();
    assert!(open(&world.temp, &world.fake, &world.events).snapshot().apps[0].command_approved);
    edit(command.clone(), false).unwrap();
    command.arguments.push("changed".into());
    assert!(edit(command.clone(), false).is_err());
    command.timeout_seconds = 301;
    assert!(edit(command, true).is_err());
    manager.update(&id, None).unwrap();
    world.review();
    manager.confirm(&id);
    world.wait_for("updated", is_done);
    assert_eq!(manager.snapshot().apps[0].draft.installed, "v2");
    let history = manager.history();
    assert_eq!(history.len(), 1);
    let result = history[0].command.as_ref().unwrap();
    assert_eq!(result.exit_code, Some(7), "{result:?}");
    assert!(result.stdout_truncated && result.stderr_truncated);
    assert_eq!((result.stdout.len(), result.stderr.len()), (4096, 4096));
    assert!(result.stdout.ends_with("stdout end") && result.stderr.ends_with("stderr end"));
    assert!(world.events.lock().unwrap().iter().any(|event| matches!(event, Event::CommandWarning { .. })));
    manager.restore(&id).unwrap();
    world.wait_for("restored", |status| matches!(status, Status::Done { restored: true, .. }));
    assert!(manager.history()[0].command.is_none());
}

#[test]
fn command_timeout_ends_only_the_test_command_and_releases_the_change_guard() {
    let world = World::new();
    let id = world.tracked();
    let command = CommandSettings { timeout_seconds: 1, ..test_command() };
    world.manager.edit_app(&id, world.draft(), Some(command), |_| true).unwrap();
    world.fake.publish("v3", &[("app.exe", "app 3"), ("command-fixture.txt", "wait")]);
    world.manager.check();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("command", |status| matches!(status, Status::Working { step: Step::PostUpdate, .. }));
    assert!(world.manager.is_replacing());
    world.wait_for("timeout", is_done);
    assert!(!world.manager.is_replacing());
    let history = world.manager.history();
    assert!(history[0].command.as_ref().unwrap().problem.as_ref().unwrap().contains("timed out"));
}

#[test]
fn interrupted_command_is_recorded_once_and_changed_settings_lose_approval() {
    let world = World::new();
    let id = world.tracked();
    world.manager.edit_app(&id, world.draft(), Some(test_command()), |_| true).unwrap();
    let store = Store::new(world.temp.path().join("data")).unwrap();
    let mut library = store.library().unwrap();
    let profile = &mut library.apps[0];
    profile.command_started = Some(updater_core::post_update::Started { from: "v0".into(), history_length: 0 });
    profile.post_update.as_mut().unwrap().settings.arguments.push("unapproved".into());
    store.save_library(&library).unwrap();
    let manager = open(&world.temp, &world.fake, &world.events);
    assert!(!manager.snapshot().apps[0].command_approved);
    manager.recover_all();
    manager.resume_all();
    manager.recover_all();
    assert_eq!(manager.history().len(), 1);
    assert!(manager.history()[0].command.as_ref().unwrap().problem.as_ref().unwrap().contains("won't run again"));
    assert!(!manager.is_working());
}

#[test]
fn the_first_update_is_reviewed_and_the_next_takes_one_click() {
    let world = World::new();
    let id = world.tracked();
    assert_eq!(world.status(), Status::Update);
    world.manager.update(&id, None).unwrap();
    let review = world.review();
    assert_eq!(review.removed.first, ["lib/old.dll"]);
    assert_eq!(review.unknown.first, ["notes.txt"]);
    assert_eq!((review.installed.count, review.replaced), (2, 2));
    assert_eq!(world.read("app.exe"), "app 1", "nothing moves before the user agrees");

    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    assert_eq!((world.read("app.exe").as_str(), world.read("db/data.db").as_str()), ("app 2", "mine"));
    assert!(!world.folder().join("lib/old.dll").exists());

    world.fake.publish("v3", &[("app.exe", "app 3")]);
    world.manager.check();
    world.manager.cancel(&id);
    world.manager.update(&id, None).unwrap();
    world.wait_for("updated again", |status| matches!(status, Status::Done { to, .. } if to == "v3"));
    assert_eq!(world.read("app.exe"), "app 3");
    assert!(!world.folder().join("lib/core.dll").exists(), "dropped by the new version");

    // Kept across a restart.
    let again = open(&world.temp, &world.fake, &world.events).snapshot();
    assert_eq!(again.apps[0].draft.installed, "v3");
    assert_eq!(again.apps[0].restorable.as_deref(), Some("v2"));
}

#[test]
fn protecting_a_folder_during_the_review_changes_the_plan() {
    let world = World::new();
    let id =
        world.manager.add(Draft { protected: vec![], update_type: Some(UpdateType::Clean), ..world.draft() }).unwrap();
    world.manager.check();
    world.manager.update(&id, None).unwrap();
    let review = world.review();
    assert_eq!(review.worth_protecting, ["db"]);
    assert!(review.removed.first.contains(&"db/data.db".to_owned()));

    world.manager.protect(&id, "db").unwrap();
    world
        .wait_for("reviewed again", |status| matches!(status, Status::Review { review } if review.protected == ["db"]));
    assert!(!world.review().removed.first.contains(&"db/data.db".to_owned()));
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    assert_eq!((world.read("db/data.db").as_str(), world.read("notes.txt").as_str()), ("mine", ""));
}

#[test]
fn restoring_goes_back_and_stops_offering_that_version() {
    let world = World::new();
    let id = world.tracked();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    world.manager.restore(&id).unwrap();
    world.wait_for("restored", |status| matches!(status, Status::Done { restored: true, .. }));
    assert_eq!((world.read("app.exe").as_str(), world.read("lib/old.dll").as_str()), ("app 1", "old"));
    world.manager.cancel(&id);
    assert_eq!(world.status(), Status::Current);
    assert!(world.manager.snapshot().apps[0].skipped && world.manager.snapshot().apps[0].has_update);
    world.manager.skip(&id, false).unwrap();
    assert_eq!(world.status(), Status::Update);
}

#[test]
fn a_cancelled_review_changes_nothing_and_keeps_the_download() {
    let world = World::new();
    let id = world.tracked();
    for _ in 0..2 {
        world.manager.update(&id, None).unwrap();
        world.review();
        world.manager.cancel(&id);
        world.wait_for("cancelled", |status| *status == Status::Update);
    }
    assert_eq!(*world.fake.downloads.lock().unwrap(), 1);
    assert_eq!((world.read("app.exe").as_str(), world.read("lib/old.dll").as_str()), ("app 1", "old"));
    assert!(!world.folder().join(".karakuri/new").exists());
}

#[test]
fn a_release_without_the_program_is_refused() {
    let world = World::new();
    world.fake.publish("v4", &[("something-else.exe", "x"), ("readme.txt", "x")]);
    let id = world.tracked();
    world.manager.update(&id, None).unwrap();
    let status = world.wait_for("refused", |status| matches!(status, Status::Failed { .. }));
    assert!(matches!(status, Status::Failed { message, .. } if message.contains("app.exe")));
    assert_eq!(world.read("app.exe"), "app 1");
}

#[test]
fn an_app_that_stays_open_is_never_forced_nor_changed() {
    let world = World::new();
    let program = world.folder().join("app.exe");
    fs::copy(r"C:\Windows\System32\ping.exe", &program).unwrap();
    let id = world.tracked();
    let mut child = std::process::Command::new(&program)
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    world.manager.update(&id, None).unwrap();
    assert!(world.review().running);
    world.manager.confirm(&id);
    world.wait_for("closing", |status| matches!(status, Status::Working { step: Step::Closing, .. }));
    sleep(Duration::from_millis(400));
    assert!(child.try_wait().unwrap().is_none(), "still open");
    assert_eq!(world.read("lib/core.dll"), "core 1");
    world.manager.cancel(&id);
    world.wait_for("cancelled", |status| *status == Status::Update);
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn copied_links_are_opt_in_local_and_only_pending_until_tracked_or_dismissed() {
    let world = World::new();
    let manager = &world.manager;
    let copy = |text| manager.suggest_copied_links(text).unwrap();
    let watch = |enabled| {
        let mut settings = manager.settings();
        settings.watch_clipboard = enabled;
        manager.set_settings(settings).unwrap();
    };
    copy("https://github.com/someone/app");
    watch(true);
    for text in [
        "owner/name",
        "github.com/owner/name",
        "try https://github.com/a/b",
        "https://github.com.evil/a/b",
        "https://github.com/orgs/name",
        "https://github.com/a/b https://other.example/x",
    ] {
        copy(text);
    }
    assert!(manager.snapshot().suggestions.is_empty());
    copy("https://github.com/Someone/App/releases/tag/v1?secret=hidden#notes\nHTTP://WWW.GITHUB.COM/tool/Other.git");
    copy("https://github.com/someone/app");
    assert_eq!(manager.snapshot().suggestions, ["Someone/App", "tool/Other"]);
    let saved = fs::read_to_string(world.temp.path().join("data/library.json")).unwrap();
    assert!(!saved.contains("hidden"));
    manager.dismiss_suggestions(&["tool/Other".into()]).unwrap();
    copy("https://github.com/tool/Other");
    manager.add(world.draft()).unwrap();
    copy("https://github.com/SOMEONE/APP");
    watch(false);
    copy("https://github.com/another/app");
    assert_eq!(open(&world.temp, &world.fake, &world.events).snapshot().suggestions, ["tool/Other"]);
    manager.dismiss_suggestions(&["tool/Other".into()]).unwrap();
    assert!(manager.snapshot().suggestions.is_empty());
}

#[test]
fn only_apps_nobody_looks_after_are_found() {
    let world = World::new();
    let app = |name: &str| {
        let folder = world.temp.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{name}.exe")), format!("https://github.com/me/{name}")).unwrap();
        folder
    };
    let (mine, _) = (app("Lamp"), app("Boat"));
    let root = world.temp.path().display().to_string();
    let names = |manager: &Manager| -> Vec<String> {
        manager.find_apps(&root).unwrap().into_iter().map(|found| found.name).collect()
    };
    assert_eq!(names(&world.manager), ["Boat", "Lamp", "App"]);
    world.manager.add(Draft { program: "Lamp.exe".into(), ..world.draft_for(&mine) }).unwrap();
    assert_eq!(names(&world.manager), ["Boat", "App"]);
    let neighbor = Neighbor::Dev { list: world.temp.path().join("tracked.json") };
    let dev = open_as(neighbor, &world.temp.path().join("dev"), &world.fake, &Arc::default());
    assert_eq!(names(&dev), ["Boat", "App"]);
    let file = mine.join("Lamp.exe");
    assert!(world.manager.find_program(&file.to_string_lossy()).is_err());
    assert!(dev.find_program(&file.to_string_lossy()).is_err());
    assert_eq!(dev.search("Boat").unwrap()[0].repository, "maker/Boat");
}

#[test]
fn a_single_program_leaves_its_folder_alone_and_lets_its_neighbors_run() {
    let world = World::new();
    let neighbor = world.folder().join("neighbor.exe");
    fs::copy(r"C:\Windows\System32\ping.exe", &neighbor).unwrap();
    world.fake.publish_file("v3", "exe", b"MZ app 3".to_vec());
    let draft = Draft { pattern: "App-*-win.exe".into(), update_type: Some(UpdateType::Clean), ..world.draft() };
    let id = world.manager.add(draft.clone()).unwrap();
    world.manager.edit_app(&id, draft, Some(test_command()), |_| true).unwrap();
    world.manager.check();
    let mut child = std::process::Command::new(&neighbor)
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    world.manager.update(&id, None).unwrap();
    let review = world.review();
    assert_eq!((review.replaced, review.removed.count, review.running), (1, 0, false));
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    assert_eq!((world.read("app.exe").as_str(), world.read("lib/old.dll").as_str()), ("MZ app 3", "old"));
    assert_eq!(world.manager.history()[0].command.as_ref().unwrap().exit_code, Some(0));
    world.manager.restore(&id).unwrap();
    world.wait_for("restored", |status| matches!(status, Status::Done { restored: true, .. }));
    assert_eq!(world.read("app.exe"), "app 1");
    assert!(child.try_wait().unwrap().is_none(), "the neighbor was never asked to close");
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn an_installer_is_reviewed_run_and_checked() {
    let world = World::new();
    world.fake.publish_file("v3", "msi", b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 v3".to_vec());
    let draft = Draft { pattern: "App-*-win.msi".into(), ..world.draft() };
    let id = world.manager.add(draft.clone()).unwrap();
    world.manager.edit_app(&id, draft, Some(test_command()), |_| true).unwrap();
    world.manager.check();
    // One that ends well without doing anything, then one that's stopped, then one that works.
    *world.fake.installs.lock().unwrap() = Some(Box::new(|_, _| Err(EngineError::InstallerFailed(5))));
    world.manager.update(&id, None).unwrap();
    assert!(world.review().installer.is_some_and(|installer| installer.silent));
    world.manager.confirm(&id);
    let status = world.wait_for("failed", |status| matches!(status, Status::Failed { .. }));
    assert!(matches!(status, Status::Failed { message, .. } if message.contains("code 5")));

    *world.fake.installs.lock().unwrap() = Some(Box::new(|_, _| Ok(())));
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    let status = world.wait_for("found unchanged", |status| matches!(status, Status::Failed { .. }));
    assert!(matches!(status, Status::Failed { message, .. } if message.contains("still the same")));
    assert_eq!(world.manager.snapshot().apps[0].draft.installed, "v1");

    let program = world.folder().join("app.exe");
    *world.fake.installs.lock().unwrap() = Some(Box::new(move |file, maker| {
        assert!(file.ends_with("setup.msi") && file.is_file() && maker == Some(Maker::Msi));
        fs::write(&program, "installed 3").unwrap();
        Ok(())
    }));
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("installed", is_done);
    let app = world.manager.snapshot().apps[0].clone();
    assert!(world.manager.history()[0].command.is_none());
    assert_eq!((app.draft.installed.as_str(), app.restorable), ("v3", None));
    assert_eq!(*world.fake.downloads.lock().unwrap(), 1, "the download is kept between tries");
    assert!(!world.folder().join(".karakuri").exists() && !world.temp.path().join("data/installers/1").exists());
    assert_eq!(world.read("lib/old.dll"), "old");
}

#[test]
fn karakuri_waits_for_a_running_change_before_it_replaces_itself() {
    let world = World::new();
    world.fake.publish_file("v3", "msi", b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 v3".to_vec());
    let id = world.manager.add(Draft { pattern: "App-*-win.msi".into(), ..world.draft() }).unwrap();
    world.manager.check();
    let (program, ends) = (world.folder().join("app.exe"), Arc::new(AtomicBool::new(false)));
    let ending = Arc::clone(&ends);
    *world.fake.installs.lock().unwrap() = Some(Box::new(move |_, _| {
        while !ending.load(Ordering::Relaxed) {
            sleep(Duration::from_millis(10));
        }
        fs::write(&program, "installed 3").unwrap();
        Ok(())
    }));
    assert!(!world.manager.is_working());
    world.manager.update(&id, None).unwrap();
    world.review();
    assert!(world.manager.is_working(), "even while it waits for the user");
    world.manager.confirm(&id);
    world.wait_for("installing", |status| matches!(status, Status::Working { step: Step::Installing, .. }));

    let manager = Arc::clone(&world.manager);
    let holding = std::thread::spawn(move || manager.hold_still());
    sleep(Duration::from_millis(400));
    assert!(!holding.is_finished());
    ends.store(true, Ordering::Relaxed);
    holding.join().unwrap();
    assert_eq!(world.read("app.exe"), "installed 3");
    assert_eq!(world.manager.history().len(), 1, "its outcome is written down first");
    assert!(is_done(&world.status()));
}

#[test]
fn no_file_changes_while_karakuri_replaces_itself() {
    let world = World::new();
    let id = world.tracked();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.hold_still();
    world.manager.confirm(&id);
    sleep(Duration::from_millis(600));
    assert_eq!(world.read("app.exe"), "app 1");
    // Karakuri's own update failed, so it stays open.
    world.manager.let_go();
    world.wait_for("updated", is_done);
    assert_eq!(world.read("app.exe"), "app 2");
}

#[test]
fn a_program_that_turns_out_to_be_an_installer_is_run_as_one() {
    let world = World::new();
    world.fake.publish_file("v3", "exe", br#"MZ name="JR.Inno.Setup""#.to_vec());
    let id = world.manager.add(Draft { pattern: "App-*-win.exe".into(), ..world.draft() }).unwrap();
    world.manager.check();
    let program = world.folder().join("app.exe");
    *world.fake.installs.lock().unwrap() = Some(Box::new(move |file, maker| {
        assert!(file.ends_with("setup.exe") && maker == Some(Maker::Inno));
        fs::write(&program, "installed 3").unwrap();
        Ok(())
    }));
    world.manager.update(&id, None).unwrap();
    assert!(world.review().installer.is_some());
    world.manager.confirm(&id);
    world.wait_for("installed", is_done);
}

#[test]
fn backups_from_before_the_new_name_can_be_restored() {
    let world = World::new();
    let id = world.manager.add(world.draft()).unwrap();
    world.manager.check();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    fs::rename(world.folder().join(".karakuri"), world.folder().join(".apps-updater")).unwrap();

    let manager = open(&world.temp, &world.fake, &world.events);
    assert_eq!(manager.snapshot().apps[0].restorable.as_deref(), Some("v1"));
    assert!(world.folder().join(".karakuri").is_dir() && !world.folder().join(".apps-updater").exists());
}

#[test]
fn an_update_finished_just_before_a_crash_is_noticed() {
    let world = World::new();
    let id = world.tracked();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    let library = world.temp.path().join("data/library.json");
    let saved = fs::read_to_string(&library).unwrap();
    assert!(saved.contains(r#""installed": "v2""#) && saved.contains(r#""pending": null"#));
    fs::write(
        &library,
        saved
            .replace(r#""installed": "v2""#, r#""installed": "v1""#)
            .replace(r#""pending": null"#, r#""pending": "v2""#),
    )
    .unwrap();
    let manager = open(&world.temp, &world.fake, &world.events);
    manager.recover_all();
    assert_eq!(manager.snapshot().apps[0].draft.installed, "v2");
    assert_eq!(manager.history().len(), 2, "the one that was noticed is written down too");
}

#[test]
fn each_version_is_announced_once() {
    let world = World::new();
    world.tracked();
    let found =
        || world.events.lock().unwrap().iter().filter(|event| matches!(event, Event::UpdatesFound { .. })).count();
    let before = found();
    world.manager.check();
    assert_eq!(found(), before);
    world.fake.publish("v3", FILES);
    world.manager.check();
    world.manager.check();
    assert_eq!(found(), before + 1);
}

#[test]
fn being_offline_is_said_and_forgets_nothing() {
    let world = World::new();
    world.tracked();
    world.fake.offline.store(true, Ordering::Relaxed);
    world.manager.check();
    let app = world.manager.snapshot().apps[0].clone();
    assert!(app.check_problem.is_some_and(|problem| problem.contains("connection")));
    assert_eq!((app.latest.as_deref(), app.status), (Some("v2"), Status::Update));
}

#[test]
fn notes_cover_every_version_in_between() {
    let world = World::new();
    world.fake.publish("v3", FILES);
    let id = world.tracked();
    let tags: Vec<String> = world.manager.notes(&id).unwrap().into_iter().map(|notes| notes.tag).collect();
    assert_eq!(tags, ["v3", "v2"]);
}

fn note_tags(manager: &Manager, id: &str) -> Vec<String> {
    manager.notes(id).unwrap().into_iter().map(|notes| notes.tag).collect()
}

#[test]
fn notes_of_an_added_app_survive_a_restart() {
    let world = World::new();
    world.manager.detect("someone/app").unwrap();
    let id = world.manager.add(Draft { installed: "v2".into(), ..world.draft() }).unwrap();
    // Not checked again yet.
    let restarted = open(&world.temp, &world.fake, &world.events);
    world.fake.offline.store(true, Ordering::Relaxed);
    assert_eq!(note_tags(&restarted, &id), ["v2"]);
}

#[test]
fn a_check_keeps_the_releases_of_an_app_being_added() {
    let world = World::new();
    world.tracked();
    world.manager.detect("someone/other").unwrap();
    world.manager.check();
    world.fake.offline.store(true, Ordering::Relaxed);
    let other = world.temp.path().join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("app.exe"), "app 2").unwrap();
    let draft = Draft { repository: "someone/other".into(), installed: "v2".into(), ..world.draft_for(&other) };
    let id = world.manager.add(draft).unwrap();
    assert_eq!(note_tags(&world.manager, &id), ["v2"]);
}

#[test]
fn missing_notes_are_asked_for_and_a_failure_is_said() {
    let world = World::new();
    let id = world.manager.add(Draft { installed: "v2".into(), ..world.draft() }).unwrap();
    world.fake.offline.store(true, Ordering::Relaxed);
    assert!(world.manager.notes(&id).unwrap_err().contains("connection"));
    world.fake.offline.store(false, Ordering::Relaxed);
    assert_eq!(note_tags(&world.manager, &id), ["v2"]);
    // Kept from then on.
    world.fake.offline.store(true, Ordering::Relaxed);
    assert_eq!(note_tags(&open(&world.temp, &world.fake, &world.events), &id), ["v2"]);
}

const NO_SHORTCUTS: Shortcuts = Shortcuts { start_menu: false, desktop: false };

impl World {
    /// For an app that goes into a folder of its own, two levels of which don't exist yet.
    fn new_app(&self) -> Draft {
        self.manager.detect("someone/app").unwrap();
        let folder = self.temp.path().join("New Apps").join("Fresh").display().to_string();
        Draft { folder, program: String::new(), installed: String::new(), protected: vec![], ..self.draft() }
    }

    /// Runs an install that is expected to stop, and checks that nothing is left of it.
    fn refused_install(&self, draft: Draft) -> String {
        let folder = PathBuf::from(&draft.folder);
        let message = self.manager.install_app(draft, NO_SHORTCUTS).unwrap_err();
        assert!(!folder.exists() && !folder.parent().unwrap().exists(), "{message}");
        assert!(self.manager.snapshot().apps.is_empty() && self.manager.snapshot().installing.is_none());
        message
    }
}

#[test]
fn installs_an_app_into_a_new_folder_and_updates_it_later() {
    let world = World::new();
    let draft = world.new_app();
    let folder = PathBuf::from(&draft.folder);
    let installed = world.manager.install_app(draft, NO_SHORTCUTS).unwrap().unwrap();
    let app = world.manager.snapshot().apps[0].clone();
    assert_eq!((app.id, app.status), (installed.id.clone(), Status::Current));
    assert_eq!((app.draft.program.as_str(), app.draft.installed.as_str(), app.restorable), ("app.exe", "v2", None));
    assert_eq!(fs::read_to_string(folder.join("lib/core.dll")).unwrap(), "core 2");

    world.fake.publish("v3", &[("app.exe", "app 3")]);
    world.manager.check();
    world.manager.update(&installed.id, None).unwrap();
    assert_eq!(world.review().removed.first, ["lib/core.dll"]);
    world.manager.confirm(&installed.id);
    world.wait_for("updated", is_done);
    assert_eq!(fs::read_to_string(folder.join("app.exe")).unwrap(), "app 3");
}

#[test]
fn a_single_program_is_named_after_its_folder() {
    let world = World::new();
    world.fake.publish_file("v3", "exe", b"MZ app 3".to_vec());
    let draft = Draft { pattern: "App-*-win.exe".into(), ..world.new_app() };
    world.manager.install_app(draft, NO_SHORTCUTS).unwrap().unwrap();
    assert_eq!(world.manager.snapshot().apps[0].draft.program, "Fresh.exe");
}

#[test]
fn an_install_that_fails_leaves_nothing_behind() {
    let world = World::new();
    world.fake.publish("v3", &[("readme.txt", "no program")]);
    assert!(world.refused_install(world.new_app()).contains("no program"));
    world.fake.publish_file("v4", "exe", br#"MZ name="Nullsoft.NSIS.exehead""#.to_vec());
    let draft = Draft { pattern: "App-*-win.exe".into(), ..world.new_app() };
    assert!(world.refused_install(draft).contains("installer"));
    let full = Draft { folder: world.folder().display().to_string(), ..world.new_app() };
    assert!(world.manager.install_app(full, NO_SHORTCUTS).unwrap_err().contains("isn't empty"));
    assert_eq!(world.read("app.exe"), "app 1");
}

#[test]
fn asks_which_program_only_when_several_look_likely() {
    let world = World::new();
    world.fake.publish("v3", &[("one.exe", "1"), ("two.exe", "2"), ("readme.txt", "x")]);
    for choice in [None, Some("two.exe")] {
        let draft = world.new_app();
        let folder = PathBuf::from(&draft.folder);
        let manager = Arc::clone(&world.manager);
        let install = std::thread::spawn(move || manager.install_app(draft, NO_SHORTCUTS));
        let started = Instant::now();
        while world.manager.snapshot().installing.is_none_or(|view| view.programs.len() != 2) {
            assert!(started.elapsed() < Duration::from_secs(15), "never asked");
            sleep(Duration::from_millis(20));
        }
        match choice {
            Some(program) => world.manager.pick_program(program.into()),
            None => world.manager.cancel_install(),
        }
        let installed = install.join().unwrap().unwrap();
        assert_eq!((installed.is_some(), folder.exists()), (choice.is_some(), choice.is_some()));
    }
    assert_eq!(world.manager.snapshot().apps[0].draft.program, "two.exe");
}

#[test]
fn an_interrupted_install_is_taken_away_at_the_next_start() {
    let world = World::new();
    let draft = world.new_app();
    let folder = PathBuf::from(&draft.folder);
    world.manager.install_app(draft, NO_SHORTCUTS).unwrap().unwrap();
    fs::write(folder.join("lib/mine.txt"), "made since").unwrap();
    // As if it had stopped right before the app was added to the library.
    let library = world.temp.path().join("data/library.json");
    let made = [folder.parent().unwrap(), folder.as_path()];
    let unfinished = serde_json::json!({ "apps": [], "installing": { "folder": folder, "made": made } });
    fs::write(&library, unfinished.to_string()).unwrap();
    open(&world.temp, &world.fake, &world.events).recover_all();
    assert!(!folder.join("app.exe").exists() && !folder.join(".karakuri").exists());
    assert_eq!(fs::read_to_string(folder.join("lib/mine.txt")).unwrap(), "made since");
    assert!(!fs::read_to_string(&library).unwrap().contains("installing"));
}

#[test]
fn a_pattern_that_finds_nothing_is_refused() {
    let world = World::new();
    world.manager.detect("someone/app").unwrap();
    let find = |pattern: &str, avoid: &[String]| world.manager.try_pattern("someone/app", "v2", pattern, avoid).picked;
    assert_eq!(find("app-*", &[]).as_deref(), Some("App-2-win.zip"));
    assert_eq!(find("app-*", &["win".into()]), None);
    let draft = |avoid: &str| Draft { pattern: " App-* ".into(), avoid: vec![avoid.into()], ..world.draft() };
    assert!(world.manager.add(draft("WIN")).unwrap_err().contains("pattern"));
    let id = world.manager.add(draft(" Debug ")).unwrap();
    let saved = world.manager.snapshot().apps[0].draft.clone();
    assert_eq!((saved.pattern.as_str(), saved.avoid.as_slice()), ("App-*", ["debug".to_owned()].as_slice()));
    assert!(world.manager.update_draft(&id, draft("win")).is_err());
}

#[test]
fn unusable_folders_are_refused() {
    let world = World::new();
    world.tracked();
    let refused = |change: &dyn Fn(&mut Draft)| {
        let mut draft = world.draft();
        change(&mut draft);
        world.manager.add(draft).unwrap_err()
    };
    assert!(refused(&|_| {}).contains("overlaps"));
    assert!(refused(&|draft| draft.folder = world.folder().join("lib").display().to_string()).contains("app.exe"));
    assert!(refused(&|draft| draft.folder = r"C:\".into()).contains("drive"));
    assert!(refused(&|draft| draft.folder = r"C:\does not exist".into()).contains("doesn't exist"));
    assert!(refused(&|draft| draft.protected = vec!["../elsewhere".into()]).contains("protected"));
    assert!(refused(&|draft| draft.repository = "https://example.com/a/b".into()).contains("GitHub"));
    fs::remove_dir_all(world.temp.path().join("data")).unwrap();
    let empty = open(&world.temp, &world.fake, &world.events);
    let protect_program = Draft { protected: vec!["App.EXE".into()], ..world.draft() };
    assert!(empty.add(protect_program).unwrap_err().contains("can't be protected"));
}

#[test]
fn finds_the_program_its_version_and_the_folders_to_protect() {
    let world = World::new();
    fs::copy(r"C:\Windows\System32\ping.exe", world.folder().join("lib/sqlite3.exe")).unwrap();
    let inspected = world.manager.inspect(&world.folder().display().to_string(), "app").unwrap();
    assert_eq!(inspected.programs[0].path, "app.exe");
    assert!(inspected.programs[1].version.as_deref().is_some_and(|version| version.starts_with("10.")));
    assert_eq!(inspected.worth_protecting, ["db"]);
    assert!(
        updater_core::icon::Icon::read(Path::new(r"C:\Windows\explorer.exe"), 0)
            .and_then(|icon| icon.address())
            .is_some_and(|icon| icon.starts_with("data:image/png"))
    );

    let detected = world.manager.detect("github.com/someone/app").unwrap();
    assert_eq!((detected.tag.as_str(), detected.files[0].pattern.as_str()), ("v2", "App-*-win.zip"));
}

/// Karakuri Dev, beside the daily version of `world`, tracking the same app or a copy of it.
fn dev(world: &World, folder: &Path) -> (Arc<Manager>, String) {
    let neighbor = Neighbor::Dev { list: world.temp.path().join("tracked.json") };
    let manager = open_as(neighbor, &world.temp.path().join("dev"), &world.fake, &Arc::default());
    let id = manager.add(world.draft_for(folder)).unwrap();
    manager.check();
    (manager, id)
}

fn dev_ends(manager: &Manager) -> Status {
    let started = Instant::now();
    loop {
        match manager.snapshot().apps[0].status.clone() {
            Status::Review { .. } => manager.confirm(&manager.snapshot().apps[0].id),
            status @ (Status::Done { .. } | Status::Failed { .. }) => return status,
            _ => {}
        }
        assert!(started.elapsed() < Duration::from_secs(15), "never ended");
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn dev_leaves_the_daily_versions_apps_alone() {
    let world = World::new();
    let id = world.tracked();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    world.fake.publish("v3", &[("app.exe", "app 3")]);

    let (dev, own) = dev(&world, &world.folder());
    let refusal = "This folder belongs to Karakuri, so Karakuri Dev doesn't change it.";
    assert_eq!(dev.update(&own, None).unwrap_err(), refusal);
    assert_eq!(dev.restore(&own).unwrap_err(), refusal);
    let inside = world.draft_for(&world.folder().join("New"));
    assert_eq!(dev.install_app(inside, Shortcuts::default()).unwrap_err(), refusal);
    dev.recover_all();
    dev.remove(&own).unwrap();
    assert_eq!(world.read("app.exe"), "app 2");
    assert_eq!(world.manager.snapshot().apps[0].restorable.as_deref(), Some("v1"), "the backup isn't Dev's to delete");
}

#[test]
fn dev_updates_an_app_of_its_own() {
    let world = World::new();
    world.tracked();
    let copy = world.temp.path().join("Copy");
    fs::create_dir_all(&copy).unwrap();
    fs::copy(world.folder().join("app.exe"), copy.join("app.exe")).unwrap();
    let (dev, own) = dev(&world, &copy);
    dev.update(&own, None).unwrap();
    assert!(is_done(&dev_ends(&dev)));
    assert_eq!(fs::read_to_string(copy.join("app.exe")).unwrap(), "app 2");
    assert_eq!(world.read("app.exe"), "app 1");
}

#[test]
fn dev_changes_nothing_without_the_daily_versions_list() {
    let world = World::new();
    let list = world.temp.path().join("tracked.json");
    for broken in [None, Some("{")] {
        fs::remove_file(&list).unwrap_or_default();
        if let Some(text) = broken {
            fs::write(&list, text).unwrap();
        }
        let neighbor = Neighbor::Dev { list: list.clone() };
        let data = world.temp.path().join(format!("dev {}", broken.is_some()));
        let dev = open_as(neighbor, &data, &world.fake, &Arc::default());
        let id = dev.add(world.draft()).unwrap();
        assert!(dev.update(&id, None).unwrap_err().contains("can't tell which apps"));
    }
    assert_eq!(world.read("app.exe"), "app 1");
}

#[test]
fn an_app_given_to_the_daily_version_during_devs_review_is_left_alone() {
    let world = World::new();
    let (dev, own) = dev(&world, &world.folder());
    dev.update(&own, None).unwrap();
    let started = Instant::now();
    while !matches!(dev.snapshot().apps[0].status, Status::Review { .. }) {
        assert!(started.elapsed() < Duration::from_secs(15), "never reviewed");
        sleep(Duration::from_millis(20));
    }
    world.manager.add(world.draft()).unwrap();
    assert!(matches!(dev_ends(&dev), Status::Failed { message, .. } if message.contains("belongs to Karakuri")));
    assert_eq!(world.read("app.exe"), "app 1");
}

#[test]
fn dev_never_runs_the_installer_of_an_app_the_daily_version_has() {
    let world = World::new();
    world.tracked();
    let ran = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&ran);
    *world.fake.installs.lock().unwrap() = Some(Box::new(move |_, _| {
        seen.store(true, Ordering::Relaxed);
        Ok(())
    }));
    world.fake.publish_file("v3", "exe", br#"MZ name="JR.Inno.Setup""#.to_vec());
    let copy = world.temp.path().join("Copy");
    fs::create_dir_all(&copy).unwrap();
    fs::copy(world.folder().join("app.exe"), copy.join("app.exe")).unwrap();
    let neighbor = Neighbor::Dev { list: world.temp.path().join("tracked.json") };
    let dev = open_as(neighbor, &world.temp.path().join("dev"), &world.fake, &Arc::default());
    let draft = Draft { pattern: "App-*-win.exe".into(), ..world.draft_for(&copy) };
    dev.detect("https://github.com/someone/app").unwrap();
    let id = dev.add(draft).unwrap();
    dev.check();
    dev.update(&id, None).unwrap();
    assert!(matches!(dev_ends(&dev), Status::Failed { message, .. } if message.contains("Karakuri has this app too")));
    assert!(!ran.load(Ordering::Relaxed));
}

impl World {
    fn lose_connection(&self) {
        *self.fake.trouble.lock().unwrap() = Some(EngineError::Interrupted("offline".into()));
    }

    /// As when Karakuri starts again.
    fn restart(&mut self) {
        self.manager = open(&self.temp, &self.fake, &self.events);
        self.manager.recover_all();
        self.manager.resume_all();
    }

    fn interrupted(&self) -> String {
        match self.wait_for("interrupted", |status| matches!(status, Status::Failed { .. })) {
            Status::Failed { message, interrupted: true, .. } => message,
            status => panic!("{status:?}"),
        }
    }

    fn library(&self) -> PathBuf {
        self.temp.path().join("data/library.json")
    }
}

#[test]
fn an_interrupted_update_goes_on_at_the_next_start() {
    let mut world = World::new();
    let id = world.tracked();
    world.lose_connection();
    world.manager.update(&id, None).unwrap();
    assert!(world.interrupted().contains("goes on where it stopped"));
    // A newer version doesn't take its place.
    world.fake.publish("v3", FILES);
    world.manager.check();

    world.restart();
    world.review();
    assert_eq!(*world.fake.resumed.lock().unwrap(), [false, true]);
    world.manager.confirm(&id);
    world.wait_for("updated", |status| matches!(status, Status::Done { to, .. } if to == "v2"));

    world.restart();
    assert_eq!(world.status(), Status::Update, "it's over");
}

#[test]
fn a_cancelled_or_dismissed_update_doesnt_come_back() {
    let mut world = World::new();
    let id = world.tracked();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.cancel(&id);
    world.wait_for("cancelled", |status| *status == Status::Update);
    world.restart();
    assert_eq!(world.status(), Status::Update);

    world.lose_connection();
    fs::remove_dir_all(world.folder().join(".karakuri")).unwrap();
    world.manager.update(&id, None).unwrap();
    world.interrupted();
    world.manager.cancel(&id);
    world.restart();
    assert_eq!(world.status(), Status::Update);
}

#[test]
fn a_download_that_cant_go_on_waits_for_the_user() {
    let mut world = World::new();
    let id = world.tracked();
    world.lose_connection();
    world.manager.update(&id, None).unwrap();
    world.interrupted();
    *world.fake.trouble.lock().unwrap() = Some(EngineError::CannotResume("changed".into()));
    world.restart();
    assert!(world.interrupted().contains("whole file"));
    assert_eq!(*world.fake.downloads.lock().unwrap(), 0);
    world.manager.update(&id, None).unwrap();
    world.review();
    assert_eq!(world.fake.resumed.lock().unwrap().last(), Some(&false));
}

#[test]
fn an_update_cut_short_while_replacing_files_isnt_tried_again() {
    let mut world = World::new();
    let id = world.tracked();
    world.lose_connection();
    world.manager.update(&id, None).unwrap();
    world.interrupted();
    let saved = fs::read_to_string(world.library()).unwrap();
    assert!(saved.contains(r#""pending": null"#));
    fs::write(world.library(), saved.replace(r#""pending": null"#, r#""pending": "v2""#)).unwrap();
    world.restart();
    assert_eq!(world.status(), Status::Update);
    assert!(fs::read_to_string(world.library()).unwrap().contains(r#""unfinished": null"#));
}

#[test]
fn an_interrupted_installer_is_told_and_only_runs_again_when_asked() {
    let mut world = World::new();
    world.fake.publish_file("v3", "exe", br#"MZ name="JR.Inno.Setup""#.to_vec());
    let id = world.manager.add(Draft { pattern: "App-*-win.exe".into(), ..world.draft() }).unwrap();
    world.manager.check();
    let installers = world.folder().join(".karakuri");
    let (library, program) = (world.library(), world.folder().join("app.exe"));
    let during = Arc::new(Mutex::new(None));
    let runs = Arc::new(Mutex::new(0));
    let (seen, counted) = (Arc::clone(&during), Arc::clone(&runs));
    *world.fake.installs.lock().unwrap() = Some(Box::new(move |_, _| {
        *counted.lock().unwrap() += 1;
        *seen.lock().unwrap() = Some(fs::read_to_string(&library).unwrap());
        fs::write(&program, format!("installed {}", counted.lock().unwrap())).unwrap();
        Ok(())
    }));
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("installed", is_done);

    // Back to the moment it ran.
    fs::write(world.library(), during.lock().unwrap().take().unwrap()).unwrap();
    fs::create_dir_all(&installers).unwrap();
    fs::write(installers.join("setup.exe"), br#"MZ name="JR.Inno.Setup""#).unwrap();
    for _ in 0..2 {
        world.restart();
        assert!(world.interrupted().contains("may be incomplete"));
    }
    assert_eq!(world.history().iter().filter(|(.., kind)| *kind == "failed").count(), 1, "told twice, written once");
    assert_eq!(*runs.lock().unwrap(), 1);
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("installed again", is_done);
    assert_eq!((*runs.lock().unwrap(), *world.fake.downloads.lock().unwrap()), (2, 1));

    // One that comes back by itself asks first, although it was reviewed before.
    world.fake.publish_file("v4", "exe", br#"MZ 4 name="JR.Inno.Setup""#.to_vec());
    world.manager.check();
    world.lose_connection();
    world.manager.update(&id, None).unwrap();
    world.interrupted();
    world.restart();
    assert!(world.review().installer.is_some());
    assert_eq!(*runs.lock().unwrap(), 2);
}

impl World {
    /// From, to, and how it ended, newest first.
    fn history(&self) -> Vec<(String, String, &'static str)> {
        let kind = |outcome: &Outcome| match outcome {
            Outcome::Updated => "updated",
            Outcome::Restored => "restored",
            Outcome::Failed { .. } => "failed",
        };
        self.manager.history().into_iter().map(|entry| (entry.from, entry.to, kind(&entry.outcome))).collect()
    }
}

fn line(from: &str, to: &str, kind: &'static str) -> (String, String, &'static str) {
    (from.into(), to.into(), kind)
}

#[test]
fn every_update_stays_in_the_history() {
    let mut world = World::new();
    let id = world.tracked();
    world.lose_connection();
    world.manager.update(&id, None).unwrap();
    world.interrupted();
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.cancel(&id);
    world.wait_for("cancelled", |status| *status == Status::Update);
    world.manager.update(&id, None).unwrap();
    world.review();
    world.manager.confirm(&id);
    world.wait_for("updated", is_done);
    world.manager.restore(&id).unwrap();
    world.wait_for("restored", |status| matches!(status, Status::Done { restored: true, .. }));
    let all = [line("v2", "v1", "restored"), line("v1", "v2", "updated"), line("v1", "v2", "failed")];
    assert_eq!(world.history(), all);
    let updated_at = world.manager.history()[1].at;
    assert_eq!(world.manager.snapshot().apps[0].updated_at, Some(updated_at));

    world.restart();
    assert_eq!(world.history(), all);
    // Its history outlives it, no other app takes it over, and it gets it back.
    world.manager.remove(&id).unwrap();
    assert!(world.manager.history().iter().all(|entry| entry.app.is_none()) && world.history() == all);
    let other = Draft { repository: "someone/other".into(), ..world.draft() };
    let other = world.manager.add(other).unwrap();
    assert!(world.manager.history().iter().all(|entry| entry.app.is_none()));
    world.manager.remove(&other).unwrap();
    let again = world.manager.add(world.draft()).unwrap();
    assert!(world.manager.history().iter().all(|entry| entry.app.as_ref() == Some(&again)));
}

#[test]
fn a_chosen_picture_is_kept_until_another_choice() {
    let world = World::new();
    let id = world.tracked();
    let picture = |name: &str, shade: u8| {
        let path = world.temp.path().join(name);
        let mut encoder = png::Encoder::new(fs::File::create(&path).unwrap(), 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[shade, 0, 0, 255]).unwrap();
        path
    };
    let kept = || fs::read_dir(world.temp.path().join("data/icons")).map_or(0, |files| files.count());
    assert_eq!(world.manager.icon(&id), None, "neither the program nor the folder has one");
    let first = picture("first.png", 1);
    world.manager.choose_picture(&id, &first).unwrap();
    fs::remove_file(&first).unwrap();
    let shown = world.manager.icon(&id).unwrap();
    assert_eq!(world.manager.icons(&id).unwrap().picture.as_ref(), Some(&shown));
    let choice = world.manager.snapshot().apps[0].icon.clone();
    assert!(world.manager.choose_picture(&id, &world.folder().join("notes.txt")).is_err());
    assert_eq!(world.manager.snapshot().apps[0].icon, choice, "a file that can't be used changes nothing");
    world.manager.choose_picture(&id, &picture("second.png", 2)).unwrap();
    assert!(world.manager.icon(&id).unwrap() != shown && kept() == 1);
    world.manager.choose_icon(&id, IconChoice::Folder).unwrap();
    assert!(world.manager.icon(&id).is_none() && kept() == 0);
    assert!(world.manager.choose_icon(&id, IconChoice::Picture { file: "../library.json".into() }).is_err());
    world.manager.choose_picture(&id, &picture("third.png", 3)).unwrap();
    world.manager.remove(&id).unwrap();
    assert_eq!(kept(), 0);
}
