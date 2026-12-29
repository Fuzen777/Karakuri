//! Whole updates on throwaway folders, including the ways they can go wrong.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, SourceReader};
use tempfile::TempDir;
use update_engine::apply::{self, Change};
use update_engine::archive::Contents;
use update_engine::executable::{self, Maker, installer_maker};
use update_engine::paths::{Protected, join, list};
use update_engine::plan::{self, Plan, UpdateType};
use update_engine::workspace::{FOLDER, Workspace};
use update_engine::{EngineError, Result, installer, processes};
use zip::write::SimpleFileOptions;

type Tree = BTreeMap<String, String>;

const OLD: &[(&str, &str)] = &[
    ("app.exe", "old app"),
    ("server.exe", "old server"),
    ("lib/core.dll", "old core"),
    ("lib/gone.dll", "only in the old version"),
    ("lib/deep/old/gone.pyd", "only in the old version"),
    ("lib/notes.txt", "written by the user"),
    ("db/client.db", "the user's data"),
    ("db/readme.txt", "the user's copy"),
    ("mine.txt", "also the user's"),
];

const NEW: &[(&str, &str)] = &[
    ("app.exe", "new app"),
    ("server.exe", "new server"),
    ("lib/core.dll", "new core"),
    ("lib/added/fresh.dll", "only in the new version"),
    ("db/readme.txt", "shipped by the app"),
    ("db/extra.txt", "shipped by the app"),
];

