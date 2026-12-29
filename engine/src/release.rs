//! Finding an app's releases on GitHub, and the right file in them.

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, Result};
use crate::version::{compare, looks_like_pre_release};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    /// `sha256:…`, on releases since GitHub started publishing it.
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// `owner/name` from a repository's address, or from any page inside it.
pub fn parse_repository(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let without_scheme =
        trimmed.strip_prefix("https://").or_else(|| trimmed.strip_prefix("http://")).unwrap_or(trimmed);
    let without_host = without_scheme.strip_prefix("www.").unwrap_or(without_scheme);
    let path = match without_host.strip_prefix("github.com/") {
        Some(path) => path,
        None if without_scheme.len() == trimmed.len() && without_host.matches('/').count() == 1 => without_host,
        None => return None,
    };
    let mut parts = path.split(['/', '?', '#']);
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (valid(owner) && valid(name)).then(|| format!("{owner}/{name}"))
}

/// The answer to a check. `NotModified` costs nothing against GitHub's hourly limit.
#[derive(Debug)]
pub enum Fetched {
    NotModified,
    Releases { releases: Vec<Release>, etag: Option<String> },
}

const MAX_ANSWER: u64 = 32 * 1024 * 1024;

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!("karakuri/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .http_status_as_error(false)
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_response(Some(std::time::Duration::from_secs(30)))
        .build()
        .into()
}

fn network(error: impl ToString) -> EngineError {
    EngineError::Network(error.to_string())
}

/// What GitHub answers to a question, with the mark that tells whether it changed. `None` if it didn't.
fn ask(path: &str, etag: Option<&str>) -> Result<Option<(Vec<u8>, Option<String>)>> {
    let mut request = agent()
        .get(format!("https://api.github.com/{path}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(etag) = etag {
        request = request.header("If-None-Match", etag);
    }
    let mut response = request.call().map_err(network)?;
    let header = |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
    match response.status().as_u16() {
        200 => {}
        304 => return Ok(None),
        404 | 451 => return Err(EngineError::NotFound(path.to_owned())),
        403 | 429 if header("x-ratelimit-remaining").as_deref() == Some("0") || header("retry-after").is_some() => {
            return Err(EngineError::RateLimited {
                resets_at: header("x-ratelimit-reset").and_then(|time| time.parse().ok()),
            });
        }
        status => return Err(EngineError::Network(format!("it answered {status}"))),
    }
    let etag = header("etag");
    let body = response.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map_err(network)?;
    Ok(Some((body, etag)))
}

pub fn fetch(repository: &str, etag: Option<&str>) -> Result<Fetched> {
    let Some((body, etag)) = ask(&format!("repos/{repository}/releases?per_page=30"), etag)? else {
        return Ok(Fetched::NotModified);
    };
    let releases = serde_json::from_slice(&body).map_err(network)?;
    Ok(Fetched::Releases { releases, etag })
}

/// A repository found by searching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    #[serde(rename(deserialize = "full_name"))]
    pub repository: String,
    #[serde(rename(deserialize = "description"))]
    pub about: Option<String>,
    #[serde(rename(deserialize = "stargazers_count"))]
    pub stars: u64,
}

/// The repositories GitHub finds for a name, best first.
pub fn search(name: &str) -> Result<Vec<Page>> {
    #[derive(Deserialize)]
    struct Answer {
        items: Vec<Page>,
    }
    let words = search_words(name);
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let Some((body, _)) = ask(&format!("search/repositories?q={words}+in:name&per_page=5"), None)? else {
        return Ok(Vec::new());
    };
    let answer: Answer = serde_json::from_slice(&body).map_err(network)?;
    Ok(answer.items)
}

/// Safe to put in an address, and free of anything GitHub's search would take for an instruction.
fn search_words(name: &str) -> String {
    let words = name.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_');
    let words = words.map(|word| word.trim_matches('-')).filter(|word| !word.is_empty());
    let escape = |word: &str| {
        word.bytes().fold(String::new(), |mut escaped, byte| {
            if byte.is_ascii_alphanumeric() || b"-_".contains(&byte) {
                escaped.push(char::from(byte));
            } else {
                escaped.push_str(&format!("%{byte:02X}"));
            }
            escaped
        })
    };
    words.map(escape).collect::<Vec<_>>().join("+")
}

/// Which of a release's files is the app's.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    /// `*` stands for anything.
    pub pattern: &'a str,
    /// Text the name must not have.
    pub avoid: &'a [String],
}

