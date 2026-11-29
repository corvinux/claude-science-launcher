//! Update check against the project's GitHub releases, and download of the platform package.
//!
//! Windows downloads and runs the installer; macOS downloads and opens the `.dmg` (a file
//! fetched by the launcher itself carries no quarantine flag, so Gatekeeper does not block it).
//! Linux only reports a new version: there the package manager or Nix installs updates.
//!
//! The download is checked against the release's `SHA256SUMS`. That guards against a broken
//! or truncated download, not against a compromised release: both come from the same place.

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The public repository that publishes releases (`owner/name`).
pub const REPOSITORY: &str = "corvinux/claude-science-launcher";

const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("cannot reach GitHub")]
    Http(#[from] ureq::Error),
    #[error("cannot read the downloaded file")]
    Io(#[from] std::io::Error),
    #[error("the release has no {0}")]
    MissingAsset(&'static str),
    #[error("the download does not match its SHA256 checksum")]
    ChecksumMismatch,
}

/// A newer release than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The release page (notes, all files).
    pub page: String,
    /// The package for this platform, if updates install here (Windows, macOS).
    pub package: Option<Asset>,
    checksums: Option<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// File name suffix of this platform's package, if updates install here.
fn package_suffix() -> Option<&'static str> {
    if cfg!(windows) {
        Some("-windows-x86_64-setup.exe")
    } else if cfg!(target_os = "macos") {
        Some("-macos-universal.dmg")
    } else {
        None
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!(
            "claude-science-launcher/",
            env!("CARGO_PKG_VERSION")
        ))
        .build()
        .into()
}

/// Asks GitHub for a release newer than `current`. `Ok(None)`: up to date, or the repository
/// is not public (GitHub answers 404 then, which is not worth reporting).
pub fn check(current: &Version) -> Result<Option<Release>, UpdateError> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=30");
    let releases: Vec<GithubRelease> = match agent()
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(mut response) => response.body_mut().read_json()?,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    Ok(newest(releases, current))
}

/// The highest release above `current`. Pre-releases count only when `current` is one too,
/// so a stable install is never offered an alpha.
fn newest(releases: Vec<GithubRelease>, current: &Version) -> Option<Release> {
    releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.trim_start_matches('v')).ok()?;
            Some((version, release))
        })
        .filter(|(version, _)| {
            version > current && (version.pre.is_empty() || !current.pre.is_empty())
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(version, release)| {
            let find = |predicate: &dyn Fn(&str) -> bool| {
                release
                    .assets
                    .iter()
                    .find(|asset| predicate(&asset.name))
                    .cloned()
            };
            Release {
                package: package_suffix().and_then(|suffix| find(&|name| name.ends_with(suffix))),
                checksums: find(&|name| name == "SHA256SUMS"),
                page: release.html_url,
                version,
            }
        })
}

/// Downloads this platform's package into `dir` and verifies it; returns its path.
pub fn download(release: &Release, dir: &Path) -> Result<PathBuf, UpdateError> {
    let package = release
        .package
        .as_ref()
        .ok_or(UpdateError::MissingAsset("package for this platform"))?;
    let checksums = release
        .checksums
        .as_ref()
        .ok_or(UpdateError::MissingAsset("SHA256SUMS"))?;
    let expected = {
        let text = agent()
            .get(&checksums.url)
            .call()?
            .body_mut()
            .read_to_string()?;
        expected_sha256(&text, &package.name).ok_or(UpdateError::MissingAsset("checksum"))?
    };

    std::fs::create_dir_all(dir)?;
    let path = dir.join(&package.name);
    let mut response = agent().get(&package.url).call()?;
    let mut reader = response
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD_BYTES)
        .reader();
    let mut file = std::fs::File::create(&path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
    }
    file.flush()?;
    if hex(&hasher.finalize()) != expected {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(UpdateError::ChecksumMismatch);
    }
    Ok(path)
}

/// The checksum for `name` in a `sha256sum` listing.
fn expected_sha256(listing: &str, name: &str) -> Option<String> {
    listing.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then(|| hash.to_ascii_lowercase())
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}"); // writing to a String cannot fail
            text
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> GithubRelease {
        GithubRelease {
            tag_name: tag.to_owned(),
            html_url: format!("https://example.org/{tag}"),
            draft: false,
            assets: vec![Asset {
                name: "SHA256SUMS".to_owned(),
                url: "https://example.org/sums".to_owned(),
                size: 1,
            }],
        }
    }

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn picks_the_highest_newer_release() {
        let releases = vec![
            release("v0.4.0-alpha.9"),
            release("v0.4.0-alpha.10"),
            release("v0.4.0-alpha.8"),
        ];
        let newest = newest(releases, &version("0.4.0-alpha.9")).unwrap();
        assert_eq!(
            newest.version,
            version("0.4.0-alpha.10"),
            "numeric, not text order"
        );
        assert!(newest.checksums.is_some());
    }

    #[test]
    fn nothing_newer_means_up_to_date() {
        let releases = vec![release("v0.4.0-alpha.9")];
        assert_eq!(newest(releases, &version("0.4.0-alpha.9")), None);
    }

    #[test]
    fn stable_installs_skip_prereleases_and_drafts() {
        let mut draft = release("v0.6.0");
        draft.draft = true;
        let releases = vec![release("v0.5.0-alpha.1"), draft, release("not-a-version")];
        assert_eq!(newest(releases, &version("0.4.0")), None);
        // A pre-release install is offered the final release.
        let releases = vec![release("v0.4.0")];
        assert!(newest(releases, &version("0.4.0-alpha.50")).is_some());
    }

    #[test]
    fn reads_sha256sum_listings() {
        let listing = "ABC123  claude-science-launcher-1-setup.exe\nfff *other.dmg\n";
        assert_eq!(
            expected_sha256(listing, "claude-science-launcher-1-setup.exe").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            expected_sha256(listing, "other.dmg").as_deref(),
            Some("fff")
        );
        assert_eq!(expected_sha256(listing, "missing"), None);
        assert_eq!(hex(&[0x0f, 0xa0]), "0fa0");
    }
}
