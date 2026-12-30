//! The window, the tray and the notifications around [`updater_core::manager::Manager`].

mod clipboard;
mod data_folder;
mod self_update;
mod startup;
mod tray;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use fuzen_launch::normalize_comparable_path;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Listener, Manager as _, RunEvent, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_fuzen_notifications::{
    AppIdentity, FuzenNotificationsExt, NotificationInput, NotificationTone, OVERLAY_LABEL,
};
use tauri_plugin_fuzen_updater::FuzenUpdaterExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_window_state::StateFlags;
use update_engine::plan::UpdateType;
use update_engine::release::Page;
use updater_core::finder::Candidate;
use updater_core::history::Entry;
use updater_core::manager::{Event, Manager};
use updater_core::model::{
    Detected, Draft, IconChoice, Icons, Inspected, Installed, Notes, PatternMatch, Settings, Shortcuts, Snapshot,
    Status, Theme,
};
use updater_core::post_update::CommandSettings;
use updater_core::source::GitHub;
use updater_core::store::Store;

/// True in Karakuri Dev, which runs beside the daily app with its own name and library.
pub const IS_DEV_BUILD: bool = tauri_plugin_fuzen_dev::is_dev_build!();
pub const APP_NAME: &str = if IS_DEV_BUILD { "Karakuri Dev" } else { "Karakuri" };
const APP_ICON: &str =
    if IS_DEV_BUILD { include_str!("../../public/icon-dev.svg") } else { include_str!("../../public/favicon.svg") };

const BACKGROUND: &str = "--background";

pub struct Shared {
    pub manager: Arc<Manager>,
    clipboard: std::sync::Mutex<Option<clipboard::Watcher>>,
    /// Quitting for good, rather than going to the tray.
    leaving: AtomicBool,
    asking: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    is_dev: bool,
    data_folder: String,
    updates_itself: bool,
}

/// What a notification says, whether it shows in the window or on the desktop.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Notice {
    tone: NotificationTone,
    title: String,
    message: String,
    app: Option<String>,
    on_desktop: bool,
}

type Answer<T> = Result<T, String>;

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        is_dev: IS_DEV_BUILD,
        data_folder: data_folder::resolve().map(|path| path.display().to_string()).unwrap_or_default(),
        updates_itself: self_update::is_on(app.config()),
    }
}

#[tauri::command]
async fn snapshot(shared: State<'_, Shared>) -> Answer<Snapshot> {
    Ok(shared.manager.snapshot())
}

#[tauri::command]
async fn dismiss_suggestions(shared: State<'_, Shared>, names: Vec<String>) -> Answer<()> {
    shared.manager.dismiss_suggestions(&names)
}

#[tauri::command]
async fn save_settings(app: AppHandle, shared: State<'_, Shared>, settings: Settings) -> Answer<()> {
    let before = shared.manager.settings();
    if before.start_with_windows != settings.start_with_windows && !IS_DEV_BUILD {
        let startup = app.autolaunch();
        let changed = if settings.start_with_windows { startup.enable() } else { startup.disable() };
        changed.map_err(|error| format!("Couldn't change what starts with Windows: {error}"))?;
    }
    let mut watcher = shared.clipboard.lock().unwrap_or_else(|error| error.into_inner());
    let start = if settings.watch_clipboard && watcher.is_none() {
        Some(clipboard::Watcher::start(Arc::clone(&shared.manager))?)
    } else {
        None
    };
    shared.manager.set_settings(settings.clone())?;
    if !settings.watch_clipboard || start.is_some() {
        *watcher = start;
    }
    drop(watcher);
    // The page asks for light or dark itself, once its reveal hides the change. Auto can't wait: the page reads what
    // Windows uses from the window.
    if settings.theme == Theme::Auto { show_theme(app, Theme::Auto) } else { Ok(()) }
}

#[tauri::command]
fn show_theme(app: AppHandle, theme: Theme) -> Answer<()> {
    let handle = app.clone();
    app.run_on_main_thread(move || apply_theme(&handle, theme)).map_err(|error| error.to_string())
}

/// The window's own theme, which Windows also tints its transparency with.
fn apply_theme(app: &AppHandle, theme: Theme) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(match theme {
            Theme::Auto => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        });
    }
}

#[tauri::command]
async fn check(shared: State<'_, Shared>) -> Answer<()> {
    let manager = Arc::clone(&shared.manager);
    thread::spawn(move || manager.check());
    Ok(())
}

/// Runs something that waits for GitHub or the disk without holding up the window.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> Answer<T> + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn detect(shared: State<'_, Shared>, page: String) -> Answer<Detected> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.detect(&page)).await
}

