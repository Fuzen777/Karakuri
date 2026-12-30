//! Looking through a folder of apps for the ones that come from GitHub.
//!
//! Only reads, and never goes online. What it finds are suggestions: the user decides what's added.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use memchr::memmem;
use serde::Serialize;
use update_engine::paths::join;
use update_engine::release::parse_repository;

use crate::folder;

/// Texts such as a readme or a license are far smaller.
const MAX_TEXT: u64 = 1024 * 1024;
const MAX_TEXTS: usize = 40;
/// An app with a whole browser inside takes about 200 MB.
const MAX_PROGRAM: u64 = 400 * 1024 * 1024;
const LINK: &str = "github.com/";
/// How a program asks GitHub about a repository: `api.github.com/repos/owner/app`.
const API: &str = "github.com/repos/";
/// GitHub's own pages, which look like an owner's.
const NOT_OWNERS: [&str; 9] =
    ["sponsors", "orgs", "users", "features", "topics", "marketplace", "apps", "settings", "user-attachments"];
/// Names of repositories that say nothing without their owner's.
const PLAIN_NAMES: [&str; 5] = ["desktop", "app", "client", "releases", "windows"];

/// An app's folder, and what it says about where the app comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub folder: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_program: Option<String>,
    pub name: String,
    pub repository: Option<String>,
    /// Whether the page is the app's own, as far as can be told. Links may also lead to a library the app uses.
    pub is_sure: bool,
}

/// The apps in the folders right inside `root`, leaving out those `is_taken` knows.
pub fn find(root: &Path, is_taken: &(dyn Fn(&Path) -> bool + Sync)) -> Result<Vec<Candidate>, String> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("This folder doesn't exist.".into());
    }
    let folders: Vec<_> = folder::folders_in(root)
        .into_iter()
        .map(|name| (root.join(&name), name))
        .filter(|(path, _)| folder::check(path).is_ok() && !is_taken(path))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut found = Vec::new();
        while let Some((path, name)) = folders.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            if let Some(program) = folder::programs(path, &plain_name(name)).first() {
                found.push(look(path, name, program, false));
            }
        }
        found
    };
    let mut found: Vec<Candidate> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap_or_default()).collect()
    });
    found.sort_by_cached_key(|app| (!app.is_sure, app.repository.is_none(), app.name.to_lowercase()));
    Ok(found)
}

/// Use only the chosen executable, even if another program ranks higher in this folder.
pub fn find_program(file: &Path, is_taken: &dyn Fn(&Path) -> bool) -> Result<Candidate, String> {
    let invalid = "Choose an existing .exe file in the app's own folder.";
    let path = file.parent().ok_or(invalid)?;
    folder::check(path)?;
    if is_taken(path) {
        return Err("This folder is already in a library.".into());
    }
    let program = file.file_name().and_then(|name| name.to_str()).ok_or(invalid)?;
    if !file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || !fs::symlink_metadata(file).is_ok_and(|entry| entry.is_file())
    {
        return Err(invalid.into());
    }
    let name = path.file_name().and_then(|name| name.to_str()).ok_or(invalid)?;
    Ok(look(path, name, program, true))
}

fn look(path: &Path, folder_name: &str, program: &str, selected: bool) -> Candidate {
    let name = plain_name(folder_name);
    // Of a program further inside, the folder may hold several.
    let stem = if program.contains('/') { "" } else { program.rsplit_once('.').map_or(program, |(stem, _)| stem) };
    let names = [folder_name, &name, stem];
    let (repository, is_sure) = match updater_page(path) {
        Some(page) => (Some(page), true),
        None => {
            let from_texts = judge(&links_in_texts(path), &names);
            match from_texts {
                Some((page, true)) => (Some(page), true),
                _ => match judge(&links_in_program(&join(path, program)), &names).or(from_texts) {
                    Some((page, is_sure)) => (Some(page), is_sure),
                    None => (None, false),
                },
            }
        }
    };
    Candidate {
        folder: path.to_string_lossy().into_owned(),
        name,
        repository,
        is_sure,
        selected_program: selected.then(|| program.to_owned()),
    }
}

/// `Publisher.App`, as WinGet names folders, without its publisher.
fn plain_name(folder: &str) -> String {
    match folder.split_once('.') {
        Some((publisher, app))
            if !folder.contains(' ') && app.starts_with(|c: char| c.is_alphabetic()) && !publisher.is_empty() =>
        {
            app.to_owned()
        }
        _ => folder.to_owned(),
    }
}

