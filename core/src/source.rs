//! Where releases come from. Tests put their own in place of GitHub.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use update_engine::Result;
use update_engine::download::{self, Checked};
use update_engine::executable::Maker;
use update_engine::installer;
use update_engine::release::{self, Asset, Fetched, Page};

pub trait Source: Send + Sync {
    fn fetch(&self, repository: &str, etag: Option<&str>) -> Result<Fetched>;
    /// Repositories with a similar name.
    fn search(&self, name: &str) -> Result<Vec<Page>>;
    fn download(
        &self,
        asset: &Asset,
        target: &Path,
        resuming: bool,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<Checked>;
    /// Runs a downloaded installer until it ends.
    fn run_installer(&self, file: &Path, maker: Option<Maker>) -> Result<()>;
}

pub struct GitHub;

impl Source for GitHub {
    fn fetch(&self, repository: &str, etag: Option<&str>) -> Result<Fetched> {
        release::fetch(repository, etag)
    }

    fn search(&self, name: &str) -> Result<Vec<Page>> {
        release::search(name)
    }

    fn download(
        &self,
        asset: &Asset,
        target: &Path,
        resuming: bool,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<Checked> {
        download::download(asset, target, resuming, cancel, progress)
    }

    fn run_installer(&self, file: &Path, maker: Option<Maker>) -> Result<()> {
        installer::run(file, maker)
    }
}
