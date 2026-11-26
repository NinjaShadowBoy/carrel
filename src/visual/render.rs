//! Production D2/PlantUML engines behind injectable process and probe seams.

use super::VisualError;
use super::engine::DiagramEngine;
use crate::fsutil;
pub use crate::procutil::{CommandOutput, CommandSpec};
use crate::procutil::{CommandRunner as _, find_in_path};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub const PLANTUML_VERSION: &str = "1.2026.2";

/// Go's `model.PlantUMLInfo`, used by `GET /api/app`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct PlantUmlInfo {
    pub java: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub java_version: String,
    pub jar: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jar_version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct D2Info {
    pub installed: bool,
    pub managed: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
}

fn d2_exe_name() -> &'static str {
    if cfg!(windows) { "d2.exe" } else { "d2" }
}

pub fn managed_d2_path_in(tools_dir: &Path) -> PathBuf {
    tools_dir.join("d2").join("bin").join(d2_exe_name())
}

pub fn find_d2_in(tools_dir: &Path) -> Option<PathBuf> {
    if let Some(value) = env::var_os("CARREL_D2_BIN").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(value);
        if p.is_file() {
            return Some(p);
        }
    }
    let managed = managed_d2_path_in(tools_dir);
    if managed.is_file() {
        return Some(managed);
    }
    let names: &[&str] = if cfg!(windows) {
        &["d2.exe", "d2"]
    } else {
        &["d2"]
    };
    find_in_path(names)
}

fn d2_release_asset_suffix() -> Result<String, VisualError> {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return Err(VisualError::Invalid(format!(
            "D2 has no prebuilt archive for {}",
            std::env::consts::OS
        )));
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "amd64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return Err(VisualError::Invalid(format!(
            "D2 has no prebuilt archive for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )));
    };
    Ok(format!("-{os}-{arch}.tar.gz"))
}

static D2_CACHE: OnceLock<Mutex<Option<D2Info>>> = OnceLock::new();
static D2_REFRESHING: AtomicBool = AtomicBool::new(false);
static D2_INSTALL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn fast_d2_in(tools_dir: &Path) -> D2Info {
    let found = find_d2_in(tools_dir);
    let managed_path = managed_d2_path_in(tools_dir);
    let managed = found.as_ref().is_some_and(|p| p == &managed_path);
    D2Info {
        installed: found.is_some(),
        managed,
        version: String::new(),
        path: found
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

fn d2_cache_valid(cached: &D2Info) -> bool {
    !cached.installed || cached.path.is_empty() || Path::new(&cached.path).is_file()
}

pub fn detect_d2_in(tools_dir: &Path, force: bool) -> D2Info {
    let cache = D2_CACHE.get_or_init(|| Mutex::new(None));
    if !force
        && let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone()
        && d2_cache_valid(&cached)
    {
        return cached;
    }
    let found = find_d2_in(tools_dir);
    let managed_path = managed_d2_path_in(tools_dir);
    let managed = found.as_ref().is_some_and(|p| p == &managed_path);
    let version = found
        .as_deref()
        .and_then(|bin| {
            let spec =
                CommandSpec::new(bin.to_string_lossy().into_owned(), ["--version".to_owned()]);
            let out = SystemCommandRunner.run(&spec).ok()?;
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if s.is_empty() {
                None
            } else {
                Some(s.lines().next().unwrap_or("").trim().to_owned())
            }
        })
        .unwrap_or_default();
    let info = D2Info {
        installed: found.is_some(),
        managed,
        version,
        path: found
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(info.clone());
    info
}

pub fn detect_d2(force: bool) -> D2Info {
    let tools = crate::config::config_dir().join("tools");
    if !force {
        let cache = D2_CACHE.get_or_init(|| Mutex::new(None));
        if let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            if d2_cache_valid(&cached) {
                return cached;
            }
            *cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        if D2_REFRESHING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let bg_tools = tools.clone();
            let _ = std::thread::Builder::new()
                .name("carrel-detect-d2".into())
                .spawn(move || {
                    let _ = detect_d2_in(&bg_tools, true);
                    D2_REFRESHING.store(false, Ordering::Release);
                });
        }
        return fast_d2_in(&tools);
    }
    detect_d2_in(&tools, true)
}

fn unpack_d2_tar_gz(archive: &Path, target_name: &str, dest: &Path) -> Result<(), VisualError> {
    let file = fs::File::open(archive)?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(gz);
    for entry in tar
        .entries()
        .map_err(|e| VisualError::Invalid(format!("D2 archive is invalid: {e}")))?
    {
        let mut entry =
            entry.map_err(|e| VisualError::Invalid(format!("D2 archive is invalid: {e}")))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let Ok(path) = entry.path() else {
            continue;
        };
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(VisualError::Invalid(format!(
                "unsafe path in D2 archive: {}",
                path.display()
            )));
        }
        if path.file_name().and_then(|n| n.to_str()) == Some(target_name) {
            let mut out = fs::File::create(dest)?;
            std::io::copy(&mut entry, &mut out)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(dest, fs::Permissions::from_mode(0o755))?;
            }
            return Ok(());
        }
    }
    Err(VisualError::Invalid(format!(
        "D2 archive contains no {target_name}"
    )))
}

