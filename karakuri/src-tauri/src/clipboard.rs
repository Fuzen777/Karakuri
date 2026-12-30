//! A message-only window receives new copies even while the main window is in the tray.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::{thread, time::Duration};

use updater_core::manager::Manager;
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardOwner, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, RemoveClipboardFormatListener,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HWND_MESSAGE, MSG, PostMessageW, WM_CLIPBOARDUPDATE, WM_NULL,
};
use windows::core::w;

pub struct Watcher {
    window: usize,
    active: Arc<AtomicBool>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        // Only the worker which created the window destroys it.
        unsafe {
            let _ = PostMessageW(Some(HWND(self.window as *mut _)), WM_NULL, Default::default(), Default::default());
        }
    }
}

impl Watcher {
    pub fn start(manager: Arc<Manager>) -> Result<Self, String> {
        let (send, receive) = mpsc::channel();
        let active = Arc::new(AtomicBool::new(true));
        let running = active.clone();
        let error = "Couldn't start watching the clipboard.";
        thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                // The window, message loop and clipboard handles all belong to this thread.
                unsafe {
                    let Ok(window) = CreateWindowExW(
                        Default::default(),
                        w!("STATIC"),
                        None,
                        Default::default(),
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        None,
                        None,
                    ) else {
                        return;
                    };
                    let formats = [
                        RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                        RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                        RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
                    ];
                    if formats.contains(&0) || AddClipboardFormatListener(window).is_err() {
                        let _ = DestroyWindow(window);
                        return;
                    }
                    let mut last = GetClipboardSequenceNumber();
                    if send.send(window.0 as usize).is_ok() {
                        let mut message = MSG::default();
                        while GetMessageW(&mut message, None, 0, 0).0 > 0 && running.load(Ordering::Acquire) {
                            if message.message != WM_CLIPBOARDUPDATE {
                                DispatchMessageW(&message);
                                continue;
                            }
                            if let Some(text) = copied_text(window, &mut last, formats)
                                && running.load(Ordering::Acquire)
                                && manager.suggest_copied_links(&text).is_err()
                            {
                                eprintln!("Couldn't save clipboard suggestions.");
                            }
                        }
                    }
                    let _ = RemoveClipboardFormatListener(window);
                    let _ = DestroyWindow(window);
                }
            })
            .map_err(|_| error)?;
        Ok(Self { window: receive.recv().map_err(|_| error)?, active })
    }
}

fn ours(window: HWND) -> bool {
    let mut process = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
    }
    process == std::process::id()
}

// A privacy flag that cannot be read is treated as an opt-out.
fn allows_history(bytes: &[u8]) -> bool {
    bytes.get(..4) == Some(&1u32.to_le_bytes())
}

fn copied_text(window: HWND, last: &mut u32, formats: [u32; 3]) -> Option<String> {
    const UNICODE_TEXT: u32 = 13;
    for _ in 0..5 {
        // Another program can briefly have the clipboard open when Windows posts the event.
        unsafe {
            if GetClipboardSequenceNumber() == *last {
                return None;
            }
            if OpenClipboard(Some(window)).is_ok() {
                *last = GetClipboardSequenceNumber();
                let [excluded, history, cloud] = formats;
                let available = |id| IsClipboardFormatAvailable(id).is_ok();
                let private = |id| available(id) && read_data(id, allows_history) != Some(true);
                // WebView can own a copy on behalf of the foreground Karakuri window.
                let text = if !available(UNICODE_TEXT)
                    || ours(GetForegroundWindow())
                    || GetClipboardOwner().is_ok_and(ours)
                    || available(excluded)
                    || private(history)
                    || private(cloud)
                {
                    None
                } else {
                    read_data(UNICODE_TEXT, decode).flatten()
                };
                let _ = CloseClipboard();
                return text;
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    None
}

/// Only called with the clipboard open and formats backed by global memory.
fn read_data<T>(format: u32, read: impl FnOnce(&[u8]) -> T) -> Option<T> {
    unsafe {
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let size = GlobalSize(memory);
        if size == 0 || size > 1024 * 1024 {
            return None;
        }
        let bytes = GlobalLock(memory).cast::<u8>();
        if bytes.is_null() {
            return None;
        }
        let result = read(std::slice::from_raw_parts(bytes, size));
        let _ = GlobalUnlock(memory);
        Some(result)
    }
}

fn decode(bytes: &[u8]) -> Option<String> {
    let units = bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes);
    let mut text = Vec::new();
    for unit in units {
        if unit == 0 {
            return String::from_utf16(&text).ok();
        }
        text.push(unit);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_permission_passes_a_present_privacy_flag() {
        assert!(allows_history(&1u32.to_le_bytes()));
        assert!(!allows_history(&0u32.to_le_bytes()));
        assert!(!allows_history(&[1]));
        assert!(!allows_history(&[]));
    }

    #[test]
    fn reads_only_terminated_unicode_text() {
        assert_eq!(decode(&[65, 0, 0, 0, 66, 0]).as_deref(), Some("A"));
        assert!(decode(&[65, 0]).is_none());
        assert!(decode(&[0, 216, 0, 0]).is_none());
    }
}