/// Apps made with Electron say where their updates come from.
fn updater_page(folder: &Path) -> Option<String> {
    let own = [folder.to_path_buf()];
    let inner = folder::folders_in(folder).into_iter().map(|name| folder.join(name));
    own.into_iter().chain(inner).find_map(|root| {
        let text = read_text(&root.join("resources").join("app-update.yml"))?;
        let value = |key: &str| {
            text.lines().find_map(|line| {
                let (found, value) = line.split_once(':')?;
                (found.trim() == key).then(|| value.trim().trim_matches(['"', '\'']).to_owned())
            })
        };
        if value("provider")? != "github" {
            return None;
        }
        parse_repository(&format!("{}/{}", value("owner")?, value("repo")?))
    })
}

fn read_text(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_TEXT).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// How often each repository is linked, and how often one of its releases is.
type Links = HashMap<String, (String, usize, bool)>;

fn links_in_texts(folder: &Path) -> Links {
    let mut links = Links::new();
    let texts = fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        entry.file_type().is_ok_and(|kind| kind.is_file())
            && [".txt", ".md", ".html", ".htm", ".url", ".json", ".rst"].iter().any(|end| name.ends_with(end))
    });
    for text in texts.take(MAX_TEXTS).filter_map(|entry| read_text(&entry.path())) {
        for (at, _) in text.match_indices(LINK) {
            note(&mut links, text[at..].chars().take(200));
        }
    }
    links
}

fn links_in_program(program: &Path) -> Links {
    let mut links = Links::new();
    let mut bytes = Vec::new();
    if File::open(program).and_then(|file| file.take(MAX_PROGRAM).read_to_end(&mut bytes)).is_err() {
        return links;
    }
    for at in memmem::find_iter(&bytes, LINK) {
        note(&mut links, bytes[at..].iter().take(200).map(|byte| char::from(*byte)));
    }
    // The way Windows itself writes text.
    let wide: Vec<u8> = LINK.bytes().flat_map(|byte| [byte, 0]).collect();
    for at in memmem::find_iter(&bytes, &wide) {
        note(
            &mut links,
            bytes[at..]
                .as_chunks::<2>()
                .0
                .iter()
                .take(200)
                .map(|&[low, high]| if high == 0 { char::from(low) } else { '\0' }),
        );
    }
    links
}

fn note(links: &mut Links, text: impl Iterator<Item = char>) {
    let link: String = text.take_while(|c| c.is_ascii_alphanumeric() || "-_./".contains(*c)).collect();
    // A link at the end of a sentence.
    let is_question = link.to_lowercase().starts_with(API);
    let link = if is_question { link.replacen("repos/", "", 1) } else { link };
    let Some(page) = parse_repository(link.trim_end_matches('.')) else { return };
    if NOT_OWNERS.contains(&page.split('/').next().unwrap_or_default().to_lowercase().as_str()) {
        return;
    }
    let releases = link.to_lowercase().starts_with(&format!("{LINK}{}/releases", page.to_lowercase()));
    let known = links.entry(page.to_lowercase()).or_insert((page, 0, false));
    known.1 += 1;
    known.2 |= releases;
}