#[tauri::command]
async fn try_pattern(
    shared: State<'_, Shared>,
    repository: String,
    tag: String,
    pattern: String,
    avoid: Vec<String>,
) -> Answer<PatternMatch> {
    Ok(shared.manager.try_pattern(&repository, &tag, &pattern, &avoid))
}

#[tauri::command]
async fn inspect(
    shared: State<'_, Shared>,
    folder: String,
    name: String,
    selected_program: Option<String>,
) -> Answer<Inspected> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.inspect_program(&folder, &name, selected_program.as_deref())).await
}

#[tauri::command]
async fn find_program(shared: State<'_, Shared>, file: String) -> Answer<Candidate> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.find_program(&file)).await
}

#[tauri::command]
async fn find_apps(shared: State<'_, Shared>, folder: String) -> Answer<Vec<Candidate>> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.find_apps(&folder)).await
}

#[tauri::command]
async fn search(shared: State<'_, Shared>, name: String) -> Answer<Vec<Page>> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.search(&name)).await
}

#[tauri::command]
async fn add_app(shared: State<'_, Shared>, draft: Draft) -> Answer<String> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.add(draft)).await
}

#[tauri::command]
async fn install_app(shared: State<'_, Shared>, draft: Draft, shortcuts: Shortcuts) -> Answer<Option<Installed>> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.install_app(draft, shortcuts)).await
}

#[tauri::command]
async fn pick_program(shared: State<'_, Shared>, path: String) -> Answer<()> {
    shared.manager.pick_program(path);
    Ok(())
}

#[tauri::command]
async fn cancel_install(shared: State<'_, Shared>) -> Answer<()> {
    shared.manager.cancel_install();
    Ok(())
}

#[tauri::command]
async fn edit_app(
    app: AppHandle,
    shared: State<'_, Shared>,
    id: String,
    draft: Draft,
    post_update: Option<CommandSettings>,
) -> Answer<()> {
    let manager = Arc::clone(&shared.manager);
    apart(move || {
        manager.edit_app(&id, draft, post_update, |prompt| {
            app.dialog()
                .message(prompt)
                .title("Approve Post-Update Command?")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom("Approve Command".into(), "Cancel".into()))
                .blocking_show()
        })
    })
    .await
}

#[tauri::command]
async fn remove_app(shared: State<'_, Shared>, id: String) -> Answer<()> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.remove(&id)).await
}

#[tauri::command]
async fn skip_version(shared: State<'_, Shared>, id: String, skip: bool) -> Answer<()> {
    shared.manager.skip(&id, skip)
}

#[tauri::command]
async fn notes(shared: State<'_, Shared>, id: String) -> Answer<Vec<Notes>> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.notes(&id)).await
}

#[tauri::command]
async fn app_icon(shared: State<'_, Shared>, id: String) -> Answer<Option<String>> {
    let manager = Arc::clone(&shared.manager);
    apart(move || Ok(manager.icon(&id))).await
}

#[tauri::command]
async fn icons(shared: State<'_, Shared>, id: String) -> Answer<Icons> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.icons(&id)).await
}

#[tauri::command]
async fn choose_icon(shared: State<'_, Shared>, id: String, choice: IconChoice) -> Answer<()> {
    shared.manager.choose_icon(&id, choice)
}

#[tauri::command]
async fn choose_picture(shared: State<'_, Shared>, id: String, path: String) -> Answer<()> {
    let manager = Arc::clone(&shared.manager);
    apart(move || manager.choose_picture(&id, Path::new(&path))).await
}

#[tauri::command]
async fn history(shared: State<'_, Shared>) -> Answer<Vec<Entry>> {
    Ok(shared.manager.history())
}

#[tauri::command]
async fn update_app(shared: State<'_, Shared>, id: String, once: Option<UpdateType>) -> Answer<()> {
    shared.manager.update(&id, once)
}

#[tauri::command]
async fn update_all(shared: State<'_, Shared>) -> Answer<()> {
    shared.manager.update_all();
    Ok(())
}

#[tauri::command]
async fn restore_app(shared: State<'_, Shared>, id: String) -> Answer<()> {
    shared.manager.restore(&id)
}

#[tauri::command]
async fn cancel_update(shared: State<'_, Shared>, id: String) -> Answer<()> {
    shared.manager.cancel(&id);
    Ok(())
}

#[tauri::command]
async fn confirm_update(shared: State<'_, Shared>, id: String) -> Answer<()> {
    shared.manager.confirm(&id);
    Ok(())
}

