//! The tray icon, which keeps the checks going while the window is closed.

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::{APP_NAME, Shared, ask_to_quit, show_window};

const ID: &str = "tray";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id("open", format!("Open {APP_NAME}")).build(app)?;
    let check = MenuItemBuilder::with_id("check", "Check for Updates").build(app)?;
    let leave = MenuItemBuilder::with_id("quit", "Quit").build(app)?;
    let menu = MenuBuilder::new(app).items(&[&open, &check]).separator().item(&leave).build()?;
    let mut tray = TrayIconBuilder::with_id(ID).tooltip(APP_NAME).menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id().as_ref() {
        "open" => show_window(app),
        "check" => {
            let manager = app.state::<Shared>().manager.clone();
            std::thread::spawn(move || manager.check());
        }
        "quit" => ask_to_quit(app),
        _ => {}
    })
    .on_tray_icon_event(|tray, event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            show_window(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

pub fn set_waiting(app: &AppHandle, waiting: usize) {
    if let Some(tray) = app.tray_by_id(ID) {
        let text = match waiting {
            0 => APP_NAME.to_owned(),
            1 => format!("{APP_NAME}: 1 update available"),
            _ => format!("{APP_NAME}: {waiting} updates available"),
        };
        let _ = tray.set_tooltip(Some(text));
    }
}