/// The page that is most likely the app's, and whether it's sure. `None` when nothing tells the links apart.
fn judge(links: &Links, names: &[&str]) -> Option<(String, bool)> {
    let letters = |text: &str| text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let names: Vec<String> = names.iter().map(|name| letters(name)).filter(|name| !name.is_empty()).collect();
    let rank = |(page, count, releases): &(String, usize, bool)| {
        let (owner, own) = page.split_once('/').map(|(owner, own)| (letters(owner), letters(own))).unwrap_or_default();
        let own = if PLAIN_NAMES.contains(&own.as_str()) { owner } else { own };
        let similar =
            |name: &String| own.len().min(name.len()) >= 4 && (own.contains(name.as_str()) || name.contains(&own));
        let likeness = if names.contains(&own) { 2 } else { u8::from(names.iter().any(similar)) };
        (likeness, *releases, *count)
    };
    let best = links.values().max_by_key(|link| (rank(link), std::cmp::Reverse(link.0.to_lowercase())))?;
    let page = best.0.clone();
    match rank(best) {
        (2, _, _) | (1, true, _) => Some((page, true)),
        (1, false, _) => Some((page, false)),
        // Most likely a library, unless it's the only link and leads to downloads.
        (_, releases, _) => (releases && links.len() == 1).then_some((page, false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(root: &Path, name: &str, files: &[(&str, &[u8])]) {
        for (file, bytes) in files {
            let path = root.join(name).join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    #[test]
    fn chosen_program_survives_ranking_and_the_inspection_limit() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("Tools");
        for index in 0..31 {
            app(temp.path(), "Tools", &[(&format!("Tools{index}.exe"), b"https://github.com/me/tools")]);
        }
        let program = "Zebra.EXE";
        let file = folder.join(program);
        app(temp.path(), "Tools", &[(program, b"https://github.com/me/zebra/releases"), ("other.txt", b"")]);
        let found = find_program(&file, &|_| false).unwrap();
        assert_eq!(found.folder, folder.to_string_lossy());
        assert_eq!(found.repository.as_deref(), Some("me/zebra"));
        let inspected = folder::inspect(&folder, "Tools", found.selected_program.as_deref()).unwrap();
        assert_eq!(inspected.programs[0].path, program);
        assert!(find_program(&file, &|_| true).is_err());
        assert!(find_program(&folder.join("other.txt"), &|_| false).is_err());
        fs::remove_file(&file).unwrap();
        assert!(folder::inspect(&folder, "Tools", Some(program)).is_err());
    }

    #[test]
    fn finds_the_page_of_each_app() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        app(
            root,
            "Boat",
            &[("boat.exe", b""), ("resources/app-update.yml", b"owner: 'sea'\nrepo: boat-app\nprovider: github\n")],
        );
        app(
            root,
            "Elsewhere",
            &[("elsewhere.exe", b""), ("resources/app-update.yml", b"provider: generic\nurl: https://example.com\n")],
        );
        app(
            root,
            "Maker.Lamp",
            &[
                ("lamp.exe", b""),
                ("README.md", b"Uses https://github.com/other/lib.\nGet it at https://github.com/maker/Lamp."),
            ],
        );
        app(root, "Wide", &[("bin/wide.exe", &wide("\u{1}https://github.com/me/wide/releases\0"))]);
        app(root, "Library User", &[("thing.exe", b"\0http://github.com/other/tool/releases/latest\0")]);
        app(root, "Many", &[("many.exe", b"github.com/a/one github.com/b/two github.com/c/three")]);
        app(root, "Asking", &[("asking.exe", b"https://api.github.com/repos/me/asking/releases/latest")]);
        app(root, "Drawing", &[("OFL.txt", b"https://github.com/other/font"), ("draw.exe", b"")]);
        app(root, "Sun Browser", &[("sun.exe", b"https://github.com/sun-browser/desktop https://github.com/a/lib")]);
        app(root, "Quiet", &[("quiet.exe", b"nothing")]);
        app(root, "Taken", &[("taken.exe", b"https://github.com/me/taken")]);
        app(root, "Pictures", &[("cat.png", b"https://github.com/me/pictures")]);
        fs::write(root.join("loose.exe"), "https://github.com/me/loose").unwrap();

        let found = find(root, &|path| path.ends_with("Taken")).unwrap();
        let found: Vec<_> =
            found.iter().map(|app| (app.name.as_str(), app.repository.as_deref(), app.is_sure)).collect();
        assert_eq!(
            found,
            [
                ("Asking", Some("me/asking"), true),
                ("Boat", Some("sea/boat-app"), true),
                ("Lamp", Some("maker/Lamp"), true),
                ("Sun Browser", Some("sun-browser/desktop"), true),
                ("Wide", Some("me/wide"), true),
                ("Library User", Some("other/tool"), false),
                ("Drawing", None, false),
                ("Elsewhere", None, false),
                ("Many", None, false),
                ("Quiet", None, false),
            ]
        );
        assert!(find(&root.join("nowhere"), &|_| false).is_err());
    }

    /// `cargo test -p updater-core real_folder -- --ignored --nocapture` with `KARAKURI_LOOK_IN` set. Only reads.
    #[test]
    #[ignore = "reads a real folder"]
    fn real_folder() {
        let start = std::time::Instant::now();
        for app in find(Path::new(&std::env::var("KARAKURI_LOOK_IN").unwrap()), &|_| false).unwrap() {
            println!(
                "{} {} -> {}",
                if app.is_sure { "+" } else { "?" },
                app.folder,
                app.repository.unwrap_or_default()
            );
        }
        println!("{:?}", start.elapsed());
    }
}