#[tauri::command]
async fn ask_to_close_again(shared: State<'_, Shared>, id: String) -> Answer<()> {
    shared.manager.ask_again(&id);
    Ok(())
}

#[tauri::command]
async fn protect_folder(shared: State<'_, Shared>, id: String, path: String) -> Answer<()> {
    shared.manager.protect(&id, &path)
}

#[tauri::command]
async fn open_app(shared: State<'_, Shared>, id: String) -> Answer<()> {
    shared.manager.open_app(&id)
}

fn draft_of(shared: &Shared, id: &str) -> Answer<Draft> {
    let app = shared.manager.snapshot().apps.into_iter().find(|app| app.id == id);
    app.map(|app| app.draft).ok_or_else(|| "This app isn't in the library anymore.".into())
}

#[tauri::command]
async fn open_app_folder(app: AppHandle, shared: State<'_, Shared>, id: String) -> Answer<()> {
    let draft = draft_of(&shared, &id)?;
    let program = Path::new(&draft.folder).join(draft.program.replace('/', "\\"));
    app.opener().reveal_item_in_dir(program).map_err(|error| error.to_string())
}

#[tauri::command]
async fn open_app_page(app: AppHandle, shared: State<'_, Shared>, id: String) -> Answer<()> {
    let page = format!("https://github.com/{}/releases", draft_of(&shared, &id)?.repository);
    app.opener().open_url(page, None::<&str>).map_err(|error| error.to_string())
}

