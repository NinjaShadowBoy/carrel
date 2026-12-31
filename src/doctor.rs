//! Read-only `doctor` diagnostics: Go-shaped lines from config paths and JSONL logs.

use crate::agent::detect::{self, DetectProbe, OfflineProbe, RealProbe};
use crate::telemetry::{self, Entry, read_entries};
use std::fmt::Write as _;
use std::path::Path;

const SKIP: &str = "SKIP (unported in Rust port)";
const PDFIUM_OFFLINE: &str = "SKIP (offline; native PDFium used at runtime)";
const ISSUE_LIMIT: usize = 5;

/// Initialises the JSONL sink, prints the report and returns Go's exit flag.
pub fn command() -> i32 {
    telemetry::init_default();
    let rendered = render_live(
        &crate::config::config_dir(),
        &telemetry::log_file(),
        env!("CARREL_VERSION"),
        crate::fsutil::os_name(),
        std::env::consts::ARCH,
    );
    print!("{rendered}");
    0 // config_dir() cannot fail here, unlike Go's config.Dir().
}

/// Renders the live machine diagnostics (`d2`, `plantuml`, `pdf`, AI CLIs,
/// schema health, library lock, staged deletes, backups, and logs).
pub fn render_live(
    config_dir: &Path,
    log_file: &str,
    version: &str,
    os: &str,
    arch: &str,
) -> String {
    let library_root = crate::config::Config::load()
        .recent_libraries
        .into_iter()
        .map(std::path::PathBuf::from)
        .find(|p| p.is_dir());
    render_live_for(
        config_dir,
        library_root.as_deref(),
        log_file,
        version,
        os,
        arch,
    )
}

