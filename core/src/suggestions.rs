//! Only repository names cross into the library. Looking at copied links never contacts GitHub.

use std::collections::HashSet;
use update_engine::release::parse_repository;

use crate::manager::{Manager, lock};

fn repository(link: &str) -> Option<String> {
    let (scheme, address) = link.split_once("://")?;
    let (host, path) = address.split_once('/')?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || !(host.eq_ignore_ascii_case("github.com") || host.eq_ignore_ascii_case("www.github.com"))
        || link.contains(['<', '>', '"', '\\'])
    {
        return None;
    }
    let repository = parse_repository(&format!("https://github.com/{path}"))?;
    let (owner, name) = repository.split_once('/')?;
    // GitHub also has paths such as /orgs/name and /settings/profile.
    if owner.len() > 39
        || name.len() > 100
        || owner.starts_with('-')
        || owner.ends_with('-')
        || !owner.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        || matches!(
            owner.to_ascii_lowercase().as_str(),
            "orgs"
                | "users"
                | "settings"
                | "topics"
                | "sponsors"
                | "features"
                | "collections"
                | "marketplace"
                | "login"
                | "search"
                | "notifications"
                | "explore"
                | "issues"
                | "pulls"
                | "user-attachments"
                | "apps"
                | "account"
                | "new"
        )
    {
        return None;
    }
    Some(repository)
}

impl Manager {
    pub fn suggest_copied_links(&self, text: &str) -> Result<(), String> {
        if !lock(&self.library).settings.watch_clipboard {
            return Ok(());
        }
        let Some(names) = text.split_whitespace().map(repository).collect::<Option<Vec<_>>>() else {
            return Ok(());
        };
        if names.is_empty() {
            return Ok(());
        }
        self.edit(|library| {
            if !library.settings.watch_clipboard {
                return;
            }
            let mut known: HashSet<_> = library
                .apps
                .iter()
                .map(|app| &app.draft.repository)
                .chain(&library.suggestions)
                .map(|name| name.to_ascii_lowercase())
                .collect();
            library.suggestions.extend(names.into_iter().filter(|name| known.insert(name.to_ascii_lowercase())));
        })
    }

    pub fn dismiss_suggestions(&self, names: &[String]) -> Result<(), String> {
        self.edit(|library| library.suggestions.retain(|name| !names.contains(name)))
    }
}