pub fn install_d2_in(
    tools_dir: &Path,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<PathBuf, VisualError> {
    let _guard = D2_INSTALL_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dest = managed_d2_path_in(tools_dir);
    let suffix = d2_release_asset_suffix()?;
    progress.log("Looking up the latest D2 release on GitHub");
    let rel_bytes = downloader.get(
        "https://api.github.com/repos/terrastruct/d2/releases/latest",
        Some("application/vnd.github+json"),
    )?;
    let release: serde_json::Value = serde_json::from_slice(&rel_bytes)
        .map_err(|e| VisualError::Invalid(format!("D2 release response: {e}")))?;
    let asset = release
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.ends_with(&suffix))
            })
        })
        .ok_or_else(|| VisualError::Invalid(format!("no D2 release asset matching *{suffix}")))?;
    let url = asset
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| VisualError::Invalid("missing D2 asset download URL".to_owned()))?;
    let expected_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    progress.log(&format!(
        "Downloading {url} ({:.1} MB)",
        expected_size as f64 / 1_000_000.0
    ));
    let archive_bytes = downloader.get(url, None)?;
    if expected_size > 0 && archive_bytes.len() as u64 != expected_size {
        return Err(VisualError::Invalid(format!(
            "D2 download incomplete: {} of {expected_size} bytes",
            archive_bytes.len()
        )));
    }
    let bin_dir = dest
        .parent()
        .ok_or_else(|| VisualError::Invalid("invalid tools path".to_owned()))?;
    fs::create_dir_all(bin_dir)?;
    let part = bin_dir.join("d2.tar.gz.part");
    fs::write(&part, &archive_bytes)?;
    let tmp_exe = dest.with_extension("new");
    let _ = fs::remove_file(&tmp_exe);
    let target_name = d2_exe_name();
    let res = unpack_d2_tar_gz(&part, target_name, &tmp_exe);
    let _ = fs::remove_file(&part);
    res?;
    let _ = fs::remove_file(&dest);
    if let Err(e) = fs::rename(&tmp_exe, &dest) {
        let _ = fs::remove_file(&tmp_exe);
        return Err(e.into());
    }
    progress.log(&format!("Installed D2 at {}", dest.display()));
    Ok(dest)
}

pub fn install_d2(progress: &dyn Progress) -> Result<PathBuf, VisualError> {
    install_d2_in(
        &crate::config::config_dir().join("tools"),
        &HttpDownloader,
        progress,
    )
}

pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, VisualError>;
}

/// The real process runner; Windows helpers must not pop a console window.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, VisualError> {
        crate::procutil::SystemCommandRunner
            .run(spec)
            .map_err(VisualError::Io)
    }
}

/// Java/jar discovery and version output, injectable for offline tests.
pub trait ToolProbe: Send + Sync {
    fn java(&self) -> Option<PathBuf>;
    fn jar(&self) -> Option<PathBuf>;
    fn version(&self, spec: &CommandSpec) -> Option<String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemToolProbe;

impl ToolProbe for SystemToolProbe {
    fn java(&self) -> Option<PathBuf> {
        find_java()
    }

    fn jar(&self) -> Option<PathBuf> {
        let configured = crate::config::Config::load()
            .settings
            .get("plantuml_jar")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_owned();
        find_jar(&configured)
    }

