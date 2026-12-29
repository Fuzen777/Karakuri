//! Where the library is kept: beside the program in a portable copy, otherwise in the user's local app data.

use std::path::{Path, PathBuf};

use fuzen_launch::meta::{self, DATA_FOLDER_NAME, DataLocationKind};
use updater_core::neighbor::Neighbor;

const IDENTIFIER: &str = "io.github.fuzen777.karakuri";
/// From when Karakuri was called Apps Updater.
const FORMER_IDENTIFIER: &str = "io.github.fuzen777.apps-updater";

fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?;
    is_portable(root).then(|| root.to_path_buf())
}

fn is_portable(root: &Path) -> bool {
    match meta::read_meta(root).ok().flatten().and_then(|meta| meta.data_location) {
        Some(DataLocationKind::Local) => true,
        Some(DataLocationKind::AppData) => false,
        None => root.join(DATA_FOLDER_NAME).is_dir(),
    }
}

/// Brings along what the app kept under its former name. The old files stay where they are.
pub fn adopt_former() {
    let copy = |parent: PathBuf, names: &[&str]| {
        let (former, current) = (parent.join(FORMER_IDENTIFIER), parent.join(IDENTIFIER));
        for name in names {
            let (from, to) = (former.join(name), current.join(name));
            if from.is_file() && !to.exists() && std::fs::create_dir_all(&current).is_ok() {
                let _ = std::fs::copy(from, to);
            }
        }
    };
    if let Some(roaming) = std::env::var_os("APPDATA") {
        copy(roaming.into(), &[".window-state.json"]);
    }
    if let (None, Ok(local)) = (portable_root(), meta::local_app_data_dir()) {
        copy(local, &["library.json", "releases.json"]);
    }
}

/// Where Karakuri keeps its own new version until it's installed.
pub fn updates() -> std::io::Result<PathBuf> {
    Ok(resolve()?.join("updates"))
}

/// Always in the same place, whichever copy of Karakuri asks.
pub fn neighbor() -> std::io::Result<Neighbor> {
    let list = meta::local_app_data_dir()?.join(IDENTIFIER).join("tracked-apps.json");
    Ok(if crate::IS_DEV_BUILD { Neighbor::Dev { list } } else { Neighbor::Daily { list, data: resolve()? } })
}

/// Every copy of Karakuri Dev shares one library, apart from the daily one. Tests can bring their own.
pub fn resolve() -> std::io::Result<PathBuf> {
    if crate::IS_DEV_BUILD {
        if let Some(folder) = std::env::var_os("KARAKURI_DATA").filter(|folder| !folder.is_empty()) {
            return Ok(folder.into());
        }
        return Ok(meta::local_app_data_dir()?.join(format!("{IDENTIFIER}.dev")));
    }
    match portable_root() {
        Some(root) => Ok(root.join(DATA_FOLDER_NAME)),
        None => Ok(meta::local_app_data_dir()?.join(IDENTIFIER)),
    }
}
