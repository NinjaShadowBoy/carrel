//! Detection and installation of the external PDF tools.

use super::{PdfError, PdfRunner, SystemPdfRunner};
use crate::fsutil;
use crate::procutil::CommandSpec;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PdfBackend {
    Pdfium(PathBuf),
    Poppler,
    PopplerDir(PathBuf),
    Mutool,
    Unavailable,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize)]
#[serde(default)]
pub struct PdfToolInfo {
    pub installed: bool,
    pub backend: String,
    pub managed: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub auto_installable: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

pub(super) fn poppler_exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

pub fn managed_poppler_bin_in(tools_dir: &Path) -> PathBuf {
    tools_dir.join("poppler").join("bin")
}

pub(super) fn poppler_dir_ready(bin_dir: &Path) -> bool {
    ["pdfinfo", "pdftotext", "pdftoppm"]
        .iter()
        .all(|tool| bin_dir.join(poppler_exe(tool)).is_file())
}

pub(super) fn poppler_program(bin_dir: Option<&Path>, name: &str) -> String {
    match bin_dir {
        Some(dir) => dir.join(poppler_exe(name)).to_string_lossy().into_owned(),
        None => name.to_owned(),
    }
}

/// Which local backend is usable inside `tools_dir`, checked through `runner`.
pub fn detect_backend_in(tools_dir: &Path, runner: &dyn PdfRunner) -> PdfBackend {
    if let Some(value) = std::env::var_os("CARREL_PDFIUM")
        && !value.is_empty()
        && Path::new(&value).is_file()
    {
        return PdfBackend::Pdfium(PathBuf::from(value));
    }
    let available = |program: &str| {
        runner
            .run(&CommandSpec::new(program, ["-v".to_owned()]))
            .is_ok()
    };
    if available("pdfinfo") && available("pdftotext") && available("pdftoppm") {
        return PdfBackend::Poppler;
    }
    let managed = managed_poppler_bin_in(tools_dir);
    if poppler_dir_ready(&managed) {
        return PdfBackend::PopplerDir(managed);
    }
    if available("mutool") {
        return PdfBackend::Mutool;
    }
    PdfBackend::Unavailable
}

/// Which local backend is usable, checked through the injected runner.
pub fn detect_backend(runner: &dyn PdfRunner) -> PdfBackend {
    detect_backend_in(&crate::config::config_dir().join("tools"), runner)
}

pub(super) static PDF_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<PdfToolInfo>>> =
    std::sync::OnceLock::new();
pub(super) static PDF_REFRESHING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub(super) static PDF_INSTALL_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> =
    std::sync::OnceLock::new();

pub(super) fn pdf_hint() -> String {
    if cfg!(windows) {
        "Poppler auto-installs on first PDF job, or click Install in Settings.".to_owned()
    } else if cfg!(target_os = "macos") {
        "Install with: brew install poppler".to_owned()
    } else {
        "Install poppler-utils (or mupdf-tools) via your package manager.".to_owned()
    }
}

/// Pure filesystem/PATH check (zero subprocess spawns) used to avoid blocking
/// cold `/api/app` and to skip redundant `-v` spawns in production probing.
pub(super) fn detect_backend_fast_in(tools_dir: &Path) -> PdfBackend {
    if let Some(value) = std::env::var_os("CARREL_PDFIUM")
        && !value.is_empty()
        && Path::new(&value).is_file()
    {
        return PdfBackend::Pdfium(PathBuf::from(value));
    }
    let on_path = |name: &str| {
        let exe = poppler_exe(name);
        crate::procutil::find_in_path(&[exe.as_str()]).is_some()
    };
    if on_path("pdfinfo") && on_path("pdftotext") && on_path("pdftoppm") {
        return PdfBackend::Poppler;
    }
    let managed = managed_poppler_bin_in(tools_dir);
    if poppler_dir_ready(&managed) {
        return PdfBackend::PopplerDir(managed);
    }
    if on_path("mutool") {
        return PdfBackend::Mutool;
    }
    PdfBackend::Unavailable
}

pub(super) fn pdf_tool_info_from_backend(
    backend: PdfBackend,
    runner: Option<&dyn PdfRunner>,
) -> PdfToolInfo {
    let hint = pdf_hint();
    match backend {
        PdfBackend::Pdfium(_) => PdfToolInfo {
            installed: true,
            backend: "pdfium".to_owned(),
            managed: false,
            version: String::new(),
            auto_installable: cfg!(windows),
            hint,
        },
        PdfBackend::Poppler => PdfToolInfo {
            installed: true,
            backend: "poppler".to_owned(),
            managed: false,
            version: runner.map_or_else(String::new, |r| poppler_version("pdfinfo", r)),
            auto_installable: cfg!(windows),
            hint,
        },
        PdfBackend::PopplerDir(bin) => {
            let prog = poppler_program(Some(&bin), "pdfinfo");
            PdfToolInfo {
                installed: true,
                backend: "poppler".to_owned(),
                managed: true,
                version: runner.map_or_else(String::new, |r| poppler_version(&prog, r)),
                auto_installable: cfg!(windows),
                hint,
            }
        }
        PdfBackend::Mutool => PdfToolInfo {
            installed: true,
            backend: "mutool".to_owned(),
            managed: false,
            version: String::new(),
            auto_installable: cfg!(windows),
            hint,
        },
        PdfBackend::Unavailable => PdfToolInfo {
            installed: false,
            backend: "none".to_owned(),
            managed: false,
            version: String::new(),
            auto_installable: cfg!(windows),
            hint,
        },
    }
}

pub(super) fn poppler_version(program: &str, runner: &dyn PdfRunner) -> String {
    let Ok(out) = runner.run(&CommandSpec::new(program, ["-v".to_owned()])) else {
        return String::new();
    };
    let combined = if out.stderr.is_empty() {
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    combined
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .split_whitespace()
                .last()
                .filter(|tok| tok.chars().any(|c| c.is_ascii_digit()))
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

pub fn detect_pdf_tool_in(tools_dir: &Path, runner: &dyn PdfRunner, force: bool) -> PdfToolInfo {
    let cache = PDF_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if !force && let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return cached;
    }
    let backend = detect_backend_in(tools_dir, runner);
    let info = pdf_tool_info_from_backend(backend, Some(runner));
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(info.clone());
    info
}

pub(super) fn detect_pdf_tool_live(tools_dir: &Path) -> PdfToolInfo {
    let backend = detect_backend_fast_in(tools_dir);
    let info = pdf_tool_info_from_backend(backend, Some(&SystemPdfRunner));
    let cache = PDF_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(info.clone());
    info
}

pub fn detect_pdf_tool(force: bool) -> PdfToolInfo {
    let tools = crate::config::config_dir().join("tools");
    if !force {
        let fast = detect_backend_fast_in(&tools);
        let fast_name = match &fast {
            PdfBackend::Pdfium(_) => "pdfium",
            PdfBackend::Poppler | PdfBackend::PopplerDir(_) => "poppler",
            PdfBackend::Mutool => "mutool",
            PdfBackend::Unavailable => "none",
        };
        let fast_managed = matches!(fast, PdfBackend::PopplerDir(_));
        let cache = PDF_CACHE.get_or_init(|| std::sync::Mutex::new(None));
        if let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            if cached.backend == fast_name && cached.managed == fast_managed {
                return cached;
            }
            // Tool was moved, uninstalled, or newly installed externally: refresh immediately.
            *cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        if PDF_REFRESHING
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_ok()
        {
            let bg_tools = tools.clone();
            let _ = std::thread::Builder::new()
                .name("carrel-detect-pdf".into())
                .spawn(move || {
                    let _ = detect_pdf_tool_live(&bg_tools);
                    PDF_REFRESHING.store(false, std::sync::atomic::Ordering::Release);
                });
        }
        return pdf_tool_info_from_backend(detect_backend_fast_in(&tools), None);
    }
    detect_pdf_tool_live(&tools)
}

/// Download and unpack prebuilt Windows Poppler binaries (`poppler-windows`) into `tools_dir/poppler`.
pub fn install_poppler_windows_in(
    tools_dir: &Path,
    downloader: &dyn crate::download::Downloader,
    progress: &dyn crate::download::Progress,
) -> Result<PathBuf, PdfError> {
    let _guard = PDF_INSTALL_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    progress.log("Looking up the latest Windows Poppler release on GitHub");
    let rel_bytes = downloader
        .get(
            "https://api.github.com/repos/oschwartz10612/poppler-windows/releases/latest",
            Some("application/vnd.github+json"),
        )
        .map_err(|e| PdfError::Invalid(e.to_string()))?;
    let release: serde_json::Value = serde_json::from_slice(&rel_bytes)
        .map_err(|e| PdfError::Invalid(format!("Poppler release response: {e}")))?;
    let asset = release
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.starts_with("Release-") && n.ends_with(".zip"))
            })
        })
        .ok_or_else(|| {
            PdfError::Invalid("no Release-*.zip asset found in poppler-windows release".to_owned())
        })?;
    let url = asset
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PdfError::Invalid("missing Poppler release download URL".to_owned()))?;
    let expected_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    progress.log(&format!(
        "Downloading {url} ({:.1} MB)",
        expected_size as f64 / 1_000_000.0
    ));
    let zip_bytes = downloader
        .get(url, None)
        .map_err(|e| PdfError::Invalid(e.to_string()))?;
    if expected_size > 0 && zip_bytes.len() as u64 != expected_size {
        return Err(PdfError::Invalid(format!(
            "Poppler download incomplete: {} of {expected_size} bytes",
            zip_bytes.len()
        )));
    }

    progress.log("Unpacking Poppler tools");
    std::fs::create_dir_all(tools_dir)?;
    let part = tools_dir.join("poppler.zip.part");
    std::fs::write(&part, &zip_bytes)?;
    let staging = tools_dir.join("poppler.new");
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    let stage_bin = staging.join("bin");
    let stage_share = staging.join("share").join("poppler");
    std::fs::create_dir_all(&stage_bin)?;

    let unpack_result = (|| -> Result<(), PdfError> {
        let file = std::fs::File::open(&part)?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|e| PdfError::Invalid(format!("Poppler archive is invalid: {e}")))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| PdfError::Invalid(format!("Poppler archive entry: {e}")))?;
            if entry.is_dir() {
                continue;
            }
            let Some(name_str) = entry.name().ok().map(|s| s.into_owned()) else {
                continue;
            };
            let norm = name_str.replace('\\', "/");
            if norm.split('/').any(|seg| seg == "..") {
                return Err(PdfError::Invalid(format!(
                    "unsafe path in Poppler archive: {norm}"
                )));
            }
            let lower = norm.to_ascii_lowercase();
            let target_rel = if let Some(at) = lower.find("/library/bin/") {
                Some((&stage_bin, &norm[at + "/library/bin/".len()..]))
            } else if let Some(rest) = norm
                .strip_prefix("Library/bin/")
                .or_else(|| norm.strip_prefix("bin/"))
            {
                Some((&stage_bin, rest))
            } else {
                lower
                    .find("/share/poppler/")
                    .map(|at| (&stage_share, &norm[at + "/share/poppler/".len()..]))
            };
            let Some((base_dir, rel)) = target_rel else {
                continue;
            };
            if rel.is_empty() || rel.ends_with('/') {
                continue;
            }
            let out_path = fsutil::safe_join(base_dir, rel)?;
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&part);
    if let Err(err) = unpack_result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }

    for tool in ["pdfinfo.exe", "pdftotext.exe", "pdftoppm.exe"] {
        if !stage_bin.join(tool).is_file() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(PdfError::Invalid(format!(
                "Poppler archive is missing {tool}"
            )));
        }
    }

    let final_dir = tools_dir.join("poppler");
    if final_dir.exists() {
        let _ = std::fs::remove_dir_all(&final_dir);
    }
    if let Err(err) = std::fs::rename(&staging, &final_dir) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err.into());
    }
    let bin_dir = final_dir.join("bin");
    progress.log(&format!("Installed Poppler in {}", bin_dir.display()));
    Ok(bin_dir)
}

pub fn install_pdf_tools(progress: &dyn crate::download::Progress) -> Result<PathBuf, PdfError> {
    if !cfg!(windows) {
        return Err(PdfError::Invalid(if cfg!(target_os = "macos") {
            "automatic PDF tool download is Windows-only; on macOS run: brew install poppler"
                .to_owned()
        } else {
            "automatic PDF tool download is Windows-only; on Linux install poppler-utils or mupdf-tools"
                .to_owned()
        }));
    }
    install_poppler_windows_in(
        &crate::config::config_dir().join("tools"),
        &crate::download::HttpDownloader,
        progress,
    )
}