struct App {
    _temp: TempDir,
    folder: PathBuf,
    workspace: Workspace,
    protected: Protected,
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (relative, text) in files {
        let path = join(root, relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn read_tree(root: &Path) -> Tree {
    let files = list(root, &|relative| relative == FOLDER).unwrap().files;
    files.into_iter().map(|file| (file.clone(), fs::read_to_string(join(root, &file)).unwrap())).collect()
}

fn tree(files: &[(&str, &str)]) -> Tree {
    files.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect()
}

fn make_zip(path: &Path, files: &[(&str, &str)]) {
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, text) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// Everything in one block, as 7-Zip does it.
fn make_seven(path: &Path, files: &[(&str, &str)]) {
    make_seven_of(path, files.iter().map(|(name, text)| (ArchiveEntry::new_file(name), *text)).collect(), vec![]);
}

fn make_seven_of(path: &Path, files: Vec<(ArchiveEntry, &str)>, methods: Vec<EncoderConfiguration>) {
    let mut archive = ArchiveWriter::create(path).unwrap();
    if !methods.is_empty() {
        archive.set_content_methods(methods);
    }
    let (entries, texts): (Vec<_>, Vec<_>) = files.into_iter().unzip();
    let sources = texts.into_iter().map(|text: &str| SourceReader::new(text.as_bytes())).collect();
    archive.push_archive_entries(entries, sources).unwrap();
    archive.finish().unwrap();
}

impl App {
    fn new(files: &[(&str, &str)]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("My App");
        write_tree(&folder, files);
        let workspace = Workspace::new(&folder);
        Self { _temp: temp, folder, workspace, protected: Protected::new(["db"]) }
    }

    fn stage(&self, files: &[(&str, &str)]) -> Vec<String> {
        self.try_stage(files).unwrap()
    }

    fn try_stage(&self, files: &[(&str, &str)]) -> Result<Vec<String>> {
        let lock = self.workspace.lock()?;
        make_zip(&self.workspace.download(), files);
        let mut contents = Contents::read(&self.workspace.download()).unwrap();
        contents.unpack(&self.workspace, &lock, &AtomicBool::new(false), &mut |_, _| {})?;
        Ok(contents.files().map(str::to_owned).collect())
    }

    fn plan(&self, release: &[String], update_type: UpdateType) -> Result<Plan> {
        let last = apply::last_change(&self.workspace)?;
        plan::make(&self.folder, release, last.as_ref().map(Change::installed), &self.protected, update_type, true)
    }

    fn update(
        &self,
        files: &[(&str, &str)],
        update_type: UpdateType,
        step: &mut dyn FnMut(usize, usize),
    ) -> Result<Change> {
        let release = self.try_stage(files)?;
        let plan = self.plan(&release, update_type)?;
        let lock = self.workspace.lock()?;
        apply::install(&self.workspace, &lock, &plan, &self.protected, "1", "2", step)
    }

    fn restore(&self) -> Result<Change> {
        let lock = self.workspace.lock()?;
        apply::restore(&self.workspace, &lock, &self.protected, &mut |_, _| {})
    }

    fn files(&self) -> Tree {
        read_tree(&self.folder)
    }
}

/// The old version updated by a merge: new program files, the user's own files untouched.
fn merged() -> Tree {
    tree(&[
        ("app.exe", "new app"),
        ("server.exe", "new server"),
        ("lib/core.dll", "new core"),
        ("lib/added/fresh.dll", "only in the new version"),
        ("lib/notes.txt", "written by the user"),
        ("db/client.db", "the user's data"),
        ("db/readme.txt", "the user's copy"),
        ("mine.txt", "also the user's"),
    ])
}

fn no_step(_: usize, _: usize) {}

#[test]
fn merge_replaces_the_program_and_nothing_else() {
    let app = App::new(OLD);
    let plan = app.plan(&app.stage(NEW), UpdateType::Merge).unwrap();
    assert_eq!(plan.added, ["lib/added/fresh.dll"]);
    assert_eq!(plan.replaced, ["app.exe", "server.exe", "lib/core.dll"]);
    assert_eq!(plan.removed, ["lib/deep/old/gone.pyd", "lib/gone.dll"]);
    assert_eq!(plan.skipped, ["db/readme.txt", "db/extra.txt"]);
    assert_eq!(plan.unknown, ["lib/notes.txt", "mine.txt"]);

    app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
    assert_eq!(app.files(), merged());
    assert!(!app.folder.join("lib/deep").exists(), "emptied folders go away");
    assert!(
        !app.workspace.staging().exists() && !app.workspace.download().exists() && !app.workspace.journal().exists()
    );
}

#[test]
fn clean_keeps_only_protected_files_and_the_folder_icon() {
    let app = App::new(OLD);
    write_tree(
        &app.folder,
        &[("desktop.ini", "[.ShellClassInfo]\r\nIconResource=folder.ico,0"), ("folder.ico", "icon")],
    );
    app.update(NEW, UpdateType::Clean, &mut no_step).unwrap();
    let mut expected = merged();
    expected.remove("lib/notes.txt");
    expected.remove("mine.txt");
    expected.insert("desktop.ini".into(), "[.ShellClassInfo]\r\nIconResource=folder.ico,0".into());
    expected.insert("folder.ico".into(), "icon".into());
    assert_eq!(app.files(), expected);

    app.restore().unwrap();
    assert_eq!(app.files()["mine.txt"], "also the user's");
    assert_eq!(app.files()["lib/notes.txt"], "written by the user");
}

#[test]
fn a_protected_file_stays_even_when_the_release_has_one() {
    for update_type in [UpdateType::Merge, UpdateType::Clean] {
        let mut app = App::new(OLD);
        write_tree(&app.folder, &[("settings.ini", "the user's"), ("lib/user.dll", "the user's")]);
        app.protected = Protected::new(["db", "settings.ini", "lib/user.dll"]);
        let mut release = NEW.to_vec();
        release.extend([("Settings.ini", "shipped by the app"), ("lib/user.dll", "shipped by the app")]);
        app.update(&release, update_type, &mut no_step).unwrap();
        app.restore().unwrap();
        app.restore().unwrap();
        let files = app.files();
        assert_eq!((files["settings.ini"].as_str(), files["lib/user.dll"].as_str()), ("the user's", "the user's"));
        assert_eq!(files["app.exe"], "new app");
    }
}

#[test]
fn clean_leaves_loose_dotfiles_alone_unless_told_otherwise() {
    let app = App::new(OLD);
    let dotfiles = [
        (".env", "the user's"),
        (".config/a/b.json", "the user's"),
        (".shipped", "old"),
        (".plugins/old.dll", "old"),
        ("lib/.cache", "old"),
    ];
    write_tree(&app.folder, &dotfiles);
    let release = app.stage(&[("app.exe", "x"), (".shipped", "new"), (".plugins/new.dll", "new")]);
    let plan = app.plan(&release, UpdateType::Clean).unwrap();
    assert_eq!(plan.unknown, [".config/a/b.json", ".env"]);
    assert_eq!(plan.replaced, ["app.exe", ".shipped"]);
    assert!([".plugins/old.dll", "lib/.cache"].iter().all(|file| plan.removed.iter().any(|gone| gone == file)));

    let plan = plan::make(&app.folder, &release, None, &app.protected, UpdateType::Clean, false).unwrap();
    assert!(plan.unknown.is_empty());
    // Installed by the last update and dropped by this one, so it's the app's own.
    let previous = [".env".to_owned()];
    let plan = plan::make(&app.folder, &release, Some(&previous), &app.protected, UpdateType::Clean, true).unwrap();
    assert_eq!(plan.unknown, [".config/a/b.json"]);
}

#[test]
fn a_folder_icon_taken_from_the_program_does_not_block_its_update() {
    let app = App::new(OLD);
    write_tree(&app.folder, &[("desktop.ini", "[.ShellClassInfo]\r\nIconResource=app.exe,0")]);
    app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
    assert_eq!(app.files()["app.exe"], "new app");
}

#[test]
fn later_updates_remove_exactly_what_the_app_dropped() {
    let app = App::new(OLD);
    app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
    write_tree(&app.folder, &[("lib/plugin.dll", "added by the user")]);
    app.update(&[("app.exe", "newer app"), ("lib/core.dll", "newer core")], UpdateType::Merge, &mut no_step).unwrap();
    let files = app.files();
    assert!(!files.contains_key("server.exe") && !files.contains_key("lib/added/fresh.dll"));
    assert_eq!(files["lib/plugin.dll"], "added by the user");
    assert_eq!(files["db/client.db"], "the user's data");
}

#[test]
fn restoring_brings_the_old_program_back_and_can_be_reversed() {
    let app = App::new(OLD);
    app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
    fs::write(app.folder.join("db/client.db"), "changed since").unwrap();

    let change = app.restore().unwrap();
    assert_eq!((change.from.as_str(), change.to.as_str()), ("2", "1"));
    let mut expected = tree(OLD);
    expected.insert("db/client.db".into(), "changed since".into());
    assert_eq!(app.files(), expected);

    app.restore().unwrap();
    let mut expected = merged();
    expected.insert("db/client.db".into(), "changed since".into());
    assert_eq!(app.files(), expected);
}

#[test]
fn there_is_nothing_to_restore_before_an_update() {
    assert!(matches!(App::new(OLD).restore(), Err(EngineError::NothingToRestore)));
}

/// Stops the update after each move in turn, as a crash or a power cut would, then starts again.
#[test]
fn a_crash_at_any_point_is_undone_at_the_next_start() {
    for update_type in [UpdateType::Merge, UpdateType::Clean] {
        let mut stop_at = 1;
        loop {
            let app = App::new(OLD);
            let crashed = catch_unwind(AssertUnwindSafe(|| {
                app.update(NEW, update_type, &mut |done, _| assert!(done != stop_at, "simulated crash")).unwrap();
            }));
            if crashed.is_ok() {
                assert!(stop_at > 8, "every move was tried");
                break;
            }
            assert!(app.workspace.journal().exists());
            assert!(matches!(app.update(NEW, update_type, &mut no_step), Err(EngineError::Unfinished)));

            let lock = app.workspace.lock().unwrap();
            assert!(apply::recover(&app.workspace, &lock).unwrap().is_some());
            assert!(apply::recover(&app.workspace, &lock).unwrap().is_none());
            drop(lock);
            assert_eq!(app.files(), tree(OLD), "stopped after move {stop_at}");

            app.update(NEW, update_type, &mut no_step).unwrap();
            assert_eq!(app.files()["app.exe"], "new app");
            stop_at += 1;
        }
    }
}

#[test]
fn a_crash_while_restoring_is_undone_too() {
    for stop_at in 1..=8 {
        let app = App::new(OLD);
        app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
        let crashed = catch_unwind(AssertUnwindSafe(|| {
            let lock = app.workspace.lock().unwrap();
            apply::restore(&app.workspace, &lock, &app.protected, &mut |done, _| assert!(done != stop_at)).unwrap();
        }));
        assert!(crashed.is_err());
        let lock = app.workspace.lock().unwrap();
        apply::recover(&app.workspace, &lock).unwrap();
        drop(lock);
        assert_eq!(app.files(), merged(), "stopped after move {stop_at}");
        app.restore().unwrap();
        assert_eq!(app.files(), tree(OLD));
    }
}

fn stage_program(app: &App, bytes: &[u8]) -> Result<Plan> {
    let lock = app.workspace.lock()?;
    fs::write(app.workspace.download(), bytes).unwrap();
    executable::stage(&app.workspace, &lock, "app.exe")?;
    plan::make_single(&app.folder, "app.exe", &app.protected)
}

#[test]
fn a_single_program_replaces_only_itself_even_after_a_crash() {
    for stop_at in 1..=3 {
        let app = App::new(OLD);
        let plan = stage_program(&app, b"MZ new app").unwrap();
        assert_eq!((plan.replaced.as_slice(), plan.removed.len()), (["app.exe".to_owned()].as_slice(), 0));
        let install = |step: &mut dyn FnMut(usize, usize)| {
            let lock = app.workspace.lock().unwrap();
            apply::install(&app.workspace, &lock, &plan, &app.protected, "1", "2", step).unwrap()
        };
        let crashed = catch_unwind(AssertUnwindSafe(|| install(&mut |done, _| assert!(done != stop_at)))).is_err();
        assert_eq!(crashed, stop_at <= 2, "there are two moves");
        if crashed {
            let lock = app.workspace.lock().unwrap();
            apply::recover(&app.workspace, &lock).unwrap();
            assert_eq!(app.files(), tree(OLD));
            continue;
        }
        let mut expected = tree(OLD);
        expected.insert("app.exe".into(), "MZ new app".into());
        assert_eq!(app.files(), expected);
        assert!(apply::last_change(&app.workspace).unwrap().unwrap().is_only("App.exe"));
        app.restore().unwrap();
        assert_eq!(app.files(), tree(OLD));
    }
}

#[test]
fn installers_and_other_files_are_not_taken_for_the_program() {
    let app = App::new(OLD);
    for (bytes, maker) in [
        (br#"MZ <assemblyIdentity name="Nullsoft.NSIS.exehead"/>"#.as_slice(), Maker::Nsis),
        (br#"MZ <assemblyIdentity name="JR.Inno.Setup"/>"#, Maker::Inno),
        (b"MZ .text .wixburn", Maker::Wix),
    ] {
        assert!(matches!(stage_program(&app, bytes), Err(EngineError::IsInstaller)));
        assert_eq!(installer_maker(&app.workspace.download()).unwrap(), Some(maker));
    }
    assert!(matches!(stage_program(&app, b"<html>"), Err(EngineError::BadArchive(_))));
    assert_eq!(installer_maker(Path::new(r"C:\Windows\explorer.exe")).unwrap(), None);
    assert_eq!(app.files(), tree(OLD));
}

/// Needs NSIS to make one, so it's left out where that isn't installed.
#[test]
fn a_real_installer_runs_silently_and_its_failure_is_noticed() {
    // Tauri keeps its own copy.
    let places = [("LOCALAPPDATA", r"tauri\NSIS\makensis.exe"), ("ProgramFiles(x86)", r"NSIS\makensis.exe")];
    let places =
        places.map(|(folder, program)| std::env::var_os(folder).map(|folder| Path::new(&folder).join(program)));
    let Some(makensis) = places.into_iter().flatten().find(|path| path.is_file()) else {
        eprintln!("skipped: NSIS isn't installed");
        return;
    };
    let app = App::new(OLD);
    let folder = app.folder.parent().unwrap();
    let script = folder.join("setup.nsi");
    let lines = [
        "Unicode true".to_owned(),
        "RequestExecutionLevel user".into(),
        format!("OutFile \"{}\"", folder.join("made.exe").display()),
        "Page instfiles".into(),
        "Section".into(),
        format!("FileOpen $0 \"{}\" w", app.folder.join("app.exe").display()),
        "FileWrite $0 \"installed\"".into(),
        "FileClose $0".into(),
        "IfFileExists \"$EXEDIR\\fail\" 0 +2".into(),
        "SetErrorLevel 7".into(),
        "SectionEnd".into(),
    ];
    fs::write(&script, lines.join("\n")).unwrap();
    let made = Command::new(makensis).arg("/V1").arg(&script).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
    let maker = installer_maker(&folder.join("made.exe")).unwrap();
    assert_eq!(maker, Some(Maker::Nsis));
    installer::run(&folder.join("made.exe"), maker).unwrap();
    assert_eq!(app.files()["app.exe"], "installed");

    fs::write(folder.join("fail"), "").unwrap();
    let failed = installer::run(&folder.join("made.exe"), maker);
    assert!(matches!(failed, Err(EngineError::InstallerFailed(7))), "{failed:?}");
}

#[test]
fn a_file_made_after_a_crash_is_kept_beside_the_old_one() {
    let app = App::new(OLD);
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        app.update(NEW, UpdateType::Merge, &mut |done, _| assert!(done != 5)).unwrap();
    }));
    assert!(crashed.is_err());
    assert!(!app.folder.join("lib/gone.dll").exists());
    write_tree(&app.folder, &[("lib/gone.dll", "made since")]);
    let lock = app.workspace.lock().unwrap();
    apply::recover(&app.workspace, &lock).unwrap();
    assert_eq!(app.files()["lib/gone.dll"], "only in the old version");
    assert_eq!(app.files()["lib/gone.dll.kept-1"], "made since");
}

fn hold_open(path: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().read(true).share_mode(0).open(path).unwrap()
}

#[test]
fn a_file_in_use_stops_the_update_before_anything_moves() {
    let app = App::new(OLD);
    let held = hold_open(&app.folder.join("lib/core.dll"));
    let mut moved = 0;
    let result = app.update(NEW, UpdateType::Merge, &mut |_, _| moved += 1);
    assert!(
        matches!(result, Err(EngineError::FilesInUse(files)) if files == [app.folder.join("lib").join("core.dll")])
    );
    assert_eq!(moved, 0);
    drop(held);
    assert_eq!(app.files(), tree(OLD));
}

#[test]
fn a_file_locked_halfway_undoes_the_update() {
    let app = App::new(OLD);
    let target = app.folder.join("lib/deep/old/gone.pyd");
    let mut held = None;
    let result = app.update(NEW, UpdateType::Merge, &mut |done, _| {
        if done == 1 {
            held = Some(hold_open(&target));
        }
    });
    assert!(matches!(result, Err(EngineError::RolledBack(_))), "{result:?}");
    drop(held);
    assert_eq!(app.files(), tree(OLD));
    app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
    assert_eq!(app.files(), merged());
}

#[test]
fn an_undo_that_is_blocked_keeps_the_backup_and_finishes_later() {
    let app = App::new(OLD);
    let new_file = app.folder.join("app.exe");
    let mut held = None;
    let result = app.update(NEW, UpdateType::Merge, &mut |_, _| {
        // Once the new program is in place, hold it, and put something in the way of a later file.
        if held.is_none() && fs::read_to_string(&new_file).is_ok_and(|text| text == "new app") {
            held = Some(hold_open(&new_file));
            write_tree(&app.folder, &[("lib/core.dll", "in the way")]);
        }
    });
    assert!(matches!(result, Err(EngineError::RollbackIncomplete { .. })), "{result:?}");
    assert!(app.workspace.journal().exists());

    drop(held);
    let lock = app.workspace.lock().unwrap();
    apply::recover(&app.workspace, &lock).unwrap();
    let mut files = app.files();
    assert_eq!(files.remove("lib/core.dll.kept-1").as_deref(), Some("in the way"));
    assert_eq!(files, tree(OLD));
}

#[test]
fn read_only_files_are_updated() {
    let app = App::new(OLD);
    let path = app.folder.join("app.exe");
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    app.update(NEW, UpdateType::Merge, &mut no_step).unwrap();
    assert_eq!(app.files()["app.exe"], "new app");
}

#[test]
fn links_are_never_followed() {
    let app = App::new(OLD);
    let outside = app.folder.parent().unwrap().join("Elsewhere");
    write_tree(&outside, &[("precious.txt", "not the app's"), ("core.dll", "not the app's")]);
    let link = app.folder.join("linked");
    assert!(
        Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&outside).output().unwrap().status.success()
    );

    let release = app.stage(NEW);
    let plan = app.plan(&release, UpdateType::Clean).unwrap();
    assert_eq!(plan.links, ["linked"]);
    app.update(NEW, UpdateType::Clean, &mut no_step).unwrap();
    assert!(link.join("precious.txt").exists());

    let into_link = app.update(&[("app.exe", "x"), ("linked/core.dll", "x")], UpdateType::Merge, &mut no_step);
    assert!(matches!(into_link, Err(EngineError::LeavesFolder(_))), "{into_link:?}");
    assert_eq!(read_tree(&outside).len(), 2);
    assert_eq!(fs::read_to_string(outside.join("core.dll")).unwrap(), "not the app's");
}

#[test]
fn dangerous_archives_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("bad.zip");
    for name in
        ["../escape.txt", "/absolute.txt", "C:/drive.txt", "db./client.db", "a/../../b", "file.txt:stream", "nul"]
    {
        for make in [make_zip, make_seven] {
            make(&path, &[("app.exe", "fine"), (name, "bad")]);
            assert!(matches!(Contents::read(&path), Err(EngineError::BadArchive(_))), "{name}");
        }
    }
    for make in [make_zip, make_seven] {
        make(&path, &[("App.exe", "one"), ("app.EXE", "two")]);
        assert!(matches!(Contents::read(&path), Err(EngineError::BadArchive(_))));
    }
    // A link made on Windows, one made on Linux, and an entry that deletes.
    for (attributes, is_anti_item) in [(0x400, false), (0xA1FF_8000, false), (0x20, true)] {
        let mut entry = ArchiveEntry::new_file("lib");
        (entry.has_windows_attributes, entry.windows_attributes) = (true, attributes);
        (entry.is_anti_item, entry.has_stream) = (is_anti_item, !is_anti_item);
        make_seven_of(
            &path,
            vec![(ArchiveEntry::new_file("app.exe"), "fine"), (entry, if is_anti_item { "" } else { "C:/Windows" })],
            vec![],
        );
        assert!(matches!(Contents::read(&path), Err(EngineError::BadArchive(_))), "{attributes:x}");
    }
    fs::write(&path, "not a zip").unwrap();
    assert!(matches!(Contents::read(&path), Err(EngineError::BadArchive(_))));
}

