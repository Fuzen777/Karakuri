//! What starts with Windows, outside of what the autostart plugin does.

use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use windows_registry::CURRENT_USER;

use crate::APP_NAME;

/// Run by the uninstaller, before the files go.
pub const BEFORE_UNINSTALL: &str = "--before-uninstall";

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Windows remembers that the user turned an entry off in Task Manager.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The entry from when Karakuri was called Apps Updater starts a program that's gone by now.
pub fn rename(app: &AppHandle, starts: bool) {
    let Ok(entries) = CURRENT_USER.options().read().write().open(RUN) else {
        return;
    };
    let former = "Apps Updater";
    if entries.get_string(former).is_ok() && (!starts || app.autolaunch().enable().is_ok()) {
        let _ = entries.remove_value(former);
    }
}

/// Removes the entry that starts this copy. One that starts another copy stays.
pub fn forget_this_copy() {
    let Ok(program) = std::env::current_exe() else { return };
    let Ok(entries) = CURRENT_USER.options().read().write().open(RUN) else {
        return;
    };
    let starts_this_copy =
        entries.get_string(APP_NAME).is_ok_and(|command| starts(&command, &program.display().to_string()));
    if starts_this_copy {
        let _ = entries.remove_value(APP_NAME);
        if let Ok(approved) = CURRENT_USER.options().read().write().open(APPROVED) {
            let _ = approved.remove_value(APP_NAME);
        }
    }
}

fn starts(command: &str, program: &str) -> bool {
    let command = command.trim_start().trim_start_matches('"').to_lowercase();
    command.strip_prefix(&program.to_lowercase()).is_some_and(|rest| rest.is_empty() || rest.starts_with(['"', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_entry_of_this_copy_is_its_own() {
        let program = r"C:\Users\Someone\AppData\Local\Karakuri\Karakuri.exe";
        assert!(starts(&format!("{program} --background"), program));
        assert!(starts(&format!("\"{}\" --background", program.to_uppercase()), program));
        assert!(!starts(r"D:\Portable\Karakuri\Karakuri.exe --background", program));
        assert!(!starts(&format!("{program}.old"), program));
    }
}