/// Links in release notes come from strangers, so only web pages are opened.
#[tauri::command]
async fn open_link(app: AppHandle, url: String) -> Answer<()> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("This link can't be opened.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|error| error.to_string())
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Waits for files being moved. An update cut short would be undone at the next start, but the app would be unusable
/// until then.
fn quit(app: &AppHandle, waits_for_installers: bool) {
    let shared = app.state::<Shared>();
    if shared.leaving.swap(true, Ordering::Relaxed) {
        return;
    }
    let (app, manager) = (app.clone(), Arc::clone(&shared.manager));
    thread::spawn(move || {
        if waits_for_installers {
            manager.hold_still();
        }
        while manager.is_replacing() {
            thread::sleep(Duration::from_millis(100));
        }
        app.exit(0);
    });
}

/// Quits, or asks first while an app's own installer is running: it goes on without Karakuri.
pub fn ask_to_quit(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let Some(name) = shared.manager.running_installer() else {
        return quit(app, false);
    };
    if shared.asking.swap(true, Ordering::Relaxed) {
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message(format!(
            "{name}'s installer is still running. If you quit now, Karakuri can't tell whether it worked, and {name} may be incomplete."
        ))
        .title(APP_NAME)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Quit Anyway".into(), "Keep Running".into()))
        .show(move |quits| {
            handle.state::<Shared>().asking.store(false, Ordering::Relaxed);
            if quits {
                quit(&handle, false);
            }
        });
}

/// While the user is elsewhere, unless they turned it off.
fn shows_on_desktop(app: &AppHandle) -> bool {
    let focused = app.get_webview_window("main").is_some_and(|window| window.is_focused().unwrap_or(false));
    !focused && app.try_state::<Shared>().is_some_and(|shared| shared.manager.settings().notify)
}

/// About Karakuri's own new version. The title bar already shows it in the window.
fn tell_about_itself(app: &AppHandle, title: String, message: &str) {
    if !shows_on_desktop(app) {
        return;
    }
    let id = "karakuri".to_owned();
    app.fuzen_notify(NotificationInput::info(title.clone(), message.to_owned()).with_target(id.clone(), "Settings"));
    let notice =
        Notice { tone: NotificationTone::Info, title, message: message.to_owned(), app: Some(id), on_desktop: true };
    let _ = app.emit("notice", notice);
}

fn on_event(app: &AppHandle, event: Event) {
    use NotificationTone::{Error, Info, Success, Warning};
    // The window already says so.
    let said_in_window = matches!(event, Event::Installed { .. });
    let command_warning = matches!(event, Event::CommandWarning { .. });
    let (tone, title, message, id) = match event {
        Event::Changed => {
            let _ = app.emit("changed", ());
            return;
        }
        Event::UpdatesFound { names } => {
            let title =
                if names.len() == 1 { "Update Available".into() } else { format!("{} Updates Available", names.len()) };
            (Info, title, names.join(", "), None)
        }
        Event::Installed { id, name } => {
            (Success, "App Installed".into(), format!("{name} is ready to use."), Some(id))
        }
        Event::NeedsReview { id, name } => (
            Info,
            "Review First Update".into(),
            format!("{name}'s new version is ready. Check what will change."),
            Some(id),
        ),
        Event::Blocked { id, name } => {
            (Warning, format!("{name} Is Still Open"), "Its update goes on once it's closed.".into(), Some(id))
        }
        Event::CommandWarning { id, name, message } => (
            Warning,
            format!("{name} Updated With a Warning"),
            format!("Post-update command: {message} The update was kept."),
            Some(format!("open:{id}")),
        ),
        Event::Finished { id, name, to, restored } => {
            let title = if restored { "Previous Version Restored" } else { "App Updated" };
            (Success, title.into(), format!("{name} is now {to}."), Some(id))
        }
        Event::Failed { id, name, message, interrupted } => {
            let title = if interrupted {
                format!("{name}'s Update Was Interrupted")
            } else {
                format!("Couldn't Update {name}")
            };
            (Error, title, message, Some(id))
        }
    };
    let on_desktop = shows_on_desktop(app);
    if on_desktop {
        let input = NotificationInput::info(title.clone(), message.clone())
            .with_tone(tone)
            .with_target(id.clone().unwrap_or_default(), if command_warning { "Open App" } else { "Library" });
        app.fuzen_notify(input);
    } else if said_in_window {
        return;
    }
    let _ = app.emit("notice", Notice { tone, title, message, app: id, on_desktop });
}

fn follow_updates(app: &AppHandle) {
    let handle = app.clone();
    app.listen_any("changed", move |_| {
        let snapshot = handle.state::<Shared>().manager.snapshot();
        let waiting = snapshot.apps.iter().filter(|app| app.status == Status::Update).count();
        tray::set_waiting(&handle, waiting);
    });
}

fn check_regularly(manager: Arc<Manager>) {
    thread::spawn(move || {
        // Windows may still be connecting when the app starts with it.
        thread::sleep(Duration::from_secs(5));
        loop {
            if manager.is_check_due() {
                manager.check();
            }
            thread::sleep(Duration::from_secs(60));
        }
    });
}

/// The setup program's way to close a copy that stays in the tray.
const CLOSE_THIS_COPY: &str = "--close-this-copy";

/// A run of the program that only asks the running copy to leave.
#[derive(Debug, Clone, PartialEq)]
enum QuitRequest {
    /// From a publishing script.
    Process(u32),
    /// From the setup program, which runs the copy it wants closed. Another copy may be the one that is open.
    Copy(String),
}

impl QuitRequest {
    fn read(arguments: &[String]) -> Option<Self> {
        if arguments.iter().any(|argument| argument == CLOSE_THIS_COPY) {
            return arguments.first().cloned().map(Self::Copy);
        }
        arguments
            .iter()
            .find_map(|argument| argument.strip_prefix("--quit-for-publish=")?.parse().ok())
            .map(Self::Process)
    }

    fn is_for(&self, pid: u32, program: &Path) -> bool {
        match self {
            Self::Process(asked) => *asked == pid,
            Self::Copy(asked) => normalize_comparable_path(Path::new(asked)) == normalize_comparable_path(program),
        }
    }

    fn is_for_this_copy(&self) -> bool {
        std::env::current_exe().is_ok_and(|program| self.is_for(std::process::id(), &program))
    }
}

pub fn run() {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.iter().any(|argument| argument == startup::BEFORE_UNINSTALL) {
        return startup::forget_this_copy();
    }
    let in_background = arguments.iter().any(|argument| argument == BACKGROUND);
    let only_quits = QuitRequest::read(&arguments).is_some();
    // Before the single instance looks: after an update, the old version may still be closing.
    tauri_plugin_fuzen_updater::handle_startup_args();

    if !IS_DEV_BUILD && !only_quits {
        data_folder::adopt_former();
    }

    let mut context = tauri::generate_context!();
    tauri_plugin_fuzen_dev::apply_channel(&mut context, IS_DEV_BUILD);
    let updates_itself = self_update::is_on(context.config());
    let running = self_update::Running::default();
    let started = running.clone();

    let mut builder = tauri::Builder::default();
    if IS_DEV_BUILD {
        builder = builder.plugin(tauri_plugin_fuzen_dev::init());
    }
    // The single instance comes first, so a second copy leaves before anything else starts.
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| match QuitRequest::read(&arguments) {
            Some(request) if request.is_for_this_copy() => quit(app, true),
            Some(_) => {}
            None => show_window(app),
        }))
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .with_denylist(&[OVERLAY_LABEL])
                .build(),
        )
        .plugin(tauri_plugin_autostart::Builder::new().arg(BACKGROUND).app_name(APP_NAME).build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fuzen_backdrop::init())
        .plugin(tauri_plugin_fuzen_title_bar::init())
        .plugin(
            tauri_plugin_fuzen_notifications::Builder::new()
                .app_identity(AppIdentity {
                    id: if IS_DEV_BUILD { "karakuri-dev" } else { "karakuri" }.to_owned(),
                    name: APP_NAME.to_owned(),
                    short_name: Some("KR".to_owned()),
                    icon_svg: Some(APP_ICON.to_owned()),
                })
                .build(),
        );
    self_update::register(builder, updates_itself, &running)
        .setup(move |app| {
            // The copy to close had already closed by itself.
            if only_quits {
                app.handle().exit(0);
                return Ok(());
            }
            // From the tray, it waits for the user instead of opening a window at sign-in.
            if updates_itself && !in_background && self_update::install_waiting(app.handle()) {
                // At once, since the window would ask for a library that isn't there.
                std::process::exit(0);
            }
            let handle = app.handle().clone();
            let store = Store::new(data_folder::resolve()?)?;
            let manager = Manager::new(
                store,
                Box::new(GitHub),
                data_folder::neighbor()?,
                Box::new(move |event| on_event(&handle, event)),
            )?;
            if !IS_DEV_BUILD {
                startup::rename(app.handle(), manager.settings().start_with_windows);
            }
            let settings = manager.settings();
            if settings.seen_version.is_none() {
                // The first start has no news.
                let seen_version = Some(app.package_info().version.to_string());
                let _ = manager.set_settings(Settings { seen_version, ..settings });
            }
            let _ = started.set(Arc::clone(&manager));
            app.handle().fuzen_updater_set_mode(self_update::mode(manager.settings().self_update));
            self_update::follow(app.handle(), Arc::clone(&manager));
            let clipboard = if manager.settings().watch_clipboard {
                match clipboard::Watcher::start(Arc::clone(&manager)) {
                    Ok(watcher) => Some(watcher),
                    Err(error) => {
                        eprintln!("{error}");
                        let _ = manager.set_settings(Settings { watch_clipboard: false, ..manager.settings() });
                        None
                    }
                }
            } else {
                None
            };
            app.manage(Shared {
                clipboard: std::sync::Mutex::new(clipboard),
                manager: Arc::clone(&manager),
                leaving: AtomicBool::new(false),
                asking: AtomicBool::new(false),
            });
            apply_theme(app.handle(), manager.settings().theme);
            tray::create(app.handle())?;
            follow_updates(app.handle());
            if !in_background && let Some(window) = app.get_webview_window("main") {
                tauri_plugin_fuzen_updater::show_window_on_startup(&window)?;
            }
            thread::spawn(move || {
                manager.recover_all();
                manager.resume_all();
                check_regularly(manager);
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                let app = window.app_handle();
                let shared = app.state::<Shared>();
                if shared.leaving.load(Ordering::Relaxed) {
                    return;
                }
                api.prevent_close();
                let _ = window.hide();
                if !shared.manager.settings().keep_in_tray {
                    ask_to_quit(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            snapshot,
            save_settings,
            dismiss_suggestions,
            show_theme,
            check,
            detect,
            try_pattern,
            inspect,
            find_apps,
            find_program,
            search,
            add_app,
            install_app,
            pick_program,
            cancel_install,
            edit_app,
            remove_app,
            skip_version,
            notes,
            app_icon,
            icons,
            choose_icon,
            choose_picture,
            history,
            update_app,
            update_all,
            restore_app,
            cancel_update,
            confirm_update,
            ask_to_close_again,
            protect_folder,
            open_app,
            open_app_folder,
            open_app_page,
            open_link,
        ])
        .build(context)
        .expect("error while building Karakuri")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.fuzen_clear_notifications();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(arguments: &[&str]) -> Option<QuitRequest> {
        QuitRequest::read(&arguments.iter().map(|&argument| argument.to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn a_setup_program_only_closes_the_copy_it_changes() {
        let request = read(&[r"D:\Apps\Karakuri\Karakuri.exe", CLOSE_THIS_COPY]).unwrap();
        assert!(request.is_for(1, Path::new(r"d:\apps\karakuri\karakuri.exe")));
        assert!(!request.is_for(1, Path::new(r"D:\Portable\Karakuri\Karakuri.exe")));
    }

    #[test]
    fn a_publishing_script_names_the_process() {
        let request = read(&["Karakuri.exe", "--quit-for-publish=42"]).unwrap();
        assert!(request.is_for(42, Path::new("Karakuri.exe")) && !request.is_for(43, Path::new("Karakuri.exe")));
        assert_eq!(read(&["Karakuri.exe", BACKGROUND]), None);
    }
}
