//! Running an app's own installer. What it does to the app's folder is up to it, so there is nothing here to undo.

use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

use crate::error::{EngineError, Result};
use crate::executable::Maker;

/// Programs whose version is only final a moment after their installer ends are looked at again for this long.
pub const SETTLES_WITHIN: Duration = Duration::from_secs(10);

/// Whether an installer runs without a window of its own to click through.
pub fn is_silent(maker: Option<Maker>) -> bool {
    matches!(maker, Some(Maker::Inno | Maker::Nsis | Maker::Msi))
}

/// Runs an installer and waits for it to end. Windows asks for permission by itself when the installer needs it.
pub fn run(file: &Path, maker: Option<Maker>) -> Result<()> {
    let (program, arguments) = match maker {
        // Not entirely silent: without any window, Windows couldn't ask for permission.
        Some(Maker::Msi) => {
            let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            let msiexec = Path::new(&windows).join("System32").join("msiexec.exe");
            (msiexec, format!("/i \"{}\" /passive /norestart", file.display()))
        }
        // The app was asked to close before, and is never forced to.
        Some(Maker::Inno) => {
            (file.to_path_buf(), "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /SP-".into())
        }
        Some(Maker::Nsis) => (file.to_path_buf(), "/S".into()),
        Some(Maker::Wix) | None => (file.to_path_buf(), String::new()),
    };
    match start_and_wait(&program, &arguments).map_err(|error| EngineError::io(file, error.into()))? {
        // Windows Installer adds two that mean it worked and wants a restart.
        Some(0 | 1641 | 3010) => Ok(()),
        // Permission refused, or the user stopped Windows Installer.
        None => Err(EngineError::Cancelled),
        Some(1602) if maker == Some(Maker::Msi) => Err(EngineError::Cancelled),
        Some(code) => Err(EngineError::InstallerFailed(code)),
    }
}

/// The exit code, or `None` when the user didn't let it start.
fn start_and_wait(program: &Path, arguments: &str) -> windows::core::Result<Option<u32>> {
    let (file, parameters) = (HSTRING::from(program.as_os_str()), HSTRING::from(arguments));
    let folder = HSTRING::from(program.parent().unwrap_or(program).as_os_str());
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the texts outlive the call, the process handle is closed once, and COM is left as often as entered.
    unsafe {
        let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let started = ShellExecuteExW(&mut request);
        if entered {
            CoUninitialize();
        }
        if let Err(error) = started {
            return if error.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(error) };
        }
        let mut code = 0;
        let ended = WaitForSingleObject(request.hProcess, INFINITE);
        let known = if ended == WAIT_OBJECT_0 {
            GetExitCodeProcess(request.hProcess, &mut code)
        } else {
            Err(windows::core::Error::from_thread())
        };
        let _ = CloseHandle(request.hProcess);
        known.map(|()| Some(code))
    }
}
