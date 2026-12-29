//! Releases that are a bare `.exe`: either the whole app, or something that installs it.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::error::{AtPath, EngineError, Result};
use crate::paths::join;
use crate::workspace::{Lock, Workspace};

/// What made an installer, which decides how it's run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    Inno,
    Nsis,
    /// A bundle made with the WiX Toolset.
    Wix,
    /// Not a program: a `.msi` file, which Windows Installer runs.
    Msi,
}

/// Which installer a program is, from what its maker leaves in the first part of the file. `None` when it isn't one.
pub fn installer_maker(program: &Path) -> Result<Option<Maker>> {
    const LOOKED_AT: u64 = 8 * 1024 * 1024;
    let mut start = Vec::new();
    File::open(program).at(program)?.take(LOOKED_AT).read_to_end(&mut start).at(program)?;
    if start.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return Ok(Some(Maker::Msi));
    }
    if !start.starts_with(b"MZ") {
        return Err(EngineError::BadArchive("it isn't a Windows program".into()));
    }
    let has = |mark: &[u8]| start.windows(mark.len()).any(|part| part == mark);
    // The names in their manifests, written as only a manifest would.
    let maker = if has(br#"name="JR.Inno.Setup""#) {
        Some(Maker::Inno)
    } else if has(br#"name="Nullsoft.NSIS.exehead""#) {
        Some(Maker::Nsis)
    } else if start[..start.len().min(4096)].windows(8).any(|part| part == b".wixburn") {
        Some(Maker::Wix)
    } else {
        None
    };
    Ok(maker)
}

/// Puts a downloaded program into the staging folder, under the name the app's program already has.
///
/// Refused while an earlier update is unfinished, for the same reason as [`crate::archive::Contents::unpack`].
pub fn stage(workspace: &Workspace, _lock: &Lock, program: &str) -> Result<()> {
    if workspace.journal().exists() {
        return Err(EngineError::Unfinished);
    }
    let download = workspace.download();
    if installer_maker(&download)?.is_some() {
        return Err(EngineError::IsInstaller);
    }
    let staging = workspace.staging();
    if staging.exists() {
        fs::remove_dir_all(&staging).at(&staging)?;
    }
    let target = join(&staging, program);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).at(parent)?;
    }
    fs::copy(&download, &target).at(&target)?;
    // A power cut must not leave a file that is there but empty.
    File::options().write(true).open(&target).at(&target)?.sync_all().at(&target)
}