    fn version(&self, spec: &CommandSpec) -> Option<String> {
        let output = SystemCommandRunner.run(spec).ok()?;
        let text = String::from_utf8_lossy(&output.stderr);
        if spec.args.iter().any(|arg| arg == "-version")
            && spec
                .args
                .iter()
                .any(|arg| arg.contains("plantuml.include.path"))
        {
            parse_jar_version(&text)
        } else {
            parse_java_version(&text)
        }
    }
}

/// `$JAVA_HOME/bin/java`, then PATH, then the usual macOS Homebrew locations.
pub fn find_java() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    if let Some(home) = env::var_os("JAVA_HOME")
        && !home.is_empty()
    {
        let candidate = PathBuf::from(home).join("bin").join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(found) = find_in_path(&[exe]) {
        return Some(found);
    }
    #[cfg(target_os = "macos")]
    for candidate in [
        "/opt/homebrew/opt/openjdk/bin/java",
        "/usr/local/opt/openjdk/bin/java",
    ] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn version_parts(value: &str) -> [u32; 3] {
    let mut parts = [0; 3];
    for (slot, part) in parts.iter_mut().zip(value.split('.')) {
        *slot = part.parse().unwrap_or(0);
    }
    parts
}

fn jar_file_version(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix("plantuml-")?;
    let version = rest.strip_suffix(".jar")?;
    let parts = version.split('.').collect::<Vec<_>>();
    (parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
    .then(|| version.to_owned())
}

/// `$CARREL_PLANTUML_JAR`, the configured path, then the newest cached jar.
pub fn find_jar(configured: &str) -> Option<PathBuf> {
    for candidate in [
        env::var("CARREL_PLANTUML_JAR").ok(),
        Some(configured.to_owned()),
    ] {
        let Some(value) = candidate else { continue };
        if value.is_empty() {
            continue;
        }
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }
    let tools = crate::config::config_dir().join("tools");
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(tools)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let version = jar_file_version(&entry.path())?;
            Some((version, entry.path()))
        })
        .collect();
    found.sort_by_key(|a| version_parts(&a.0));
    found.pop().map(|(_, path)| path)
}

pub fn java_version_command(java: &Path) -> CommandSpec {
    CommandSpec::new(java.to_string_lossy().into_owned(), ["-version".to_owned()])
}

pub fn jar_version_command(java: &Path, jar: &Path) -> CommandSpec {
    CommandSpec::new(
        java.to_string_lossy().into_owned(),
        [
            "-Djava.awt.headless=true".to_owned(),
            "-jar".to_owned(),
            jar.to_string_lossy().into_owned(),
            "-version".to_owned(),
        ],
    )
}

pub fn parse_java_version(output: &str) -> Option<String> {
    let start = output.find("version \"")? + "version \"".len();
    let rest = &output[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

pub fn parse_jar_version(output: &str) -> Option<String> {
    let start = output.find("PlantUML version ")? + "PlantUML version ".len();
    let rest = output[start..].trim_start();
    let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    Some(rest[..end].to_owned())
}

static PLANT_CACHE: OnceLock<Mutex<Option<PlantUmlInfo>>> = OnceLock::new();
static PLANT_REFRESHING: AtomicBool = AtomicBool::new(false);

fn fast_plantuml_info() -> PlantUmlInfo {
    let java = SystemToolProbe.java();
    let jar = SystemToolProbe.jar();
    let jar_version = jar
        .as_deref()
        .and_then(jar_file_version)
        .unwrap_or_default();
    PlantUmlInfo {
        java: java.is_some(),
        java_version: String::new(),
        jar: jar.is_some(),
        jar_version,
    }
}

fn probe_info(probe: &dyn ToolProbe) -> PlantUmlInfo {
    let java = probe.java();
    let jar = probe.jar();
    let java_version = java
        .as_deref()
        .and_then(|path| probe.version(&java_version_command(path)))
        .unwrap_or_default();
    let jar_version = jar
        .as_deref()
        .and_then(jar_file_version)
        .or_else(|| {
            java.as_deref()
                .zip(jar.as_deref())
                .and_then(|(java, jar)| probe.version(&jar_version_command(java, jar)))
        })
        .unwrap_or_default();
    PlantUmlInfo {
        java: java.is_some(),
        java_version,
        jar: jar.is_some(),
        jar_version,
    }
}

/// Cached like Go's `plantInfo`; `force = true` re-probes for `?refresh=1`.
pub fn detect_plantuml_with(probe: &dyn ToolProbe, force: bool) -> PlantUmlInfo {
    let cache = PLANT_CACHE.get_or_init(|| Mutex::new(None));
    if !force
        && let Some(cached) = cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    {
        return cached;
    }
    let info = probe_info(probe);
    *cache.lock().unwrap_or_else(|error| error.into_inner()) = Some(info.clone());
    info
}

pub fn detect_plantuml(force: bool) -> PlantUmlInfo {
    if !force {
        let cache = PLANT_CACHE.get_or_init(|| Mutex::new(None));
        if let Some(cached) = cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
        {
            if !cached.jar || SystemToolProbe.jar().is_some() {
                return cached;
            }
            *cache.lock().unwrap_or_else(|error| error.into_inner()) = None;
        }
        if PLANT_REFRESHING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = std::thread::Builder::new()
                .name("carrel-detect-plantuml".into())
                .spawn(|| {
                    let _ = detect_plantuml_with(&SystemToolProbe, true);
                    PLANT_REFRESHING.store(false, Ordering::Release);
                });
        }
        return fast_plantuml_info();
    }
    detect_plantuml_with(&SystemToolProbe, true)
}

/// GitHub release lookup/download, injectable so tests never use the network.
pub trait Downloader: Send + Sync {
    fn get(&self, url: &str, accept: Option<&str>) -> Result<Vec<u8>, VisualError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HttpDownloader;

impl Downloader for HttpDownloader {
    fn get(&self, url: &str, accept: Option<&str>) -> Result<Vec<u8>, VisualError> {
        let mut response = crate::procutil::http_get_retry(url, accept, 120)
            .map_err(|error| VisualError::Invalid(format!("HTTP request failed: {error}")))?;
        response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|error| VisualError::Invalid(format!("HTTP body failed: {error}")))
    }
}

pub trait Progress: Send + Sync {
    fn log(&self, message: &str);
}

impl<F: Fn(&str) + Send + Sync> Progress for F {
    fn log(&self, message: &str) {
        self(message);
    }
}

/// Download the pinned jar into `tools_dir`, verifying size and replacing atomically.
pub fn install_plantuml_in(
    tools_dir: &Path,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<PathBuf, VisualError> {
    let dest = tools_dir.join(format!("plantuml-{PLANTUML_VERSION}.jar"));
    if dest.metadata().is_ok_and(|meta| meta.len() > 1 << 20) {
        progress.log(&format!("Already installed: {}", dest.display()));
        return Ok(dest);
    }
    let asset = format!("plantuml-{PLANTUML_VERSION}.jar");
    let api =
        format!("https://api.github.com/repos/plantuml/plantuml/releases/tags/v{PLANTUML_VERSION}");
    progress.log(&format!(
        "Looking up the release {PLANTUML_VERSION} on GitHub"
    ));
    let release = downloader.get(&api, Some("application/vnd.github+json"))?;
    let release: serde_json::Value = serde_json::from_slice(&release)
        .map_err(|error| VisualError::Invalid(format!("release response: {error}")))?;
    let mut url = String::new();
    let mut size = 0_u64;
    if let Some(assets) = release.get("assets").and_then(|value| value.as_array()) {
        for candidate in assets {
            if candidate.get("name").and_then(|v| v.as_str()) == Some(asset.as_str()) {
                url = candidate
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned();
                size = candidate
                    .get("size")
                    .and_then(|v| v.as_u64())
                    .unwrap_or_default();
                break;
            }
        }
    }
    if url.is_empty() {
        return Err(VisualError::Invalid(format!(
            "release v{PLANTUML_VERSION} has no asset {asset}"
        )));
    }
    progress.log(&format!(
        "Downloading {url} ({:.1} MB)",
        size as f64 / 1_000_000.0
    ));
    let bytes = downloader.get(&url, None)?;
    if size > 0 && bytes.len() as u64 != size {
        return Err(VisualError::Invalid(format!(
            "download incomplete: {} of {size} bytes",
            bytes.len()
        )));
    }
    fs::create_dir_all(tools_dir)?;
    let part = dest.with_extension("jar.part");
    fs::write(&part, &bytes)?;
    if let Err(error) = fs::rename(&part, &dest) {
        let _ = fs::remove_file(&part);
        return Err(error.into());
    }
    progress.log(&format!("Installed {}", dest.display()));
    Ok(dest)
}

pub fn install_plantuml(progress: &dyn Progress) -> Result<PathBuf, VisualError> {
    install_plantuml_in(
        &crate::config::config_dir().join("tools"),
        &HttpDownloader,
        progress,
    )
}

/// PlantUML's `-pipe` error format, as `<file>:<line>: <message>`.
pub fn plantuml_error(file: &str, stderr: &str, failed: bool) -> String {
    let text = stderr.trim().replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() >= 2
        && lines[0].trim() == "ERROR"
        && let Ok(line) = lines[1].trim().parse::<i32>()
    {
        let mut message = lines[2..].join(" ").trim().to_owned();
        if message.is_empty() {
            message = "syntax error".to_owned();
        }
        return format!("{file}:{}: {message}", line + 1);
    }
    let detail = if text.is_empty() && failed {
        "process failed".to_owned()
    } else {
        text
    };
    format!("{file}: {detail}")
}

/// Go's standard D2 classes, prepended when the source declares none.
pub const D2_PRELUDE: &str = r##"classes: {
  focus: { style: { fill: "#EFF6FF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 8; shadow: false } }
  external: { style: { fill: "transparent"; stroke: "#94A3B8"; stroke-dash: 4; border-radius: 8 } }
  ok: { style: { fill: "#ECF8F0"; stroke: "#15803D"; stroke-width: 2; border-radius: 8 } }
  warn: { style: { fill: "#FDF6E3"; stroke: "#A15C07"; stroke-width: 2; border-radius: 8 } }
  danger: { style: { fill: "#FDF0F0"; stroke: "#B91C1C"; stroke-width: 2; border-radius: 8 } }
  muted: { style: { fill: "transparent"; stroke: "#CBD5E1"; stroke-dash: 3; border-radius: 8 } }
  c4_person: { shape: person; style: { fill: "#FFFFFF"; stroke: "#1D4ED8"; stroke-width: 2 } }
  c4_system: { style: { fill: "transparent"; stroke: "#1D4ED8"; stroke-width: 2; border-radius: 8 } }
  c4_container: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 8; double-border: true } }
  c4_component: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 6 } }
  c4_db: { shape: cylinder; style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2 } }
  c4_boundary: { style: { fill: "transparent"; stroke: "#94A3B8"; stroke-width: 2; stroke-dash: 5; border-radius: 10 } }
  c4_optional: { style: { fill: "transparent"; stroke: "#94A3B8"; stroke-width: 2; stroke-dash: 5; border-radius: 8 } }
  folder: { shape: package; style: { fill: "#FFFFFF"; stroke: "#64748B"; stroke-width: 2 } }
  cloud: { shape: cloud; style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2 } }
  container: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 8; double-border: true } }
  server: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 6; multiple: true } }
  db: { shape: cylinder; style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2 } }
  queue: { shape: queue; style: { fill: "#FFFFFF"; stroke: "#A15C07"; stroke-width: 2 } }
  doc: { shape: document; style: { fill: "#FFFFFF"; stroke: "#64748B"; stroke-width: 2 } }
  service: { shape: hexagon; style: { fill: "#FFFFFF"; stroke: "#15803D"; stroke-width: 2 } }
  actor: { shape: person; style: { fill: "#FFFFFF"; stroke: "#1D4ED8"; stroke-width: 2 } }
  decision: { shape: diamond; style: { fill: "#FFFFFF"; stroke: "#A15C07"; stroke-width: 2 } }
  storage: { shape: stored_data; style: { fill: "#FFFFFF"; stroke: "#64748B"; stroke-width: 2 } }
  card: { style: { fill: "#FFFFFF"; stroke: "#CBD5E1"; stroke-width: 2; border-radius: 8 } }
  flow: { style: { animated: true; stroke-width: 2 } }
}
"##;

