//! Optional, explicitly approved commands. Only Edit App can grant permission.

use crate::folder;
use crate::model::Draft;
use crate::neighbor::Neighbor;
use serde::{Deserialize, Serialize};
use std::path::Path;
use update_engine::paths::join;

#[cfg(windows)]
mod windows;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandSettings {
    pub executable: String,
    pub arguments: Vec<String>,
    pub directory: Option<String>,
    pub timeout_seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCommand {
    pub settings: CommandSettings,
    #[serde(default)]
    proof: String,
    #[serde(skip)]
    pub(crate) approved: bool,
}

/// Saved before launch. Recovery records an interrupted command and never starts it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub from: String,
    pub history_length: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub problem: Option<String>,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

impl CommandResult {
    pub(crate) fn failed(problem: impl Into<String>) -> Self {
        Self { problem: Some(problem.into()), ..Self::default() }
    }
}

impl CommandSettings {
    fn directory<'a>(&'a self, draft: &'a Draft) -> &'a str {
        self.directory.as_deref().unwrap_or(&draft.folder)
    }

    fn validate(&self, draft: &Draft, neighbor: &Neighbor) -> Result<(), String> {
        if !(1..=300).contains(&self.timeout_seconds) {
            return Err("Choose a timeout between 1 and 300 seconds.".into());
        }
        let app = Path::new(&draft.folder);
        let executable = Path::new(&self.executable);
        let directory = Path::new(self.directory(draft));
        neighbor.check(app, None)?;
        if !executable.is_absolute() || !executable.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
            return Err("Choose an executable (.exe) with its full path.".into());
        }
        if !directory.is_absolute() {
            return Err("Choose a full path for the working folder.".into());
        }
        // Check the paths we know. The approved program itself runs with the user's permissions.
        let check = |path: &Path| -> Result<(), String> {
            neighbor.check(path, None)?;
            if draft.protected.iter().any(|name| folder::inside(path, &join(app, name))) {
                return Err("The command refers to a protected path.".into());
            }
            Ok(())
        };
        check(executable)?;
        check(directory)?;
        for argument in &self.arguments {
            if argument.contains('\0') {
                return Err("A command argument contains a null character.".into());
            }
            let path = Path::new(argument);
            if path.is_absolute() {
                check(path)?;
            } else if !argument.is_empty() && directory.join(path).exists() {
                check(&directory.join(path))?;
            }
        }
        Ok(())
    }

    fn binding(&self, id: &str, draft: &Draft, neighbor: &Neighbor) -> Vec<u8> {
        let dev = matches!(neighbor, Neighbor::Dev { .. });
        serde_json::to_vec(&("Karakuri post-update v1", dev, id, &draft.repository, &draft.folder, self)).unwrap()
    }

    fn prompt(&self, draft: &Draft) -> String {
        let arguments = self
            .arguments
            .iter()
            .enumerate()
            .map(|(index, value)| format!("Argument {}: {}", index + 1, serde_json::to_string(value).unwrap()))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "Run this after successful archive or program updates for {}?\n\nProgram: {}\n{}\nWorking folder: {}\nTimeout: {} seconds\n\nThis command runs with your Windows permissions. It can change protected files and other apps. Only approve programs and scripts you trust. Arguments are saved in the library. Output is kept in update history.",
            draft.repository,
            self.executable,
            arguments,
            self.directory(draft),
            self.timeout_seconds
        )
    }
}

impl SavedCommand {
    pub(crate) fn verify(&mut self, id: &str, draft: &Draft, neighbor: &Neighbor) {
        #[cfg(windows)]
        {
            self.approved = windows::matches_proof(&self.proof, &self.settings.binding(id, draft, neighbor));
        }
    }

    pub(crate) fn approve(
        settings: CommandSettings,
        previous: Option<Self>,
        id: &str,
        draft: &Draft,
        neighbor: &Neighbor,
        confirm: impl FnOnce(String) -> bool,
    ) -> Result<Self, String> {
        settings.validate(draft, neighbor)?;
        if let Some(mut known) = previous.filter(|known| known.settings == settings) {
            known.verify(id, draft, neighbor);
            if known.approved {
                return Ok(known);
            }
        }
        if !Path::new(&settings.executable).is_file() || !Path::new(settings.directory(draft)).is_dir() {
            return Err("Choose an existing program and working folder.".into());
        }
        if !confirm(settings.prompt(draft)) {
            return Err("The command was not approved. No changes were saved.".into());
        }
        #[cfg(windows)]
        {
            let proof = windows::protect(&settings.binding(id, draft, neighbor))
                .ok_or("Windows couldn't save your approval.")?;
            Ok(Self { settings, proof, approved: true })
        }
        #[cfg(not(windows))]
        Err("Post-update commands require Windows.".into())
    }

    pub(crate) fn run(&self, id: &str, draft: &Draft, neighbor: &Neighbor) -> CommandResult {
        let mut current = self.clone();
        current.verify(id, draft, neighbor);
        if !current.approved {
            return CommandResult::failed("Approve the command on this PC in Edit App.");
        }
        if let Err(problem) = self.settings.validate(draft, neighbor) {
            return CommandResult::failed(problem);
        }
        #[cfg(windows)]
        return windows::run(&self.settings, self.settings.directory(draft));
        #[cfg(not(windows))]
        CommandResult::failed("Post-update commands require Windows.")
    }
}