/// Live diagnostics for an explicit `config_dir` and optional `library_root`.
pub fn render_live_for(
    config_dir: &Path,
    library_root: Option<&Path>,
    log_file: &str,
    version: &str,
    os: &str,
    arch: &str,
) -> String {
    let mut out = format!("Carrel {version} ({os}/{arch})\n");
    let _ = writeln!(out, "  {:<12} {}", "config dir:", config_dir.display());
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "logs dir:",
        config_dir.join("logs").display()
    );
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "tools dir:",
        config_dir.join("tools").display()
    );
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "runtime dir:",
        config_dir
            .join("runtime")
            .join(crate::config::runtime_name(version))
            .display()
    );

    let d2_info = crate::visual::detect_d2(false);
    let d2_line = if d2_info.installed {
        let origin = if d2_info.managed { "managed" } else { "system" };
        if d2_info.version.is_empty() {
            format!("OK ({origin}, {})", d2_info.path)
        } else {
            format!("OK ({} {origin}, {})", d2_info.version, d2_info.path)
        }
    } else {
        "MISSING (auto-installs on first D2 diagram, or run: carrel tools install d2)".to_owned()
    };
    let _ = writeln!(out, "  {:<12} {d2_line}", "D2 engine:");

    let puml = crate::visual::detect_plantuml(false);
    let java_part = if puml.native {
        "OK (built in, no Java needed)".to_owned()
    } else if puml.java {
        if puml.java_version.is_empty() {
            "Java OK".to_owned()
        } else {
            format!("Java {}", puml.java_version)
        }
    } else {
        "Java missing".to_owned()
    };
    let jar_part = if puml.native {
        puml.jar_version.clone()
    } else if puml.jar {
        if puml.jar_version.is_empty() {
            "jar OK".to_owned()
        } else {
            format!("jar {}", puml.jar_version)
        }
    } else if puml.java || cfg!(not(all(target_os = "macos", target_arch = "x86_64"))) {
        "PlantUML missing (auto-installs on use, or run: carrel tools install plantuml)".to_owned()
    } else {
        "jar missing".to_owned()
    };
    let _ = writeln!(out, "  {:<12} {java_part}, {jar_part}", "PlantUML:");

    let pdf_info = crate::pdf::detect_pdf_tool(false);
    let pdf_line = if pdf_info.installed {
        let origin = if pdf_info.managed {
            "managed"
        } else {
            "system"
        };
        if pdf_info.version.is_empty() {
            format!("OK ({} {origin})", pdf_info.backend)
        } else {
            format!("OK ({} {} {origin})", pdf_info.backend, pdf_info.version)
        }
    } else {
        format!("MISSING ({})", pdf_info.hint)
    };
    let _ = writeln!(out, "  {:<12} {pdf_line}", "PDF tools:");

    let sb_status = crate::sandbox::SandboxRuntime::detect(&crate::sandbox::OciRuntime, false);
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "Sandbox:",
        crate::sandbox::format_status_line(&sb_status)
    );

    let _ = writeln!(out, "  {:<12} {}", "AI CLIs:", ready_clis(&RealProbe));

    // Storage health: schemas, instance lock, and backups.
    let mut schema_items = Vec::new();
    for (label, path) in [
        ("config.json", config_dir.join("config.json")),
        ("devices.json", config_dir.join("devices.json")),
        (
            "jobs/store.json",
            config_dir.join("jobs").join("store.json"),
        ),
    ] {
        if path.is_file() {
            schema_items.push(format!("{label}={}", format_schema(&path)));
        }
    }
    if let Some(root) = library_root {
        let lib_cfg = root.join("carrel.json");
        if lib_cfg.is_file() {
            schema_items.push(format!("carrel.json={}", format_schema(&lib_cfg)));
        }
    }
    let schema_line = if schema_items.is_empty() {
        format!(
            "OK (v{}, no files yet)",
            crate::schema::CURRENT_SCHEMA_VERSION
        )
    } else {
        schema_items.join(", ")
    };
    let _ = writeln!(out, "  {:<12} {schema_line}", "Schemas:");

    if let Some(root) = library_root {
        let lock_line = match crate::lock::LibraryLock::inspect(root) {
            crate::lock::LockStatus::Free => format!("free ({})", root.display()),
            crate::lock::LockStatus::Locked(Some(meta)) => {
                format!("LOCKED by PID {} ({})", meta.pid, meta.url)
            }
            crate::lock::LockStatus::Locked(None) => {
                format!("LOCKED ({})", root.display())
            }
            crate::lock::LockStatus::StaleMetadata(meta) => {
                format!("free (stale metadata from PID {})", meta.pid)
            }
            crate::lock::LockStatus::Unavailable(reason) => {
                format!("UNAVAILABLE ({reason})")
            }
        };
        let _ = writeln!(out, "  {:<12} {lock_line}", "Lock:");
    }

    let backups = count_backups(config_dir) + library_root.map_or(0, count_backups);
    let backups_line = if backups == 0 {
        "none".to_owned()
    } else {
        format!("{backups} backup file(s) in .carrel-backups/")
    };
    let _ = writeln!(out, "  {:<12} {backups_line}", "Backups:");

    let issues = recent_issues(Path::new(log_file), ISSUE_LIMIT);
    if issues.is_empty() {
        let _ = writeln!(out, "  {:<12} no warnings or errors", "Recent logs:");
        return out;
    }
    let _ = writeln!(
        out,
        "  Recent logs (last {} warnings/errors):",
        issues.len()
    );
    for entry in issues {
        let time = scrub(&entry.time);
        let level = scrub(&entry.level).to_ascii_uppercase();
        let component = entry
            .component
            .as_deref()
            .map(scrub)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "app".to_owned());
        let _ = writeln!(
            out,
            "    [{time}] {level} ({component}): {}",
            scrub(&entry.msg)
        );
    }
    out
}

/// Which engine seams were injected into this run. Production uses the default.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeamStatus {
    pub diagram_engine: bool,
    pub pdf_engine: bool,
}

/// Renders the report without touching the library or any CLI.
#[allow(dead_code)] // Offline seam; `command` uses `render_with_probe` in production.
pub fn render(config_dir: &Path, log_file: &str, version: &str, os: &str, arch: &str) -> String {
    render_with(
        config_dir,
        log_file,
        version,
        os,
        arch,
        SeamStatus::default(),
    )
}

/// Same Go-shaped report, but honest about injected/scripted test seams.
#[allow(dead_code)] // Offline seam; `command` uses `render_with_probe` in production.
pub fn render_with(
    config_dir: &Path,
    log_file: &str,
    version: &str,
    os: &str,
    arch: &str,
    seams: SeamStatus,
) -> String {
    render_with_probe(
        config_dir,
        log_file,
        version,
        os,
        arch,
        seams,
        &OfflineProbe,
    )
}

