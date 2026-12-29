//! Reading a program's version, and starting it.

use std::path::Path;

use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::core::HSTRING;

/// The version shown in the file's properties.
pub fn version(program: &Path) -> Option<String> {
    let path = HSTRING::from(program.as_os_str());
    // SAFETY: the buffer has the size Windows asked for and outlives every pointer read from it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |name: &str| {
            let (mut value, mut length) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(name), &mut value, &mut length)
                .as_bool()
                .then_some((value, length))
                .filter(|(value, length)| !value.is_null() && *length > 0)
        };
        let mut languages = vec![(0x0409u16, 0x04b0u16), (0x0409, 0x04e4), (0, 0x04b0)];
        if let Some((value, length)) = query("\\VarFileInfo\\Translation")
            && length >= 4
        {
            let words = std::slice::from_raw_parts(value.cast::<u16>(), 2);
            languages.insert(0, (words[0], words[1]));
        }
        for (language, code_page) in languages {
            for name in ["ProductVersion", "FileVersion"] {
                if let Some((value, length)) =
                    query(&format!("\\StringFileInfo\\{language:04x}{code_page:04x}\\{name}"))
                {
                    let text =
                        String::from_utf16_lossy(std::slice::from_raw_parts(value.cast::<u16>(), length as usize));
                    let text = text.trim_end_matches('\0').trim().to_owned();
                    if text.chars().any(|c| c.is_ascii_digit()) {
                        return Some(text);
                    }
                }
            }
        }
        None
    }
}

/// Opens a program as if from its own folder.
pub fn open(program: &Path) -> std::io::Result<()> {
    let mut command = std::process::Command::new(program);
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command.spawn().map(drop)
}