#[test]
fn a_damaged_zip_never_reaches_the_app() {
    let app = App::new(OLD);
    let lock = app.workspace.lock().unwrap();
    let path = app.workspace.download();
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    zip.start_file("app.exe", SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
    zip.write_all(b"a recognizable program").unwrap();
    zip.finish().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    let start = bytes.windows(12).position(|part| part == b"recognizable").unwrap();
    bytes[start] ^= 1;
    fs::write(&path, bytes).unwrap();
    let result = Contents::read(&path).unwrap().unpack(&app.workspace, &lock, &AtomicBool::new(false), &mut |_, _| {});
    assert!(matches!(result, Err(EngineError::BadArchive(_))), "{result:?}");
    assert_eq!(app.files(), tree(OLD));
}

#[test]
fn updates_from_a_7z() {
    for method in [
        EncoderMethod::LZMA2,
        EncoderMethod::LZMA,
        EncoderMethod::BZIP2,
        EncoderMethod::PPMD,
        EncoderMethod::DEFLATE,
        EncoderMethod::COPY,
    ] {
        let app = App::new(OLD);
        let lock = app.workspace.lock().unwrap();
        let mut files: Vec<_> =
            NEW.iter().map(|(name, text)| (ArchiveEntry::new_file(&format!("App/{name}")), *text)).collect();
        files.insert(2, (ArchiveEntry::new_file("App/empty.txt"), ""));
        files.push((ArchiveEntry::new_directory("App/plugins"), ""));
        make_seven_of(&app.workspace.download(), files, vec![method.into()]);
        let mut contents = Contents::read(&app.workspace.download()).unwrap();
        let mut last = (0, 0);
        contents
            .unpack(&app.workspace, &lock, &AtomicBool::new(false), &mut |done, total| last = (done, total))
            .unwrap();
        assert!(last.0 == last.1 && last.1 == contents.unpacked_size);
        let release: Vec<String> = contents.files().map(str::to_owned).collect();
        let plan = app.plan(&release, UpdateType::Merge).unwrap();
        apply::install(&app.workspace, &lock, &plan, &app.protected, "1", "2", &mut no_step).unwrap();
        let mut expected = merged();
        expected.insert("empty.txt".into(), String::new());
        assert_eq!(app.files(), expected, "{method:?}");
    }
}

#[test]
fn a_damaged_or_cancelled_7z_never_reaches_the_app() {
    let app = App::new(OLD);
    let lock = app.workspace.lock().unwrap();
    let path = app.workspace.download();
    make_seven(&path, &[("app.exe", "a recognizable program"), ("lib/a.dll", "more of it")]);
    let whole = fs::read(&path).unwrap();
    let mut noticed = 0;
    for at in 0..whole.len() {
        let mut bytes = whole.clone();
        bytes[at] ^= 0x10;
        fs::write(&path, bytes).unwrap();
        let result = Contents::read(&path)
            .and_then(|mut contents| contents.unpack(&app.workspace, &lock, &AtomicBool::new(false), &mut |_, _| {}));
        match result {
            // Some bytes only hold a version or a date.
            Ok(()) => assert_eq!(
                fs::read_to_string(app.workspace.staging().join("app.exe")).unwrap(),
                "a recognizable program",
                "byte {at}"
            ),
            Err(_) => noticed += 1,
        }
    }
    assert!(noticed > whole.len() * 9 / 10, "{noticed} of {}", whole.len());
    for length in 0..whole.len() {
        fs::write(&path, &whole[..length]).unwrap();
        assert!(Contents::read(&path).is_err(), "cut after {length} bytes");
    }
    fs::write(&path, &whole).unwrap();
    let cancelled =
        Contents::read(&path).unwrap().unpack(&app.workspace, &lock, &AtomicBool::new(true), &mut |_, _| {});
    assert!(matches!(cancelled, Err(EngineError::Cancelled)), "{cancelled:?}");
    assert_eq!(app.files(), tree(OLD));
}

#[test]
fn a_single_outer_folder_is_left_out() {
    let app = App::new(OLD);
    assert_eq!(app.stage(&[("App 2/app.exe", "x"), ("App 2/lib/a.dll", "x")]), ["app.exe", "lib/a.dll"]);
    assert_eq!(app.stage(&[("bin/app.exe", "x"), ("readme.txt", "x")]), ["bin/app.exe", "readme.txt"]);
}

#[test]
fn only_one_update_runs_at_a_time() {
    let app = App::new(OLD);
    let lock = app.workspace.lock().unwrap();
    assert!(matches!(app.workspace.lock(), Err(EngineError::Busy)));
    drop(lock);
    assert!(app.workspace.lock().is_ok());
}

#[test]
fn suggests_protecting_folders_that_may_hold_data() {
    let app = App::new(OLD);
    write_tree(&app.folder, &[("screenshots/a.png", "x")]);
    let release: Vec<String> = NEW.iter().map(|(path, _)| (*path).to_owned()).collect();
    assert_eq!(plan::suggest_protected(&app.folder, &release).unwrap(), ["db", "screenshots"]);
}

#[test]
fn finds_programs_running_from_the_folder() {
    let app = App::new(OLD);
    let program = app.folder.join("lib").join("waits.exe");
    fs::copy(r"C:\Windows\System32\ping.exe", &program).unwrap();
    assert!(processes::running_in(&app.folder).is_empty());
    let mut child =
        Command::new(&program).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    let running = processes::running_in(&app.folder);
    let gave_up = !processes::wait_until_closed(&app.folder, std::time::Duration::from_millis(300), &|| true);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(running.iter().map(|process| process.pid).collect::<Vec<_>>(), [child.id()]);
    assert!(gave_up);
    assert!(processes::wait_until_closed(&app.folder, std::time::Duration::from_secs(5), &|| true));
}
