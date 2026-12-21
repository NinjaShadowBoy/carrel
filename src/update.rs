//! Safe, opt-in release update checker for Carrel (Linux, Windows, macOS).
//!
//! Uses HTTPS against GitHub Releases via the existing `ureq` client, caches
//! responses for 15 minutes, degrades cleanly offline, and never downloads or
//! executes unsigned binaries automatically. Signed desktop in-place updates
//! are performed by Tauri's updater (`latest.json` generated in `release.yml`).

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const GITHUB_REPO: &str = "NinjaShadowBoy/carrel";
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/NinjaShadowBoy/carrel/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/NinjaShadowBoy/carrel/releases/latest";
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Empty means stable (sorts after any non-empty prerelease).
    pub prerelease: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let without_build = trimmed.split('+').next().unwrap_or(trimmed);
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_owned())),
            Some(_) => return None,
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre,
        })
    }

    pub fn is_newer_than(&self, current: &Self) -> bool {
        if (self.major, self.minor, self.patch) != (current.major, current.minor, current.patch) {
            return (self.major, self.minor, self.patch)
                > (current.major, current.minor, current.patch);
        }
        match (&self.prerelease, &current.prerelease) {
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (None, None) => false,
            (Some(a), Some(b)) => a > b,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub url: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// `"installer" | "appimage" | "archive"`
    pub kind: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateStatus {
    /// `"up_to_date" | "update_available" | "offline" | "error"`
    pub status: String,
    pub current_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<ReleaseAssetInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_asset: Option<ReleaseAssetInfo>,
    pub os: String,
    pub arch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<GitHubAsset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GitHubAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

pub trait ReleaseFetcher: Send + Sync {
    fn fetch_latest(&self) -> Result<GitHubRelease, FetchError>;
    fn fetch_checksums(&self, _url: &str) -> Option<String> {
        None
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("offline or unreachable: {0}")]
    Offline(String),
    #[error("invalid release response: {0}")]
    Invalid(String),
}

pub struct GitHubFetcher;

impl ReleaseFetcher for GitHubFetcher {
    fn fetch_latest(&self) -> Result<GitHubRelease, FetchError> {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(FETCH_TIMEOUT))
            .user_agent(format!("carrel-rs/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        let mut resp = agent
            .get(RELEASES_API_URL)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| FetchError::Offline(e.to_string()))?;
        let text = resp
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|e| FetchError::Invalid(e.to_string()))?;
        serde_json::from_str::<GitHubRelease>(&text).map_err(|e| FetchError::Invalid(e.to_string()))
    }

    fn fetch_checksums(&self, url: &str) -> Option<String> {
        if !is_trusted_release_url(url) {
            return None;
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(FETCH_TIMEOUT))
            .user_agent(format!("carrel-rs/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        let mut resp = agent.get(url).call().ok()?;
        resp.body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_string()
            .ok()
    }
}

pub fn is_trusted_release_url(url: &str) -> bool {
    url.starts_with("https://github.com/NinjaShadowBoy/carrel/")
        || url.starts_with("https://objects.githubusercontent.com/")
}

pub fn parse_sha256sums(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn asset_info(a: &GitHubAsset, kind: &str, sums: Option<&str>) -> Option<ReleaseAssetInfo> {
    if !is_trusted_release_url(&a.browser_download_url) {
        return None;
    }
    Some(ReleaseAssetInfo {
        name: a.name.clone(),
        url: a.browser_download_url.clone(),
        size: a.size,
        sha256: sums.and_then(|s| parse_sha256sums(s, &a.name)),
        kind: kind.to_owned(),
    })
}

/// Select the best primary installer/appimage and archive fallback for `(os, arch)`.
pub fn select_assets(
    assets: &[GitHubAsset],
    os: &str,
    arch: &str,
    sums: Option<&str>,
) -> (Option<ReleaseAssetInfo>, Option<ReleaseAssetInfo>) {
    let find = |pred: &dyn Fn(&str) -> bool, kind: &str| {
        assets
            .iter()
            .find(|a| pred(&a.name.to_ascii_lowercase()))
            .and_then(|a| asset_info(a, kind, sums))
    };

    match (os, arch) {
        ("windows", "x86_64") => {
            let primary = find(
                &|n| n.ends_with(".exe") && (n.contains("setup") || n.contains("carrel")),
                "installer",
            )
            .or_else(|| find(&|n| n.ends_with(".msi"), "installer"));
            let fallback = find(&|n| n.ends_with("windows-x86_64.zip"), "archive");
            (primary, fallback)
        }
        ("linux", "x86_64") => {
            let primary = find(
                &|n| n.ends_with(".appimage") && (n.contains("amd64") || n.contains("x86_64")),
                "appimage",
            )
            .or_else(|| find(&|n| n.ends_with(".deb") && n.contains("amd64"), "installer"));
            let fallback = find(&|n| n.ends_with("linux-x86_64.tar.gz"), "archive");
            (primary, fallback)
        }
        ("linux", "aarch64") => {
            let primary = find(
                &|n| n.ends_with(".appimage") && (n.contains("arm64") || n.contains("aarch64")),
                "appimage",
            )
            .or_else(|| find(&|n| n.ends_with(".deb") && n.contains("arm64"), "installer"));
            let fallback = find(&|n| n.ends_with("linux-aarch64.tar.gz"), "archive");
            (primary, fallback)
        }
        ("macos", "aarch64") => {
            let primary = find(
                &|n| n.ends_with(".dmg") && (n.contains("aarch64") || n.contains("arm64")),
                "installer",
            );
            let fallback = find(&|n| n.ends_with("macos-aarch64.tar.gz"), "archive");
            (primary, fallback)
        }
        ("macos", "x86_64") => {
            let primary = find(
                &|n| n.ends_with(".dmg") && (n.contains("x64") || n.contains("x86_64")),
                "installer",
            );
            let fallback = find(&|n| n.ends_with("macos-x86_64.tar.gz"), "archive");
            (primary, fallback)
        }
        _ => (None, None),
    }
}

pub fn check_with_fetcher(
    fetcher: &dyn ReleaseFetcher,
    current_version: &str,
    os: &str,
    arch: &str,
) -> UpdateStatus {
    let base = |status: &str, error: Option<String>| UpdateStatus {
        status: status.to_owned(),
        current_version: current_version.to_owned(),
        latest_version: None,
        release_url: Some(RELEASES_PAGE_URL.to_owned()),
        published_at: None,
        notes: None,
        asset: None,
        fallback_asset: None,
        os: os.to_owned(),
        arch: arch.to_owned(),
        error,
    };

    let Some(current) = SemVer::parse(current_version) else {
        return base("error", Some("invalid current version".to_owned()));
    };

    let release = match fetcher.fetch_latest() {
        Ok(r) => r,
        Err(FetchError::Offline(msg)) => return base("offline", Some(msg)),
        Err(FetchError::Invalid(msg)) => return base("error", Some(msg)),
    };

    if release.draft || release.prerelease {
        return base("up_to_date", None);
    }

    let Some(latest) = SemVer::parse(&release.tag_name) else {
        return base(
            "error",
            Some(format!("unparseable release tag '{}'", release.tag_name)),
        );
    };

    let release_url = if is_trusted_release_url(&release.html_url) {
        release.html_url.clone()
    } else {
        RELEASES_PAGE_URL.to_owned()
    };

    if !latest.is_newer_than(&current) {
        return UpdateStatus {
            status: "up_to_date".to_owned(),
            current_version: current_version.to_owned(),
            latest_version: Some(release.tag_name.trim_start_matches('v').to_owned()),
            release_url: Some(release_url),
            published_at: release.published_at,
            notes: None,
            asset: None,
            fallback_asset: None,
            os: os.to_owned(),
            arch: arch.to_owned(),
            error: None,
        };
    }

    let sums_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.as_str());
    let sums = sums_url.and_then(|u| fetcher.fetch_checksums(u));
    let (asset, fallback_asset) = select_assets(&release.assets, os, arch, sums.as_deref());
    let notes = {
        let trimmed = release.body.trim();
        if trimmed.is_empty() {
            None
        } else {
            let mut s = trimmed.chars().take(1200).collect::<String>();
            if trimmed.chars().count() > 1200 {
                s.push('…');
            }
            Some(s)
        }
    };

    UpdateStatus {
        status: "update_available".to_owned(),
        current_version: current_version.to_owned(),
        latest_version: Some(release.tag_name.trim_start_matches('v').to_owned()),
        release_url: Some(release_url),
        published_at: release.published_at,
        notes,
        asset,
        fallback_asset,
        os: os.to_owned(),
        arch: arch.to_owned(),
        error: None,
    }
}

struct CachedUpdate {
    checked_at: Instant,
    status: UpdateStatus,
}

static UPDATE_CACHE: OnceLock<Mutex<Option<CachedUpdate>>> = OnceLock::new();

pub fn check_latest(force: bool) -> UpdateStatus {
    let cache = UPDATE_CACHE.get_or_init(|| Mutex::new(None));
    if !force
        && let Ok(guard) = cache.lock()
        && let Some(entry) = guard.as_ref()
        && entry.checked_at.elapsed() < CACHE_TTL
    {
        return entry.status.clone();
    }
    let status = check_with_fetcher(
        &GitHubFetcher,
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    if status.status != "offline"
        && let Ok(mut guard) = cache.lock()
    {
        *guard = Some(CachedUpdate {
            checked_at: Instant::now(),
            status: status.clone(),
        });
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockFetcher(Result<GitHubRelease, FetchError>, Option<String>);

    impl ReleaseFetcher for MockFetcher {
        fn fetch_latest(&self) -> Result<GitHubRelease, FetchError> {
            match &self.0 {
                Ok(r) => Ok(r.clone()),
                Err(FetchError::Offline(m)) => Err(FetchError::Offline(m.clone())),
                Err(FetchError::Invalid(m)) => Err(FetchError::Invalid(m.clone())),
            }
        }
        fn fetch_checksums(&self, _url: &str) -> Option<String> {
            self.1.clone()
        }
    }

    #[test]
    fn semver_compares_stable_and_prerelease() {
        let a = SemVer::parse("0.2.0").unwrap();
        let b = SemVer::parse("v0.3.0").unwrap();
        let c = SemVer::parse("0.3.0-beta.1").unwrap();
        assert!(b.is_newer_than(&a));
        assert!(b.is_newer_than(&c));
        assert!(c.is_newer_than(&a));
        assert!(!a.is_newer_than(&b));
        assert!(!a.is_newer_than(&a));
        assert!(SemVer::parse("not-a-ver").is_none());
    }

    #[test]
    fn selects_windows_and_linux_assets_with_sha256() {
        let rel = GitHubRelease {
            tag_name: "v0.3.0".to_owned(),
            html_url: "https://github.com/NinjaShadowBoy/carrel/releases/tag/v0.3.0".to_owned(),
            body: "New features".to_owned(),
            published_at: Some("2026-12-21T00:00:00Z".to_owned()),
            draft: false,
            prerelease: false,
            assets: vec![
                GitHubAsset {
                    name: "Carrel_0.3.0_x64-setup.exe".to_owned(),
                    browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v0.3.0/Carrel_0.3.0_x64-setup.exe".to_owned(),
                    size: 1000,
                },
                GitHubAsset {
                    name: "carrel-v0.3.0-windows-x86_64.zip".to_owned(),
                    browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v0.3.0/carrel-v0.3.0-windows-x86_64.zip".to_owned(),
                    size: 900,
                },
                GitHubAsset {
                    name: "Carrel_0.3.0_amd64.AppImage".to_owned(),
                    browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v0.3.0/Carrel_0.3.0_amd64.AppImage".to_owned(),
                    size: 1100,
                },
                GitHubAsset {
                    name: "SHA256SUMS.txt".to_owned(),
                    browser_download_url: "https://github.com/NinjaShadowBoy/carrel/releases/download/v0.3.0/SHA256SUMS.txt".to_owned(),
                    size: 128,
                },
            ],
        };
        let hash = "a".repeat(64);
        let sums = format!("{hash}  Carrel_0.3.0_x64-setup.exe\n");
        let win = check_with_fetcher(
            &MockFetcher(Ok(rel.clone()), Some(sums)),
            "0.2.0",
            "windows",
            "x86_64",
        );
        assert_eq!(win.status, "update_available");
        assert_eq!(
            win.asset.as_ref().unwrap().name,
            "Carrel_0.3.0_x64-setup.exe"
        );
        assert_eq!(
            win.asset.as_ref().unwrap().sha256.as_deref(),
            Some(hash.as_str())
        );
        assert_eq!(
            win.fallback_asset.as_ref().unwrap().name,
            "carrel-v0.3.0-windows-x86_64.zip"
        );

        let lin = check_with_fetcher(&MockFetcher(Ok(rel), None), "0.2.0", "linux", "x86_64");
        assert_eq!(
            lin.asset.as_ref().unwrap().name,
            "Carrel_0.3.0_amd64.AppImage"
        );
    }

    #[test]
    fn offline_and_untrusted_urls_degrade_safely() {
        let off = check_with_fetcher(
            &MockFetcher(Err(FetchError::Offline("dns".to_owned())), None),
            "0.2.0",
            "linux",
            "x86_64",
        );
        assert_eq!(off.status, "offline");
        assert!(!is_trusted_release_url("https://evil.example/carrel.exe"));
        assert!(!is_trusted_release_url(
            "http://github.com/NinjaShadowBoy/carrel/x"
        ));
    }
}
