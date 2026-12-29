//! Finding and closing the programs of an app's folder. Never by force, so nothing unsaved is lost.

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, WINDOW_EX_STYLE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub pid: u32,
    pub program: PathBuf,
}

fn program_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed before returning, and the buffer outlives the call.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; 32_768];
        let mut length = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
    }
}

fn all_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    // SAFETY: the snapshot is closed before returning, and the entry has its size set as Windows asks.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            pids.push(entry.th32ProcessID);
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    pids
}

fn comparable(path: &Path) -> PathBuf {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    PathBuf::from(real.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase())
}

/// Every program running from inside `folder`, leaving out this one. A program's own path finds that program alone.
pub fn running_in(folder: &Path) -> Vec<Running> {
    let folder = comparable(folder);
    all_pids()
        .into_iter()
        .filter(|pid| *pid != std::process::id())
        .filter_map(|pid| program_of(pid).map(|program| Running { pid, program }))
        .filter(|process| comparable(&process.program).starts_with(&folder))
        .collect()
}

/// Whether a visible window is one the user could close from the taskbar.
///
/// Tauri apps also have a helper window that counts as visible but is never seen. Closing it stops the app from
/// receiving events, so it never finishes quitting. Like the taskbar, this leaves such tool windows out.
fn is_app_window(has_owner: bool, style: WINDOW_EX_STYLE) -> bool {
    !has_owner && (!style.contains(WS_EX_TOOLWINDOW) || style.contains(WS_EX_APPWINDOW))
}

unsafe extern "system" fn close_window(window: HWND, pids: LPARAM) -> BOOL {
    // SAFETY: `pids` points to the list `ask_to_close` holds during the enumeration.
    unsafe {
        let pids = &*(pids.0 as *const Vec<u32>);
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let has_owner = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        if pids.contains(&pid) && IsWindowVisible(window).as_bool() && is_app_window(has_owner, style) {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    true.into()
}

/// Closes the windows of `processes` the way their close button would.
pub fn ask_to_close(processes: &[Running]) {
    let pids: Vec<u32> = processes.iter().map(|process| process.pid).collect();
    // SAFETY: `pids` outlives the enumeration, which ends before this returns.
    unsafe {
        let _ = EnumWindows(Some(close_window), LPARAM(&raw const pids as isize));
    }
}

/// `true` once nothing runs from `folder`. `keep_waiting` is asked between looks, so the user can give up.
pub fn wait_until_closed(folder: &Path, timeout: Duration, keep_waiting: &dyn Fn() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if running_in(folder).is_empty() {
            return true;
        }
        if Instant::now() >= deadline || !keep_waiting() {
            return false;
        }
        sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_the_user_could_close_are_closed() {
        // The styles of a real app's own window, then of its hidden helper window.
        assert!(is_app_window(false, WINDOW_EX_STYLE(0x0004_0110)));
        assert!(!is_app_window(false, WINDOW_EX_STYLE(0x0808_00a0)));
        assert!(!is_app_window(true, WINDOW_EX_STYLE(0)));
        assert!(is_app_window(false, WS_EX_TOOLWINDOW | WS_EX_APPWINDOW));
    }
}