pub fn prepare_d2_source(source: &str) -> String {
    if source.contains("classes:") {
        source.to_owned()
    } else {
        format!("{D2_PRELUDE}{source}")
    }
}

pub fn d2_command(program: &str, source: &str) -> CommandSpec {
    let mut spec = CommandSpec::new(program, ["-".to_owned(), "-".to_owned()]);
    spec.stdin = Some(prepare_d2_source(source).into_bytes());
    spec
}

pub fn plantuml_command(
    java: &Path,
    jar: &Path,
    include_dir: &Path,
    source: &[u8],
    cwd: &Path,
) -> CommandSpec {
    let mut spec = CommandSpec::new(
        java.to_string_lossy().into_owned(),
        [
            "-Djava.awt.headless=true".to_owned(),
            format!("-Dplantuml.include.path={}", include_dir.display()),
            "-jar".to_owned(),
            jar.to_string_lossy().into_owned(),
            "-charset".to_owned(),
            "UTF-8".to_owned(),
            "-tsvg".to_owned(),
            "-pipe".to_owned(),
        ],
    );
    spec.stdin = Some(source.to_vec());
    spec.cwd = Some(cwd.to_path_buf());
    spec
}

/// Mark D2 output for the frontend's adaptive theme rules, as Go does.
pub fn stamp_d2_svg(svg: &[u8]) -> Vec<u8> {
    let mut text = String::from_utf8_lossy(svg).into_owned();
    if text.contains("data-carrel-engine=") {
        return text.into_bytes();
    }
    let Some(open) = text.find("<svg") else {
        return svg.to_vec();
    };
    let Some(end) = text[open..].find('>').map(|at| open + at) else {
        return svg.to_vec();
    };
    text.insert_str(
        end,
        r#" data-carrel-engine="d2" data-carrel-theme="adaptive""#,
    );
    text.into_bytes()
}

