//! Production D2/PlantUML engines behind injectable process and probe seams.

use super::VisualError;
use super::engine::DiagramEngine;
use super::{d2, puml, source};
use crate::download::{Downloader, HttpDownloader, Progress};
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

pub const PLANTUML_VERSION: &str = "1.2026.10";

/// Go's `model.PlantUMLInfo`, used by `GET /api/app`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct PlantUmlInfo {
    /// The native program is installed: neither Java nor the jar is needed.
    pub native: bool,
    pub java: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub java_version: String,
    pub jar: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jar_version: String,
}

impl PlantUmlInfo {
    pub fn ready(&self) -> bool {
        self.native || (self.java && self.jar)
    }
}

/// Release asset with PlantUML as a native program. Other platforms use Java.
fn native_plantuml_asset() -> Option<String> {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-amd64",
        ("linux", "aarch64") => "linux-arm64",
        ("macos", "aarch64") => "macos-arm64",
        ("windows", "x86_64") => "windows-amd64",
        _ => return None,
    };
    Some(format!("native-plantuml-{platform}-{PLANTUML_VERSION}.zip"))
}

fn native_plantuml_path_in(tools_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) {
        "plantuml.exe"
    } else {
        "plantuml"
    };
    tools_dir
        .join(format!("plantuml-{PLANTUML_VERSION}"))
        .join(exe)
}