impl Wanted<'_> {
    pub const ANY: Wanted<'static> = Wanted { pattern: "*", avoid: &[] };

    pub fn fits(&self, asset: &Asset) -> bool {
        let name = asset.name.to_lowercase();
        kind(asset).is_some()
            && matches(self.pattern, &name)
            && !self.avoid.iter().any(|word| !word.is_empty() && name.contains(&word.to_lowercase()))
    }

    /// A zip comes before a 7z. With several matches, the shortest name is the plain one: `App-1.2.zip` rather than `App-1.2-debug.zip`.
    pub fn pick<'a>(&self, release: &'a Release) -> Option<&'a Asset> {
        release.assets.iter().filter(|asset| self.fits(asset)).min_by_key(|asset| (is_seven(asset), asset.name.len()))
    }
}

/// The newest release that has a matching file. A release can be out before its files are.
pub fn newest<'a>(releases: &'a [Release], wanted: Wanted<'_>, pre_releases: bool) -> Option<(&'a Release, &'a Asset)> {
    releases
        .iter()
        .filter(|release| {
            !release.draft && (pre_releases || !(release.prerelease || looks_like_pre_release(&release.tag)))
        })
        .filter_map(|release| wanted.pick(release).map(|asset| (release, asset)))
        .max_by(|(left, _), (right, _)| {
            compare(&left.tag, &right.tag).then_with(|| left.published_at.cmp(&right.published_at))
        })
}

/// What a release's file is, and so how it's put in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A zip or a 7z with the app inside.
    Archive,
    /// The whole app is this one program.
    Program,
    /// It puts the app in place by itself.
    Installer,
}

/// Whether a file's name says it's an archive that can be opened. One part of a split archive ends in `.001`.
pub fn is_archive(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".zip") || name.ends_with(".7z")
}

fn is_seven(asset: &Asset) -> bool {
    asset.name.to_lowercase().ends_with(".7z")
}

/// `None` for files that can't be used. Only the name is known at this point: a program can still turn out to be an
/// installer once it's downloaded.
pub fn kind(asset: &Asset) -> Option<Kind> {
    let name = asset.name.to_lowercase();
    if is_archive(&name) {
        Some(Kind::Archive)
    } else if name.ends_with(".msi") || (name.ends_with(".exe") && (name.contains("setup") || name.contains("install")))
    {
        Some(Kind::Installer)
    } else if name.ends_with(".exe") {
        Some(Kind::Program)
    } else {
        None
    }
}

/// `App.700.-.Windows.zip` of release `v700` becomes `App.*.-.Windows.zip`, which finds the same file in later releases.
pub fn pattern_for(asset_name: &str, tag: &str) -> String {
    let version = &tag[tag.find(|c: char| c.is_ascii_digit()).unwrap_or(0)..];
    if version.is_empty() { asset_name.to_owned() } else { asset_name.replace(version, "*") }
}

/// Whether a name fits a pattern, `*` standing for anything.
pub fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    let mut pieces = pattern.split('*');
    let Some(mut rest) = name.strip_prefix(pieces.next().unwrap_or_default()) else {
        return false;
    };
    let mut pieces: Vec<&str> = pieces.collect();
    let Some(last) = pieces.pop() else {
        return rest.is_empty();
    };
    for piece in pieces {
        let Some(found) = rest.find(piece) else {
            return false;
        };
        rest = &rest[found + piece.len()..];
    }
    rest.ends_with(last)
}

