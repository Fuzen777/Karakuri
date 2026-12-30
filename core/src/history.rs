//! Every update that ended, for good. One line of JSON each, only ever added to.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    Updated,
    Restored,
    /// `from` is still the installed version then.
    Failed {
        message: String,
        restoring: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Seconds since 1970.
    pub at: u64,
    /// Its place in the library. `None` once shown when the app is gone.
    pub app: Option<String>,
    pub name: String,
    pub repository: String,
    pub from: String,
    pub to: String,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<crate::post_update::CommandResult>,
}

#[derive(Debug, Default)]
pub struct History {
    file: PathBuf,
    /// Oldest first.
    entries: Vec<Entry>,
    ends_cut: bool,
}

impl History {
    /// A line that can't be read, such as one cut short by a power cut, is left out and never costs the others.
    pub fn open(file: PathBuf) -> Self {
        let text = fs::read(&file).unwrap_or_default();
        let entries = text.split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect();
        Self { file, entries, ends_cut: text.last().is_some_and(|byte| *byte != b'\n') }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn add(&mut self, entry: Entry) -> io::Result<()> {
        let mut line = if self.ends_cut { vec![b'\n'] } else { Vec::new() };
        line.extend(serde_json::to_vec(&entry)?);
        line.push(b'\n');
        self.entries.push(entry);
        let mut file = OpenOptions::new().create(true).append(true).open(&self.file)?;
        file.write_all(&line)?;
        self.ends_cut = false;
        file.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_line_costs_only_itself() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("history.jsonl");
        let entry = |to: &str| Entry {
            at: 1,
            app: Some("1".into()),
            name: "App".into(),
            repository: "someone/app".into(),
            from: "v1".into(),
            to: to.into(),
            outcome: Outcome::Updated,
            command: None,
        };
        History::open(file.clone()).add(entry("v2")).unwrap();
        let whole = fs::read(&file).unwrap();
        fs::write(&file, [&whole[..], &whole[..20]].concat()).unwrap();
        let mut history = History::open(file.clone());
        assert_eq!(history.entries(), [entry("v2")]);
        history.add(entry("v3")).unwrap();
        assert_eq!(History::open(file).entries(), [entry("v2"), entry("v3")]);
    }
}