/// Real D2 and PlantUML execution; every process goes through `CommandRunner`.
#[derive(Clone)]
pub struct ProductionDiagramEngine {
    base: PathBuf,
    runner: Arc<dyn CommandRunner>,
    java: Option<PathBuf>,
    jar: Option<PathBuf>,
    include_dir: PathBuf,
    d2_bin: Option<String>,
    auto_install: bool,
}

impl ProductionDiagramEngine {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        let info = detect_plantuml(false);
        let java = info.java.then(find_java).flatten();
        let jar = info.jar.then(|| find_jar("")).flatten();
        let tools_dir = crate::config::config_dir().join("tools");
        let d2_bin = find_d2_in(&tools_dir).map(|p| p.to_string_lossy().into_owned());
        Self {
            base: base.into(),
            runner: Arc::new(SystemCommandRunner),
            java,
            jar,
            include_dir: crate::config::runtime_assets_dir(),
            d2_bin,
            auto_install: true,
        }
    }

    /// Full injection seam; `java`/`jar` may be `None` to test clean errors.
    pub fn with_tools(
        base: impl Into<PathBuf>,
        runner: Arc<dyn CommandRunner>,
        java: Option<PathBuf>,
        jar: Option<PathBuf>,
        include_dir: impl Into<PathBuf>,
        d2_bin: impl Into<String>,
    ) -> Self {
        let d2 = d2_bin.into();
        Self {
            base: base.into(),
            runner,
            java,
            jar,
            include_dir: include_dir.into(),
            d2_bin: (!d2.is_empty()).then_some(d2),
            auto_install: false,
        }
    }

    fn can_auto_install(&self) -> bool {
        self.auto_install && env::var("CARREL_NO_AUTO_INSTALL").ok().as_deref() != Some("1")
    }
}