/// How likely a file is the one for a 64-bit Windows PC. Higher is better, and `None` means it can't be.
pub fn rank(asset: &Asset) -> Option<i32> {
    let kind = kind(asset)?;
    let name = asset.name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let has = |wanted: &[&str]| words.iter().any(|word| wanted.contains(word));
    if has(&["linux", "macos", "mac", "osx", "darwin", "android", "ios", "source", "src", "symbols", "pdb"]) {
        return None;
    }
    // An update of an archive can be undone, and nothing runs that the user didn't start.
    let mut score = match kind {
        Kind::Archive => 1,
        Kind::Program => 0,
        Kind::Installer => -1,
    };
    if has(&["windows", "win", "win64", "win32"]) || name.contains("windows") {
        score += 4;
    }
    if has(&["x64", "64", "win64", "amd64", "64bit"]) || name.contains("x86_64") {
        score += 2;
    }
    if has(&["arm64", "aarch64", "arm"]) {
        score -= 6;
    } else if has(&["x86", "32", "ia32", "win32", "32bit"]) && !name.contains("x86_64") {
        score -= 3;
    }
    if has(&["portable", "extract"]) {
        score += 2;
    }
    if has(&["debug", "installer", "setup"]) {
        score -= 3;
    }
    // The same thing packed twice: a zip has been around for longer.
    Some(score * 2 - i32::from(is_seven(asset)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool, assets: &[&str]) -> Release {
        let assets = assets
            .iter()
            .map(|name| Asset {
                name: (*name).to_owned(),
                size: 1,
                url: format!("https://example.test/{name}"),
                digest: None,
            })
            .collect();
        Release { tag: tag.to_owned(), draft: false, prerelease, published_at: None, body: None, assets }
    }

    #[test]
    fn searching_only_sends_words() {
        assert_eq!(search_words("Boat: the App"), "Boat+the+App");
        assert_eq!(search_words("a&q=b user:me -x"), "a+q+b+user+me+x");
        assert_eq!(search_words("été"), "%C3%A9t%C3%A9");
        assert_eq!(search_words(" - "), "");
    }

    #[test]
    fn reads_repository_addresses() {
        for input in [
            "https://github.com/examplestudio/example",
            "http://www.github.com/examplestudio/example/releases/tag/v700",
            "github.com/examplestudio/example.git",
            " examplestudio/example ",
            "https://github.com/examplestudio/example?tab=readme#top",
        ] {
            assert_eq!(parse_repository(input).as_deref(), Some("examplestudio/example"), "{input}");
        }
        for input in [
            "https://example.com/a/b",
            "https://github.com/",
            "example",
            "https://github.com/a",
            "a/b/c",
            "a/..",
            "a b/c",
        ] {
            assert_eq!(parse_repository(input), None, "{input}");
        }
    }

    #[test]
    fn follows_the_same_file_through_versions() {
        let pattern = pattern_for("Example.Studio.700.-.Windows.-.Extract.only.zip", "v700");
        assert_eq!(pattern, "Example.Studio.*.-.Windows.-.Extract.only.zip");
        assert!(matches(&pattern, "Example.Studio.694a.-.Windows.-.Extract.only.zip"));
        assert!(!matches(&pattern, "Example.Studio.700.-.Windows.-.Installer.exe"));
        assert!(matches("App.zip", "app.ZIP"));
        assert!(!matches("App.zip", "App.zip.sig"));
        assert!(!matches("ab*ba", "aba"));
    }

    #[test]
    fn picks_the_newest_usable_release() {
        let releases = [
            release("v701", false, &[]),
            release("v700-future-01", false, &["App.700.zip"]),
            release("v699", false, &["App.699.zip"]),
            release("v694a", false, &["App.694a.zip", "App.694a.-.debug.zip"]),
            release("v702", true, &["App.702.zip"]),
        ];
        let wanted = Wanted { pattern: "App.*.zip", avoid: &[] };
        let tag = |pre| newest(&releases, wanted, pre).map(|(release, _)| release.tag.as_str());
        assert_eq!(tag(false), Some("v699"));
        assert_eq!(tag(true), Some("v702"));
        assert_eq!(newest(&releases[3..4], wanted, false).map(|(_, asset)| asset.name.as_str()), Some("App.694a.zip"));
    }

    #[test]
    fn leaves_out_files_with_words_to_avoid() {
        let release = release("1", false, &["App-1-ARM64.zip", "App-1-x64-full.zip", "App-1.tar"]);
        let pick = |avoid: &[&str]| {
            let avoid: Vec<String> = avoid.iter().map(|word| (*word).to_owned()).collect();
            Wanted { pattern: "app-*", avoid: &avoid }.pick(&release).map(|asset| asset.name.clone())
        };
        assert_eq!(pick(&[]).as_deref(), Some("App-1-ARM64.zip"));
        assert_eq!(pick(&["arm64", ""]).as_deref(), Some("App-1-x64-full.zip"));
        assert_eq!(pick(&["app"]), None);
        let both = self::release("1", false, &["App-1.7z", "App-1-full.zip"]);
        let picked = Wanted { pattern: "app-*", avoid: &[] }.pick(&both);
        assert_eq!(picked.map(|asset| asset.name.as_str()), Some("App-1-full.zip"));
    }

    #[test]
    fn ranks_the_windows_zip_first() {
        let best = |names: &[&str]| {
            let release = release("1", false, names);
            let best = release.assets.iter().filter(|asset| rank(asset).is_some()).max_by_key(|asset| rank(asset));
            best.map(|asset| asset.name.clone())
        };
        assert_eq!(
            best(&["a-linux-x64.zip", "a-win-arm64.zip", "a-win-x64.zip", "a-win-x86.zip", "a.exe"]).as_deref(),
            Some("a-win-x64.zip")
        );
        assert_eq!(best(&["a-win-x64.7z", "a-win-x64.zip", "a.7z"]).as_deref(), Some("a-win-x64.zip"));
        assert_eq!(best(&["a-win-x64.7z", "a-arm64.zip", "a.exe"]).as_deref(), Some("a-win-x64.7z"));
        assert_eq!(best(&["a.7z", "a.exe"]).as_deref(), Some("a.7z"));
        assert_eq!(best(&["a-macos.zip", "a.tar.gz", "a.7z.001"]), None);
        assert_eq!(best(&["a.exe", "a-setup.exe", "AInstaller.exe", "a.msi"]).as_deref(), Some("a.exe"));
        assert_eq!(best(&["a-win-arm64.zip", "a-win-x64-setup.exe"]).as_deref(), Some("a-win-x64-setup.exe"));
    }
}
