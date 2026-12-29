//! Shortcuts to installed apps, in the Start Menu and on the desktop.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    StartMenu,
    Desktop,
}

fn folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: the text belongs to the caller, and is copied before it's freed.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = text.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        Ok(path?)
    }
}

/// What Windows doesn't take in a file's name is left out.
pub fn file_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    kept.trim_matches(['.', ' ']).to_owned()
}

/// Never replaces another file: with one of that name there already, the new one gets a number.
pub fn create(place: Place, name: &str, program: &Path) -> Result<()> {
    let folder = folder(match place {
        Place::StartMenu => &FOLDERID_Programs,
        Place::Desktop => &FOLDERID_Desktop,
    })?;
    create_in(&folder, name, program).map(drop)
}

pub fn create_in(folder: &Path, name: &str, program: &Path) -> Result<PathBuf> {
    let name = file_name(name);
    let link = std::iter::once(format!("{name}.lnk"))
        .chain((2..).map(|number| format!("{name} ({number}).lnk")))
        .map(|name| folder.join(name))
        .find(|path| !path.exists())
        .unwrap_or_default();
    // SAFETY: COM is left as many times as it was entered, after every object made here is gone.
    unsafe {
        let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let made = write(&link, program);
        if entered {
            CoUninitialize();
        }
        made?;
    }
    Ok(link)
}

/// # Safety
/// COM must be ready on this thread.
unsafe fn write(link: &Path, program: &Path) -> Result<()> {
    // SAFETY: every text outlives the call it's given to.
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut.SetPath(&HSTRING::from(program.as_os_str()))?;
        if let Some(folder) = program.parent() {
            shortcut.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
        }
        shortcut.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_os_str()), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_shortcuts_without_replacing_any() {
        let temp = tempfile::tempdir().unwrap();
        let program = Path::new(r"C:\Windows\explorer.exe");
        let first = create_in(temp.path(), "My: App?", program).unwrap();
        let second = create_in(temp.path(), "My: App?", program).unwrap();
        assert_eq!(first.file_name().unwrap(), "My App.lnk");
        assert_eq!(second.file_name().unwrap(), "My App (2).lnk");
        let bytes = std::fs::read(first).unwrap();
        let wide: Vec<u8> = "explorer.exe".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(bytes.windows(wide.len()).any(|part| part.eq_ignore_ascii_case(&wide)));
    }
}