impl DiagramEngine for ProductionDiagramEngine {
    fn render_d2(&self, _file: &str, src: &[u8]) -> Result<Vec<u8>, VisualError> {
        let bin = if let Some(b) = &self.d2_bin {
            b.clone()
        } else if self.can_auto_install() {
            let installed = install_d2(&|msg: &str| tracing::info!(tool = "d2", "{msg}"))?;
            detect_d2(true);
            installed.to_string_lossy().into_owned()
        } else {
            return Err(VisualError::Invalid(
                "D2 is not installed (run `carrel tools install d2` or install from https://d2lang.com)"
                    .to_owned(),
            ));
        };
        let spec = d2_command(&bin, &String::from_utf8_lossy(src));
        let output = self.runner.run(&spec)?;
        if !output.success {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(VisualError::Invalid(format!(
                "D2 failed: {}",
                if detail.is_empty() {
                    "non-zero exit status"
                } else {
                    &detail
                }
            )));
        }
        if output.stdout.is_empty() {
            return Err(VisualError::Invalid("D2 produced no output".to_owned()));
        }
        Ok(stamp_d2_svg(&output.stdout))
    }

    fn render_puml(&self, file: &str) -> Result<Vec<u8>, VisualError> {
        let java = self.java.as_deref().ok_or_else(|| {
            VisualError::Invalid(
                "Java not found: install a Java 11+ runtime (for example Microsoft OpenJDK or Temurin), then try again"
                    .to_owned(),
            )
        })?;
        let auto_jar = if self.jar.is_none() && self.can_auto_install() {
            install_plantuml(&|msg: &str| tracing::info!(tool = "plantuml", "{msg}"))
                .ok()
                .inspect(|_| {
                    detect_plantuml(true);
                })
        } else {
            None
        };
        let jar = self.jar.as_deref().or(auto_jar.as_deref()).ok_or_else(|| {
            VisualError::Invalid(
                "PlantUML is not installed: open Carrel > Settings and install PlantUML".to_owned(),
            )
        })?;
        let path = fsutil::safe_join(&self.base, file)?;
        let source = fs::read(&path)?;
        let spec = plantuml_command(
            java,
            jar,
            &self.include_dir,
            &source,
            path.parent().unwrap_or(&self.base),
        );
        let output = self.runner.run(&spec)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.success || stderr.contains("ERROR") {
            return Err(VisualError::Invalid(plantuml_error(
                &path.to_string_lossy(),
                &stderr,
                !output.success,
            )));
        }
        if output.stdout.is_empty() {
            return Err(VisualError::Invalid(format!(
                "{}: PlantUML produced no output",
                path.display()
            )));
        }
        Ok(output.stdout)
    }

