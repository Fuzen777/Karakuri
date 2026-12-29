//! Karakuri's own updates, through the updater every Fuzen app shares.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde::Deserialize;
use tauri::{AppHandle, Config, Listener, Wry};
use tauri_plugin_fuzen_updater::{
    Builder, PortableSwapConfig, STATE_EVENT, UpdateMode, UpdaterPhase, apply_staged_on_startup,
};
use updater_core::manager::Manager;
use updater_core::model::SelfUpdate;

use crate::{IS_DEV_BUILD, data_folder, tell_about_itself};

/// The updater is set up before there is a manager.
pub type Running = Arc<OnceLock<Arc<Manager>>>;

/// Without a public key, no update could be trusted. Karakuri Dev never updates itself.
pub fn is_on(config: &Config) -> bool {
    let updater = config.plugins.0.get("updater");
    let key = updater.and_then(|updater| updater.get("pubkey")).and_then(|key| key.as_str());
    !IS_DEV_BUILD && key.is_some_and(|key| !key.is_empty())
}

pub fn mode(chosen: SelfUpdate) -> UpdateMode {
    match chosen {
        SelfUpdate::Manual => UpdateMode::Manual,
        SelfUpdate::Notify => UpdateMode::Notify,
        SelfUpdate::Download => UpdateMode::Download,
        SelfUpdate::Auto => UpdateMode::Auto,
    }
}

/// `updates_itself` false still registers it, turned off, so the window can ask about it.
pub fn register(builder: tauri::Builder<Wry>, updates_itself: bool, running: &Running) -> tauri::Builder<Wry> {
    let (busy, leaving) = (Arc::clone(running), Arc::clone(running));
    let mut updater = Builder::new()
        .dev_build(!updates_itself)
        .is_busy(move || busy.get().is_some_and(|manager| manager.is_working()))
        // Another app's files must never be left half replaced because Karakuri replaces its own.
        .on_before_exit(move || {
            if let Some(manager) = leaving.get() {
                manager.hold_still();
            }
        });
    if let Ok(folder) = data_folder::updates() {
        updater = updater.updates_dir(folder);
    }
    updater.register(builder)
}

/// Installs a version that was downloaded and not installed yet. `true` when this process has to leave for it.
pub fn install_waiting(app: &AppHandle) -> bool {
    let (Ok(folder), Ok(program)) = (data_folder::updates(), std::env::current_exe()) else {
        return false;
    };
    let Some(root) = program.parent() else { return false };
    let kind = tauri_plugin_fuzen_updater::detect_copy_kind(root, &[]);
    let version = app.package_info().version.to_string();
    apply_staged_on_startup(&folder, &program, &version, kind, &PortableSwapConfig::default())
}

/// The part of the updater's state that matters here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    phase: UpdaterPhase,
    mode: UpdateMode,
    target_version: Option<String>,
}

/// Karakuri mostly runs in the tray, so it tells about its new version outside the window too, once per version.
pub fn follow(app: &AppHandle, manager: Arc<Manager>) {
    let told = Mutex::new(None);
    let handle = app.clone();
    app.listen_any(STATE_EVENT, move |event| {
        let Ok(state) = serde_json::from_str::<State>(event.payload()) else { return };
        if state.phase == UpdaterPhase::Failed {
            // Karakuri stays open, so the updates that waited for it go on.
            manager.let_go();
        }
        let message = match (state.phase, state.mode) {
            (UpdaterPhase::Available, UpdateMode::Notify) => "Open Settings to see what's new and install it.",
            (UpdaterPhase::Ready, UpdateMode::Download) => {
                "It's downloaded. Restart Karakuri from Settings to install it."
            }
            _ => return,
        };
        let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(version) = state.target_version.filter(|version| told.as_ref() != Some(version)) {
            tell_about_itself(&handle, format!("Karakuri {version} Is Out"), message);
            *told = Some(version);
        }
    });
}
