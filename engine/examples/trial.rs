//! Updates a throwaway copy of an app with its real release, then restores it, checking every file on the way.
//!
//! `cargo run --release --example trial -- <folder> <owner/name> <installed version> <protected,folders>`

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use sha2::{Digest, Sha256};
use update_engine::paths::{Protected, join, list};
use update_engine::plan::{self, UpdateType};
use update_engine::release::{self, Fetched};
use update_engine::workspace::{FOLDER, Workspace};
use update_engine::{apply, archive::Contents, download, processes};

fn hashes(root: &Path) -> BTreeMap<String, String> {
    let files = list(root, &|relative| relative == FOLDER).unwrap().files;
    files
        .into_iter()
        .map(|file| {
            let mut hasher = Sha256::new();
            std::io::copy(&mut File::open(join(root, &file)).unwrap(), &mut hasher).unwrap();
            (file, format!("{:x}", hasher.finalize()))
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [folder, repository, installed, protected] = &arguments[..] else {
        return Err("four arguments needed".into());
    };
    let folder = PathBuf::from(folder);
    let protected_names: Vec<&str> = protected.split(',').collect();
    let protected = Protected::new(&protected_names);
    let workspace = Workspace::new(&folder);
    let lock = workspace.lock()?;
    let never = AtomicBool::new(false);
    assert!(processes::running_in(&folder).is_empty(), "the app is open");

    let Fetched::Releases { releases, etag } = release::fetch(repository, None)? else {
        return Err("no answer".into());
    };
    println!(
        "asking again costs nothing: {}",
        matches!(release::fetch(repository, etag.as_deref())?, Fetched::NotModified)
    );
    let best = releases[0]
        .assets
        .iter()
        .filter(|asset| release::rank(asset).is_some())
        .max_by_key(|asset| release::rank(asset));
    let pattern = release::pattern_for(&best.ok_or("no Windows zip")?.name, &releases[0].tag);
    let (release, asset) =
        release::newest(&releases, release::Wanted { pattern: &pattern, avoid: &[] }, false).ok_or("no release")?;
    println!("{installed} -> {} | {} | {} MB", release.tag, pattern, asset.size / 1_000_000);

    let before = hashes(&folder);
    download::check_space(&folder, asset.size)?;
    let started = Instant::now();
    let checked = download::download(asset, &workspace.download(), false, &never, &mut |_, _| {})?;
    println!("downloaded in {:.1?}, {checked:?}", started.elapsed());

    let mut contents = Contents::read(&workspace.download())?;
    download::check_space(&folder, contents.unpacked_size)?;
    let started = Instant::now();
    contents.unpack(&workspace, &lock, &never, &mut |_, _| {})?;
    println!("unpacked {} MB in {:.1?}", contents.unpacked_size / 1_000_000, started.elapsed());
    let files: Vec<String> = contents.files().map(str::to_owned).collect();
    drop(contents);
    let staged = hashes(&workspace.staging());

    println!("worth protecting: {:?}", plan::suggest_protected(&folder, &files)?);
    let started = Instant::now();
    let plan = plan::make(&folder, &files, None, &protected, UpdateType::Merge, true)?;
    println!(
        "planned in {:.1?}: {} added, {} replaced, {} removed, {} skipped, {} unknown",
        started.elapsed(),
        plan.added.len(),
        plan.replaced.len(),
        plan.removed.len(),
        plan.skipped.len(),
        plan.unknown.len()
    );
    println!(
        "removed: {:?}\nskipped: {:?}\nunknown: {:?}",
        first(&plan.removed),
        first(&plan.skipped),
        first(&plan.unknown)
    );

    let started = Instant::now();
    apply::install(&workspace, &lock, &plan, &protected, installed, &release.tag, &mut |_, _| {})?;
    println!("replaced in {:.1?}", started.elapsed());
    let after = hashes(&folder);
    let wrong = plan.installed().filter(|file| {
        let original = staged.iter().find(|(name, _)| name.eq_ignore_ascii_case(file));
        original.map(|(_, hash)| hash) != after.get(*file)
    });
    println!("new files that differ from the release: {}", wrong.count());
    let changed = before.iter().filter(|(file, hash)| protected.covers(file) && after.get(*file) != Some(hash)).count();
    println!("protected files: {}, changed: {changed}", before.keys().filter(|file| protected.covers(file)).count());

    let started = Instant::now();
    apply::restore(&workspace, &lock, &protected, &mut |_, _| {})?;
    println!("restored in {:.1?}, identical to the start: {}", started.elapsed(), hashes(&folder) == before);
    drop(lock);
    let _ = fs::remove_dir_all(workspace.root());
    Ok(())
}

fn first(files: &[String]) -> &[String] {
    &files[..files.len().min(8)]
}