    fn resolve_asset(&self, spec: &str, out_path: &Path) -> Result<(), VisualError> {
        let cache = crate::config::config_dir().join("tools").join("icons");
        crate::assets::fetch(&cache, spec, out_path, crate::assets::DEFAULT_SIZE)
            .map(|_| ())
            .map_err(VisualError::Invalid)
    }

    fn note_render(&self, event: &super::engine::RenderEvent) -> Result<(), VisualError> {
        super::note_render_event(Path::new(&event.file), &event.engine, event.redrawn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeRunner {
        output: CommandOutput,
        calls: Mutex<Vec<CommandSpec>>,
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, VisualError> {
            self.calls.lock().unwrap().push(spec.clone());
            Ok(self.output.clone())
        }
    }

    struct FakeDownloader {
        release: Vec<u8>,
        jar: Vec<u8>,
    }

    impl Downloader for FakeDownloader {
        fn get(&self, url: &str, _accept: Option<&str>) -> Result<Vec<u8>, VisualError> {
            if url.contains("api.github.com") {
                Ok(self.release.clone())
            } else {
                Ok(self.jar.clone())
            }
        }
    }

    #[test]
    fn command_builders_and_parsers() {
        let java = Path::new("java");
        let jar = Path::new("plantuml.jar");
        let puml = plantuml_command(
            java,
            jar,
            Path::new("runtime"),
            b"@startuml",
            Path::new("diagrams"),
        );
        assert_eq!(puml.args[0], "-Djava.awt.headless=true");
        assert!(puml.args.iter().any(|a| a == "-tsvg"));
        assert_eq!(puml.stdin.as_deref(), Some(b"@startuml".as_slice()));
        assert_eq!(puml.cwd.as_deref(), Some(Path::new("diagrams")));
        let d2 = d2_command("d2", "a -> b");
        assert_eq!(d2.args, vec!["-", "-"]);
        assert!(
            String::from_utf8(d2.stdin.unwrap())
                .unwrap()
                .contains(D2_PRELUDE)
        );
        assert_eq!(
            parse_java_version("openjdk version \"21.0.2\" 2024"),
            Some("21.0.2".into())
        );
        assert_eq!(
            parse_jar_version("PlantUML version 1.2026.2\n"),
            Some("1.2026.2".into())
        );
        assert_eq!(
            plantuml_error("a.puml", "ERROR\n3\nbad token\n", false),
            "a.puml:4: bad token"
        );
    }

    #[test]
    fn d2_output_is_marked_and_engine_runs_through_seam() {
        let runner = Arc::new(FakeRunner {
            output: CommandOutput {
                stdout: b"<svg><g/></svg>".to_vec(),
                stderr: Vec::new(),
                success: true,
            },
            calls: Mutex::new(Vec::new()),
        });
        let engine = ProductionDiagramEngine::with_tools(
            "diagrams",
            runner.clone(),
            None,
            None,
            "runtime",
            "d2-test",
        );
        let svg = engine.render_d2("a.d2", b"a -> b").unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.contains("data-carrel-engine=\"d2\""));
        assert!(svg.contains("data-carrel-theme=\"adaptive\""));
        assert_eq!(runner.calls.lock().unwrap()[0].program, "d2-test");
    }

    #[test]
    fn install_uses_pinned_asset_and_verifies_size() {
        let tmp = tempfile::tempdir().unwrap();
        let jar = vec![b'x'; 1024];
        let release = format!(
            r#"{{"assets":[{{"name":"plantuml-{PLANTUML_VERSION}.jar","browser_download_url":"https://example.test/jar","size":{}}}]}}"#,
            jar.len()
        )
        .into_bytes();
        let messages = Mutex::new(Vec::new());
        install_plantuml_in(
            &tmp.path().join("tools"),
            &FakeDownloader { release, jar },
            &|line: &str| messages.lock().unwrap().push(line.to_owned()),
        )
        .unwrap();
        let installed = tmp
            .path()
            .join("tools")
            .join(format!("plantuml-{PLANTUML_VERSION}.jar"));
        assert_eq!(fs::read(&installed).unwrap().len(), 1024);
        assert!(
            messages
                .lock()
                .unwrap()
                .iter()
                .any(|m| m.contains("Installed"))
        );
        assert!(!installed.with_extension("jar.part").exists());
    }

    #[test]
    fn probe_is_cached_until_forced() {
        struct CountingProbe(Mutex<usize>);
        impl ToolProbe for CountingProbe {
            fn java(&self) -> Option<PathBuf> {
                *self.0.lock().unwrap() += 1;
                None
            }
            fn jar(&self) -> Option<PathBuf> {
                None
            }
            fn version(&self, _: &CommandSpec) -> Option<String> {
                None
            }
        }
        let probe = CountingProbe(Mutex::new(0));
        detect_plantuml_with(&probe, true);
        let after_first = *probe.0.lock().unwrap();
        assert!(after_first >= 1);
        detect_plantuml_with(&probe, false);
        assert_eq!(*probe.0.lock().unwrap(), after_first);
        detect_plantuml_with(&probe, true);
        assert!(*probe.0.lock().unwrap() > after_first);
    }

    #[test]
    fn install_d2_unpacks_tar_gz_and_rejects_traversal() {
        let suffix = d2_release_asset_suffix().unwrap();
        let exe = d2_exe_name();
        let build_targz = |entry_path: &str, content: &[u8]| -> Vec<u8> {
            let mut hdr = tar::Header::new_gnu();
            hdr.set_size(content.len() as u64);
            hdr.set_mode(0o755);
            hdr.set_cksum();
            let mut ar = tar::Builder::new(flate2::write::GzEncoder::new(
                Vec::new(),
                flate2::Compression::default(),
            ));
            ar.append_data(&mut hdr, entry_path, content).unwrap();
            ar.into_inner().unwrap().finish().unwrap()
        };

        let archive = build_targz(&format!("d2-v0.6.9/bin/{exe}"), b"fake d2 binary");
        let release = format!(
            r#"{{"assets":[{{"name":"d2-v0.6.9{suffix}","browser_download_url":"https://example.test/d2.tar.gz","size":{}}}]}}"#,
            archive.len()
        )
        .into_bytes();
        let tmp = tempfile::tempdir().unwrap();
        let installed = install_d2_in(
            &tmp.path().join("tools"),
            &FakeDownloader {
                release,
                jar: archive,
            },
            &|_: &str| {},
        )
        .unwrap();
        assert_eq!(installed, managed_d2_path_in(&tmp.path().join("tools")));
        assert_eq!(fs::read(&installed).unwrap(), b"fake d2 binary");

        // write raw tar bytes with '../evil'
        let mut raw = Vec::new();
        {
            let mut h = [0u8; 512];
            let name = b"../evil";
            h[..name.len()].copy_from_slice(name);
            let mode = b"0000755\0";
            h[100..108].copy_from_slice(mode);
            let size = b"00000000003\0";
            h[124..136].copy_from_slice(size);
            let mtime = b"00000000000\0";
            h[136..148].copy_from_slice(mtime);
            h[148..156].fill(b' ');
            h[156] = b'0';
            let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
            let chk = format!("{sum:06o}\0 ");
            h[148..156].copy_from_slice(chk.as_bytes());
            use std::io::Write as _;
            let mut gz = flate2::write::GzEncoder::new(&mut raw, flate2::Compression::default());
            gz.write_all(&h).unwrap();
            let mut block = [0u8; 512];
            block[..3].copy_from_slice(b"bad");
            gz.write_all(&block).unwrap();
            gz.write_all(&[0u8; 1024]).unwrap();
            gz.finish().unwrap();
        }
        let part = tmp.path().join("bad.tar.gz");
        fs::write(&part, &raw).unwrap();
        assert!(unpack_d2_tar_gz(&part, exe, &tmp.path().join("out")).is_err());
    }
}
