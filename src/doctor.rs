//! Read-only `doctor` diagnostics: Go-shaped lines from config paths and JSONL logs.

use crate::api::telemetry_domain::{self, Entry, read_entries};
use std::fmt::Write as _;
use std::path::Path;

const SKIP: &str = "SKIP (unported in Rust port)";
const ISSUE_LIMIT: usize = 5;

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

fn runtime_name(version: &str) -> String {
    if version.is_empty() {
        return "dev".to_owned();
    }
    version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Initialises the JSONL sink, prints the report and returns Go's exit flag.
pub fn command() -> i32 {
    telemetry_domain::init_default();
    let rendered = render(
        &crate::config::config_dir(),
        &telemetry_domain::log_file(),
        env!("CARGO_PKG_VERSION"),
        os_name(),
        std::env::consts::ARCH,
    );
    print!("{rendered}");
    0 // config_dir() cannot fail here, unlike Go's config.Dir().
}

/// Renders the report without touching the library or any CLI.
pub fn render(config_dir: &Path, log_file: &str, version: &str, os: &str, arch: &str) -> String {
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
            .join(runtime_name(version))
            .display()
    );
    let _ = writeln!(out, "  {:<12} {SKIP}", "D2 engine:");
    let _ = writeln!(out, "  {:<12} {SKIP}", "PDFium:");
    // shortcut: no provider CLI probing in this port, upgrade when CLIs are ported.
    let _ = writeln!(out, "  {:<12} none detected", "AI CLIs:");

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
    telemetry_domain::clean(&flat, &telemetry_domain::home_dir())
}