/// `$CARREL_PLANTUML_BIN`, then the program Carrel installed.
pub fn find_native_plantuml_in(tools_dir: &Path) -> Option<PathBuf> {
    env::var_os("CARREL_PLANTUML_BIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .chain([native_plantuml_path_in(tools_dir)])
        .find(|p| p.is_file())
}

fn find_native_plantuml() -> Option<PathBuf> {
    find_native_plantuml_in(&crate::config::config_dir().join("tools"))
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
    let rel_bytes = downloader
        .get(
            "https://api.github.com/repos/terrastruct/d2/releases/latest",
            Some("application/vnd.github+json"),
        )
        .map_err(|error| VisualError::Invalid(error.to_string()))?;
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
    let archive_bytes = downloader
        .get(url, None)
        .map_err(|error| VisualError::Invalid(error.to_string()))?;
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
    fn native(&self) -> bool {
        false
    }
    fn java(&self) -> Option<PathBuf>;
    fn jar(&self) -> Option<PathBuf>;
    fn version(&self, spec: &CommandSpec) -> Option<String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemToolProbe;

impl ToolProbe for SystemToolProbe {
    fn native(&self) -> bool {
        find_native_plantuml().is_some()
    }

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

/// `$JAVA_HOME/bin/java`, then PATH, then the usual macOS Homebrew locations,
/// then the copy Carrel downloaded.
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
    if let Some(found) = find_in_path(&[exe])
        && !is_macos_java_stub(&found)
    {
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
    find_managed_java_in(&crate::config::config_dir().join("tools"))
}

/// Every Mac has `/usr/bin/java`. Without a Java installation it only opens a
/// window that asks for one.
fn is_macos_java_stub(found: &Path) -> bool {
    if !cfg!(target_os = "macos") || found != Path::new("/usr/bin/java") {
        return false;
    }
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    ![PathBuf::from("/"), home].iter().any(|root| {
        fs::read_dir(root.join("Library/Java/JavaVirtualMachines"))
            .is_ok_and(|mut found| found.next().is_some())
    })
}

/// The Java that Carrel downloaded. macOS archives keep it in `Contents/Home`.
fn find_managed_java_in(tools_dir: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    ["Contents/Home/bin", "bin"]
        .map(|folder| tools_dir.join("java").join(folder).join(exe))
        .into_iter()
        .find(|p| p.is_file())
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
    let native = SystemToolProbe.native();
    PlantUmlInfo {
        native,
        java: java.is_some(),
        java_version: String::new(),
        jar: jar.is_some(),
        jar_version: if native {
            PLANTUML_VERSION.to_owned()
        } else {
            jar_version
        },
    }
}

/// `cached` with its installed parts checked again; versions are kept.
fn fast_plantuml_info_like(cached: &PlantUmlInfo) -> PlantUmlInfo {
    let now = fast_plantuml_info();
    PlantUmlInfo {
        native: now.native,
        java: now.java,
        jar: now.jar,
        ..cached.clone()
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
    let native = probe.native();
    PlantUmlInfo {
        native,
        java: java.is_some(),
        java_version,
        jar: jar.is_some(),
        jar_version: if native {
            PLANTUML_VERSION.to_owned()
        } else {
            jar_version
        },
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
            if cached == fast_plantuml_info_like(&cached) {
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

static PLANTUML_INSTALL_LOCK: Mutex<()> = Mutex::new(());

/// Downloads one asset of the pinned release and checks its size and SHA-256.
fn plantuml_asset(
    name: &str,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<Vec<u8>, VisualError> {
    let api =
        format!("https://api.github.com/repos/plantuml/plantuml/releases/tags/v{PLANTUML_VERSION}");
    progress.log(&format!(
        "Looking up the release {PLANTUML_VERSION} on GitHub"
    ));
    let release = downloader.get(&api, Some("application/vnd.github+json"))?;
    let release: serde_json::Value = serde_json::from_slice(&release)
        .map_err(|error| VisualError::Invalid(format!("release response: {error}")))?;
    let asset = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["name"] == name)
        .ok_or_else(|| {
            VisualError::Invalid(format!("release v{PLANTUML_VERSION} has no asset {name}"))
        })?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default();
    let size = asset["size"].as_u64().unwrap_or_default();
    progress.log(&format!(
        "Downloading {url} ({:.1} MB)",
        size as f64 / 1_000_000.0
    ));
    let bytes = downloader.get(url, None)?;
    if size > 0 && bytes.len() as u64 != size {
        return Err(VisualError::Invalid(format!(
            "download incomplete: {} of {size} bytes",
            bytes.len()
        )));
    }
    if let Some(want) = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        && sha256(&bytes) != want
    {
        return Err(VisualError::Invalid(format!(
            "{name} does not match its published checksum"
        )));
    }
    Ok(bytes)
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Adoptium's listing of the current Java 21 runtime for this computer.
fn java_release_url() -> Option<String> {
    let os = match std::env::consts::OS {
        "macos" => "mac",
        "linux" => "linux",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        _ => return None,
    };
    Some(format!(
        "https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture={arch}&image_type=jre&os={os}&vendor=eclipse"
    ))
}

/// Downloads a private Java runtime (Eclipse Temurin) into `tools_dir/java`,
/// checked against its published SHA-256.
fn install_java_in(
    tools_dir: &Path,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<PathBuf, VisualError> {
    if let Some(java) = find_managed_java_in(tools_dir) {
        return Ok(java);
    }
    let bad = |what: String| VisualError::Invalid(format!("Java download: {what}"));
    let url = java_release_url().ok_or_else(|| {
        VisualError::Invalid(
            "PlantUML needs Java 11 or newer on this computer; install it from https://adoptium.net"
                .to_owned(),
        )
    })?;
    progress.log("Looking up the current Java 21 runtime");
    let listing: serde_json::Value =
        serde_json::from_slice(&downloader.get(&url, Some("application/json"))?)
            .map_err(|error| bad(error.to_string()))?;
    let package = &listing[0]["binary"]["package"];
    let (Some(link), Some(checksum)) = (package["link"].as_str(), package["checksum"].as_str())
    else {
        return Err(bad("no runtime is listed for this computer".to_owned()));
    };
    progress.log(&format!(
        "Downloading {link} ({:.1} MB)",
        package["size"].as_u64().unwrap_or_default() as f64 / 1_000_000.0
    ));
    let bytes = downloader.get(link, None)?;
    if sha256(&bytes) != checksum {
        return Err(bad("it does not match its published checksum".to_owned()));
    }
    fs::create_dir_all(tools_dir)?;
    // Unpacked aside and moved in one step, so a half-written runtime is never run.
    let part = tempfile::Builder::new()
        .prefix(".java-")
        .tempdir_in(tools_dir)?;
    // `unpack` refuses entries that would land outside the folder.
    tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice())).unpack(part.path())?;
    let root = fs::read_dir(part.path())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .ok_or_else(|| bad("the archive is empty".to_owned()))?;
    let dest = tools_dir.join("java");
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    fs::rename(root, &dest)?;
    find_managed_java_in(tools_dir).ok_or_else(|| bad("the archive has no Java in it".to_owned()))
}

/// Installs PlantUML into `tools_dir`: the native program where one exists,
/// otherwise the jar, with a private Java if the computer has none.
pub fn install_plantuml_in(
    tools_dir: &Path,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<PathBuf, VisualError> {
    let _guard = PLANTUML_INSTALL_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dest = match native_plantuml_asset() {
        Some(asset) => install_native_plantuml(tools_dir, &asset, downloader, progress)?,
        None => {
            let jar = install_plantuml_jar(tools_dir, downloader, progress)?;
            if find_java().is_none() {
                let java = install_java_in(tools_dir, downloader, progress)?;
                progress.log(&format!("Installed {}", java.display()));
            }
            jar
        }
    };
    progress.log(&format!("Installed {}", dest.display()));
    Ok(dest)
}

fn install_native_plantuml(
    tools_dir: &Path,
    asset: &str,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<PathBuf, VisualError> {
    let dest = native_plantuml_path_in(tools_dir);
    if dest.is_file() {
        return Ok(dest);
    }
    let bytes = plantuml_asset(asset, downloader, progress)?;
    fs::create_dir_all(tools_dir)?;
    // Unpacked aside and moved in one step, so a half-written program is never run.
    let part = tempfile::Builder::new()
        .prefix(".plantuml-")
        .tempdir_in(tools_dir)?;
    let bad = |error: zip::result::ZipError| {
        VisualError::Invalid(format!("PlantUML archive is invalid: {error}"))
    };
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(bad)?;
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at).map_err(bad)?;
        // Program and libraries sit side by side: only file names matter.
        let Some(name) = entry
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_owned()))
            .filter(|_| entry.is_file())
        else {
            continue;
        };
        let path = part.path().join(name);
        std::io::copy(&mut entry, &mut fs::File::create(&path)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        }
    }
    let (Some(folder), Some(program)) = (dest.parent(), dest.file_name()) else {
        return Err(VisualError::Invalid("invalid tools path".to_owned()));
    };
    if !part.path().join(program).is_file() {
        return Err(VisualError::Invalid(
            "the PlantUML archive has no program in it".to_owned(),
        ));
    }
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::rename(part.keep(), folder)?;
    Ok(dest)
}

fn install_plantuml_jar(
    tools_dir: &Path,
    downloader: &dyn Downloader,
    progress: &dyn Progress,
) -> Result<PathBuf, VisualError> {
    let dest = tools_dir.join(format!("plantuml-{PLANTUML_VERSION}.jar"));
    if dest.metadata().is_ok_and(|meta| meta.len() > 1 << 20) {
        return Ok(dest);
    }
    let bytes = plantuml_asset(
        &format!("plantuml-{PLANTUML_VERSION}.jar"),
        downloader,
        progress,
    )?;
    fs::create_dir_all(tools_dir)?;
    let part = dest.with_extension("jar.part");
    fs::write(&part, &bytes)?;
    if let Err(error) = fs::rename(&part, &dest) {
        let _ = fs::remove_file(&part);
        return Err(error.into());
    }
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
///
/// `added` lines were put near the top by Carrel and are taken off again.
pub fn plantuml_error(file: &str, stderr: &str, failed: bool, added: usize) -> String {
    let text = stderr.trim().replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() >= 2
        && lines[0].trim() == "ERROR"
        && let Ok(line) = lines[1].trim().parse::<i32>()
    {
        let mut message = lines[2..]
            .iter()
            .filter(|l| !l.starts_with("Error line "))
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned();
        if message.is_empty() {
            message = "syntax error".to_owned();
        }
        let line = usize::try_from(line + 1).unwrap_or(1);
        let line = if line > added + 1 { line - added } else { line };
        return format!("{file}:{line}: {message}");
    }
    let detail = if text.is_empty() && failed {
        "process failed".to_owned()
    } else {
        text
    };
    format!("{file}: {detail}")
}

pub fn d2_command(program: &str, prepared: &d2::Prepared) -> CommandSpec {
    let mut spec = CommandSpec::new(program, prepared.args.iter().cloned());
    spec.stdin = Some(prepared.text.clone().into_bytes());
    spec
}

/// How this computer runs PlantUML.
#[derive(Clone, Debug)]
pub enum PlantUml {
    Native(PathBuf),
    Java { java: PathBuf, jar: PathBuf },
}

pub fn plantuml_command(
    program: &PlantUml,
    include_dir: &Path,
    source: &[u8],
    cwd: &Path,
) -> CommandSpec {
    let (program, jar) = match program {
        PlantUml::Native(path) => (path, None),
        PlantUml::Java { java, jar } => (java, Some(jar)),
    };
    let mut args = vec![
        "-Djava.awt.headless=true".to_owned(),
        format!("-Dplantuml.include.path={}", include_dir.display()),
    ];
    if let Some(jar) = jar {
        args.extend(["-jar".to_owned(), jar.to_string_lossy().into_owned()]);
    }
    args.extend(["-charset", "UTF-8", "-tsvg", "-pipe"].map(str::to_owned));
    let mut spec = CommandSpec::new(program.to_string_lossy().into_owned(), args);
    spec.stdin = Some(source.to_vec());
    spec.cwd = Some(cwd.to_path_buf());
    spec
}

/// Without Graphviz, PlantUML draws a picture of an error for class, component,
/// state and other graph diagrams. Its built-in Java layout needs no extra
/// program. On Windows the jar brings its own Graphviz.
fn needs_builtin_layout() -> bool {
    !cfg!(windows)
        && env::var_os("GRAPHVIZ_DOT").is_none()
        && crate::procutil::find_in_path(&["dot"]).is_none()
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
    puml: Option<PlantUml>,
    include_dir: PathBuf,
    d2_bin: Option<String>,
    auto_install: bool,
    lang: String,
}

fn find_plantuml() -> Option<PlantUml> {
    find_native_plantuml().map(PlantUml::Native).or_else(|| {
        let jar = SystemToolProbe.jar()?;
        Some(PlantUml::Java {
            java: find_java()?,
            jar,
        })
    })
}

/// Installs what a batch needs once, before several diagrams ask at the same time.
pub fn install_missing(d2: bool, puml: bool) {
    if env::var("CARREL_NO_AUTO_INSTALL").ok().as_deref() == Some("1") {
        return;
    }
    let progress = |msg: &str| tracing::info!(tool = "diagrams", "{msg}");
    if d2 && find_d2_in(&crate::config::config_dir().join("tools")).is_none() {
        let _ = install_d2(&progress).inspect_err(|e| tracing::warn!(error = %e, "D2 install"));
    }
    if puml && find_plantuml().is_none() {
        let _ = install_plantuml(&progress)
            .inspect_err(|e| tracing::warn!(error = %e, "PlantUML install"));
    }
}

impl ProductionDiagramEngine {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        let tools_dir = crate::config::config_dir().join("tools");
        let d2_bin = find_d2_in(&tools_dir).map(|p| p.to_string_lossy().into_owned());
        Self {
            base: base.into(),
            runner: Arc::new(SystemCommandRunner),
            puml: find_plantuml(),
            include_dir: crate::config::runtime_assets_dir(),
            d2_bin,
            auto_install: true,
            lang: "en".to_owned(),
        }
    }

    pub fn in_language(mut self, lang: &str) -> Self {
        self.lang = lang.to_owned();
        self
    }

    /// Full injection seam; `puml` may be `None` to test clean errors.
    pub fn with_tools(
        base: impl Into<PathBuf>,
        runner: Arc<dyn CommandRunner>,
        puml: Option<PlantUml>,
        include_dir: impl Into<PathBuf>,
        d2_bin: impl Into<String>,
    ) -> Self {
        let d2 = d2_bin.into();
        Self {
            base: base.into(),
            runner,
            puml,
            include_dir: include_dir.into(),
            d2_bin: (!d2.is_empty()).then_some(d2),
            auto_install: false,
            lang: "en".to_owned(),
        }
    }

    fn can_auto_install(&self) -> bool {
        self.auto_install && env::var("CARREL_NO_AUTO_INSTALL").ok().as_deref() != Some("1")
    }

    fn fetch_icon(&self, spec: &str, out: &Path) -> Result<Option<super::Credit>, String> {
        if !self.auto_install {
            return Err("icons are not fetched here".to_owned());
        }
        let cache = crate::config::config_dir().join("tools").join("icons");
        crate::assets::fetch(&cache, spec, out, crate::assets::DEFAULT_SIZE).map(|f| f.credit)
    }

    /// The drawing already on disk, when it came from exactly this input.
    fn unchanged(&self, file: &str, key: &str) -> Option<Vec<u8>> {
        let path = fsutil::safe_join(&self.base, file).ok()?;
        let svg = fs::read_to_string(path.with_extension("svg")).ok()?;
        svg.contains(key).then(|| svg.into_bytes())
    }
}

/// Marks a drawing with what it was made from.
fn drawing_key(parts: &[&[u8]]) -> String {
    let mut all = env!("CARGO_PKG_VERSION").as_bytes().to_vec();
    for part in parts {
        all.push(0);
        all.extend_from_slice(part);
    }
    format!("<!-- carrel:from={} -->", &sha256(&all)[..24])
}

fn with_key(mut svg: String, key: &str) -> Vec<u8> {
    if let Some(at) = svg.rfind("</svg>") {
        svg.insert_str(at, key);
    }
    svg.into_bytes()
}

impl DiagramEngine for ProductionDiagramEngine {
    fn render_d2(&self, file: &str, src: &[u8]) -> Result<Vec<u8>, VisualError> {
        let path = fsutil::safe_join(&self.base, file)?;
        let prepared = d2::prepare(
            &String::from_utf8_lossy(src),
            &self.base,
            &self.lang,
            &|spec, out| self.fetch_icon(spec, out),
        );
        let labels = fs::read(path.with_extension("labels.json")).unwrap_or_default();
        let key = drawing_key(&[
            prepared.text.as_bytes(),
            prepared.args.join(" ").as_bytes(),
            format!("{:?}{:?}", prepared.legend, prepared.warnings).as_bytes(),
            &labels,
            self.lang.as_bytes(),
        ]);
        if let Some(svg) = self.unchanged(file, &key) {
            return Ok(svg);
        }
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
        let output = self.runner.run(&d2_command(&bin, &prepared))?;
        if !output.success {
            return Err(VisualError::Invalid(d2::error_text(
                file,
                &String::from_utf8_lossy(&output.stderr),
            )));
        }
        if output.stdout.is_empty() {
            return Err(VisualError::Invalid("D2 produced no output".to_owned()));
        }
        let svg = d2::finish(
            &String::from_utf8_lossy(&output.stdout),
            &path,
            &self.lang,
            &prepared,
        );
        Ok(with_key(
            String::from_utf8_lossy(&stamp_d2_svg(svg.as_bytes())).into_owned(),
            &key,
        ))
    }

    fn render_puml(&self, file: &str) -> Result<Vec<u8>, VisualError> {
        let path = fsutil::safe_join(&self.base, file)?;
        let source = fs::read(&path)?;
        let folder = path.parent().unwrap_or(&self.base);
        let prepared = puml::prepare(
            &String::from_utf8_lossy(&source),
            folder,
            &self.lang,
            &|spec, out| self.fetch_icon(spec, out),
        );
        let theme = ["carrel.iuml", "carrel-c4.iuml"]
            .map(|name| fs::read(self.include_dir.join(name)).unwrap_or_default());
        let key = drawing_key(&[
            prepared.text.as_bytes(),
            prepared.warnings.join("\n").as_bytes(),
            &prepared.icons,
            &theme[0],
            &theme[1],
            PLANTUML_VERSION.as_bytes(),
            b"clear-labels",
        ]);
        if let Some(svg) = self.unchanged(file, &key) {
            return Ok(svg);
        }
        let installed;
        let program = match &self.puml {
            Some(program) => program,
            None => {
                if self.can_auto_install() {
                    install_plantuml(&|msg: &str| tracing::info!(tool = "plantuml", "{msg}"))?;
                    detect_plantuml(true);
                }
                installed = self.auto_install.then(find_plantuml).flatten();
                installed.as_ref().ok_or_else(|| {
                    VisualError::Invalid(
                        "PlantUML is not installed (run `carrel tools install plantuml`)"
                            .to_owned(),
                    )
                })?
            }
        };
        let mut spec =
            plantuml_command(program, &self.include_dir, prepared.text.as_bytes(), folder);
        if needs_builtin_layout() {
            spec.args.push("-Playout=smetana".to_owned());
        }
        let output = self.runner.run(&spec)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.success || stderr.contains("ERROR") {
            return Err(VisualError::Invalid(plantuml_error(
                &path.to_string_lossy(),
                &stderr,
                !output.success,
                prepared.added,
            )));
        }
        if output.stdout.is_empty() {
            return Err(VisualError::Invalid(format!(
                "{}: PlantUML produced no output",
                path.display()
            )));
        }
        let svg = source::with_warnings(
            puml::clear_labels(&String::from_utf8_lossy(&output.stdout)),
            &prepared.warnings,
        );
        Ok(with_key(svg, &key))
    }

    fn resolve_asset(&self, spec: &str, out_path: &Path) -> Result<(), VisualError> {
        self.fetch_icon(spec, out_path)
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
        fn get(
            &self,
            url: &str,
            _accept: Option<&str>,
        ) -> Result<Vec<u8>, crate::download::DownloadError> {
            if url.starts_with("https://api.") {
                Ok(self.release.clone())
            } else {
                Ok(self.jar.clone())
            }
        }
    }

    #[test]
    fn command_builders_and_parsers() {
        let program = PlantUml::Java {
            java: "java".into(),
            jar: "plantuml.jar".into(),
        };
        let puml = plantuml_command(
            &program,
            Path::new("runtime"),
            b"@startuml",
            Path::new("diagrams"),
        );
        assert_eq!(puml.args[0], "-Djava.awt.headless=true");
        assert!(puml.args.iter().any(|a| a == "-tsvg"));
        assert_eq!(puml.stdin.as_deref(), Some(b"@startuml".as_slice()));
        assert_eq!(puml.cwd.as_deref(), Some(Path::new("diagrams")));
        let native = plantuml_command(
            &PlantUml::Native("plantuml".into()),
            Path::new("runtime"),
            b"@startuml",
            Path::new("diagrams"),
        );
        assert!(!native.args.iter().any(|a| a == "-jar"));
        assert_eq!(
            parse_java_version("openjdk version \"21.0.2\" 2024"),
            Some("21.0.2".into())
        );
        assert_eq!(
            parse_jar_version("PlantUML version 1.2026.2\n"),
            Some("1.2026.2".into())
        );
        assert_eq!(
            plantuml_error(
                "a.puml",
                "ERROR\n5\nbad token\nError line 6 in standard input\n",
                false,
                2
            ),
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
        let dir = tempfile::tempdir().unwrap();
        let engine = ProductionDiagramEngine::with_tools(
            dir.path(),
            runner.clone(),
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
        install_plantuml_jar(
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
                .any(|m| m.contains("Downloading"))
        );
        assert!(!installed.with_extension("jar.part").exists());
    }

    #[test]
    #[cfg(unix)]
    fn java_is_unpacked_and_checked() {
        for folder in ["jdk-21-jre/Contents/Home/bin", "jdk-21-jre/bin"] {
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
                Vec::new(),
                flate2::Compression::fast(),
            ));
            let mut header = tar::Header::new_gnu();
            header.set_size(7);
            header.set_mode(0o755);
            tar.append_data(&mut header, format!("{folder}/java"), &b"program"[..])
                .unwrap();
            let jar = tar.into_inner().unwrap().finish().unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let install = |checksum: &str| {
                let release = format!(
                    r#"[{{"binary":{{"package":{{"link":"https://example.test/j.tar.gz","size":7,"checksum":"{checksum}"}}}}}}]"#
                );
                let from = FakeDownloader {
                    release: release.into_bytes(),
                    jar: jar.clone(),
                };
                install_java_in(tmp.path(), &from, &|_: &str| {})
            };
            assert!(install("00").unwrap_err().to_string().contains("checksum"));
            assert_eq!(find_managed_java_in(tmp.path()), None);
            let java = install(&sha256(&jar)).unwrap();
            assert_eq!(fs::read(&java).unwrap(), b"program");
            assert_eq!(find_managed_java_in(tmp.path()), Some(java));
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        }
    }

    /// The way Intel Macs draw: the jar, run by the Java that Carrel downloads.
    #[test]
    #[ignore = "downloads about 80 MB"]
    fn downloaded_java_runs_the_jar() {
        let tmp = tempfile::tempdir().unwrap();
        let log = |m: &str| eprintln!("{m}");
        let jar = install_plantuml_jar(tmp.path(), &HttpDownloader, &log).unwrap();
        let java = install_java_in(tmp.path(), &HttpDownloader, &log).unwrap();
        for source in ["class A\nA --> B", "A -> B : hello", "[*] --> Ready"] {
            let mut spec = plantuml_command(
                &PlantUml::Java {
                    java: java.clone(),
                    jar: jar.clone(),
                },
                tmp.path(),
                format!("@startuml\n{source}\n@enduml\n").as_bytes(),
                tmp.path(),
            );
            spec.args.push("-Playout=smetana".to_owned());
            let output = SystemCommandRunner.run(&spec).unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.success && !stderr.contains("ERROR"), "{stderr}");
            assert!(String::from_utf8_lossy(&output.stdout).contains("</svg>"));
        }
    }

    #[test]
    fn native_plantuml_is_unpacked_and_checked() {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let exe = if cfg!(windows) {
            "plantuml.exe"
        } else {
            "plantuml"
        };
        for name in [exe, "libawt.so"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"program").unwrap();
        }
        let archive = zip.finish().unwrap().into_inner();
        let release = |digest: &str| {
            format!(
                r#"{{"assets":[{{"name":"native.zip","browser_download_url":"https://example.test/n.zip","size":{},"digest":"sha256:{digest}"}}]}}"#,
                archive.len()
            )
            .into_bytes()
        };
        let tmp = tempfile::tempdir().unwrap();
        let install = |digest: &str| {
            let from = FakeDownloader {
                release: release(digest),
                jar: archive.clone(),
            };
            install_native_plantuml(tmp.path(), "native.zip", &from, &|_: &str| {})
        };
        assert!(install("00").unwrap_err().to_string().contains("checksum"));
        assert!(!native_plantuml_path_in(tmp.path()).exists());
        let program = install(&sha256(&archive)).unwrap();
        assert_eq!(find_native_plantuml_in(tmp.path()), Some(program.clone()));
        assert!(program.with_file_name("libawt.so").is_file());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn unchanged_source_is_not_drawn_again() {
        let dir = tempfile::tempdir().unwrap();
        let runner = Arc::new(FakeRunner {
            output: CommandOutput {
                stdout: b"<svg viewBox=\"0 0 9 9\"></svg>".to_vec(),
                stderr: Vec::new(),
                success: true,
            },
            calls: Mutex::new(Vec::new()),
        });
        let engine = ProductionDiagramEngine::with_tools(
            dir.path(),
            runner.clone(),
            Some(PlantUml::Native("plantuml".into())),
            "runtime",
            "d2",
        );
        let puml = dir.path().join("a.puml");
        fs::write(&puml, "@startuml\nA -> B\n@enduml\n").unwrap();
        let d2 = dir.path().join("b.d2");
        fs::write(&d2, "a -> b\n").unwrap();
        for _ in 0..2 {
            crate::visual::render_diagram(&engine, &puml).unwrap();
            crate::visual::render_diagram(&engine, &d2).unwrap();
        }
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
        fs::write(&d2, "a -> c\n").unwrap();
        crate::visual::render_diagram(&engine, &d2).unwrap();
        assert_eq!(runner.calls.lock().unwrap().len(), 3);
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