/// Renders with an injected provider probe; production `command` uses `RealProbe`.
pub fn render_with_probe(
    config_dir: &Path,
    log_file: &str,
    version: &str,
    os: &str,
    arch: &str,
    seams: SeamStatus,
    probe: &dyn DetectProbe,
) -> String {
    let mut out = format!("Carrel {version} ({os}/{arch})\n");
    let _ = writeln!(out, "  {:<12} {}", "config dir:", config_dir.display());
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "logs dir:",
        config_dir.join("logs").display()
    );
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "tools dir:",
        config_dir.join("tools").display()
    );
    let _ = writeln!(
        out,
        "  {:<12} {}",
        "runtime dir:",
        config_dir
            .join("runtime")
            .join(crate::config::runtime_name(version))
            .display()
    );
    const INJECTED: &str = "INJECTED (scripted test double only)";
    let d2 = if seams.diagram_engine { INJECTED } else { SKIP };
    let pdfium = if seams.pdf_engine {
        INJECTED
    } else {
        PDFIUM_OFFLINE
    };
    let _ = writeln!(out, "  {:<12} {d2}", "D2 engine:");
    let _ = writeln!(out, "  {:<12} {pdfium}", "PDFium:");
    let _ = writeln!(out, "  {:<12} {}", "AI CLIs:", ready_clis(probe));

    let issues = recent_issues(Path::new(log_file), ISSUE_LIMIT);
    if issues.is_empty() {
        let _ = writeln!(out, "  {:<12} no warnings or errors", "Recent logs:");
        return out;
    }
    let _ = writeln!(
        out,
        "  Recent logs (last {} warnings/errors):",
        issues.len()
    );
    for entry in issues {
        let time = scrub(&entry.time);
        let level = scrub(&entry.level).to_ascii_uppercase();
        let component = entry
            .component
            .as_deref()
            .map(scrub)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "app".to_owned());
        let _ = writeln!(
            out,
            "    [{time}] {level} ({component}): {}",
            scrub(&entry.msg)
        );
    }
    out
}

/// Go's comma-separated `Name Version` list, scrubbed before printing.
fn ready_clis(probe: &dyn DetectProbe) -> String {
    let names: Vec<String> = detect::PROVIDER_IDS
        .iter()
        .filter_map(|id| {
            probe.find(id).map(|bin| {
                let version = probe.version_for(id, &bin);
                scrub(&format!("{} {}", detect::provider_name(id), version))
                    .trim()
                    .to_owned()
            })
        })
        .collect();
    if names.is_empty() {
        "none detected".to_owned()
    } else {
        names.join(", ")
    }
}

/// Last `limit` warn+ entries in file order; never attrs or request IDs.
pub fn recent_issues(path: &Path, limit: usize) -> Vec<Entry> {
    // shortcut: no process-wide ring fallback here; the debug ring is per-router.
    let mut matched: Vec<Entry> = read_entries(path)
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.level.trim().to_ascii_lowercase().as_str(),
                "warn" | "warning" | "error"
            )
        })
        .collect();
    if matched.len() > limit {
        matched.drain(..matched.len() - limit);
    }
    matched
}

/// Flatten forged newlines, cap the line, then reuse the JSONL redaction rules.
fn scrub(raw: &str) -> String {
    let flat: String = raw
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .take(200)
        .collect();
    telemetry::clean(&flat, &crate::fsutil::home_dir_string())
}

fn format_schema(path: &Path) -> String {
    match crate::schema::inspect_file_schema(path) {
        crate::schema::SchemaCheck::Missing => "missing".to_owned(),
        crate::schema::SchemaCheck::Current(v) => format!("v{v}"),
        crate::schema::SchemaCheck::Legacy(v) => {
            format!("v{v}->v{}", crate::schema::CURRENT_SCHEMA_VERSION)
        }
        crate::schema::SchemaCheck::TooNew { found, supported } => {
            format!("TOO_NEW(v{found}>v{supported})")
        }
        crate::schema::SchemaCheck::Corrupt(_) => "CORRUPT".to_owned(),
    }
}

fn count_backups(root: &Path) -> usize {
    let dir = root.join(".carrel-backups");
    std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .count()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn injected_seams_are_reported_honestly() {
        let dir = tempfile::tempdir().unwrap();
        let seams = super::SeamStatus {
            diagram_engine: true,
            pdf_engine: true,
        };
        let out = super::render_with(dir.path(), "", "1.0", "windows", "amd64", seams);
        assert!(out.contains("D2 engine:   INJECTED (scripted test double only)"));
        assert!(out.contains("PDFium:      INJECTED (scripted test double only)"));
        assert!(!out.contains("SKIP"));
    }
}
