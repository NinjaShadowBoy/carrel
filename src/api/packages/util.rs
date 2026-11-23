//! Small filesystem, hash and naming helpers shared by package handlers.

use super::{PResult, PackageError};
use crate::fsutil;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(crate) fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn valid_sha(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Zip entry and manifest path rule: clean relative path, no separators or control characters.
pub(crate) fn check_name(name: &str) -> PResult<()> {
    let bad = name.is_empty()
        || name.len() > 512
        || name.contains(['\\', ':'])
        || name.starts_with('/')
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..");
    if bad {
        return Err(PackageError::BadPackage(format!("bad entry name {name:?}")));
    }
    Ok(())
}

/// Same rule as Go `validRel`: a clean relative path from the manifest.
pub(crate) fn valid_rel(path: &str) -> bool {
    if path.is_empty()
        || path.contains('\\')
        || fsutil::check_rel(path).is_err()
        || path
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return false;
    }
    let normalized = path.split('/').collect::<Vec<_>>().join("/");
    normalized == path
}

pub(crate) fn valid_course_id(id: &str) -> bool {
    fsutil::valid_name(id) && !id.starts_with('.')
}

pub(crate) fn valid_lesson_id(id: &str) -> bool {
    valid_course_id(id) && !id.contains([' ', '\t'])
}

pub(crate) fn skip_dir(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with('_')
        || matches!(
            name,
            "study" | ".git" | "node_modules" | "target" | "_build" | "deps" | ".venv"
        )
}

pub(crate) fn is_package_name(name: &str) -> bool {
    !name.starts_with('.') && name.to_ascii_lowercase().ends_with(".carrel")
}

pub(crate) fn is_course_dir(dir: &Path) -> bool {
    dir.join("study").join("course.json").is_file()
}

pub(crate) fn restricted_folders(root: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    let Ok(bytes) = fs::read(root.join("carrel.json")) else {
        return out;
    };
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let Ok(Value::Object(doc)) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return out;
    };
    if let Some(names) = doc.get("restricted_folders").and_then(|v| v.as_array()) {
        out.extend(
            names
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.to_ascii_lowercase()),
        );
    }
    out
}

/// Atomic write: temp file in the same folder, then rename. All paths are jailed by callers.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> PResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".carrel-tmp-{}-{seq}", std::process::id()));
    match fs::write(&tmp, data) {
        Ok(()) => match fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                Err(PackageError::Io(err))
            }
        },
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            Err(PackageError::Io(err))
        }
    }
}

/// UTC RFC3339 timestamp. Local offsets are not available without a date crate.
pub(crate) fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-from-civil inverse, valid for the Unix epoch onwards.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

/// Folder name from a title: characters Windows rejects become "-", at most 100 chars.
pub(crate) fn sanitize_name(input: &str) -> String {
    let replaced: String = input
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_matches(|c| c == ' ' || c == '.');
    let shortened: String = trimmed.chars().take(100).collect();
    let out = shortened.trim_matches(|c| c == ' ' || c == '.');
    if out.is_empty() {
        "Shared course".to_owned()
    } else {
        out.to_owned()
    }
}

pub(crate) fn unique_folder(root: &Path, base: &str) -> PResult<String> {
    for i in 1..=10_000 {
        let name = if i == 1 {
            base.to_owned()
        } else {
            format!("{base} ({i})")
        };
        let candidate = fsutil::safe_join(root, &name)?;
        if fs::symlink_metadata(candidate).is_err() {
            return Ok(name);
        }
    }
    Err(PackageError::BadRequest(
        "no free folder name in the library".to_owned(),
    ))
}

/// Read a JSON object, tolerating a BOM and a missing file.
pub(crate) fn read_object(
    path: &Path,
) -> PResult<Option<serde_json::Map<String, serde_json::Value>>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(PackageError::Io(err)),
    };
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    match value {
        serde_json::Value::Object(map) => Ok(Some(map)),
        _ => Err(PackageError::BadPackage(format!(
            "{} is not a JSON object",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))),
    }
}

pub(crate) fn string_field(map: &serde_json::Map<String, serde_json::Value>, key: &str) -> String {
    map.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned()
}

pub(crate) fn write_object(
    path: &Path,
    map: &serde_json::Map<String, serde_json::Value>,
) -> PResult<()> {
    let bytes = serde_json::to_vec(map)?;
    write_atomic(path, &bytes)
}

pub(crate) fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim_start_matches('\u{feff}').to_owned())
        .unwrap_or_default()
}

pub(crate) fn first_heading(text: &str) -> String {
    text.lines()
        .find_map(|line| line.trim_start().strip_prefix("# "))
        .unwrap_or("")
        .trim()
        .to_owned()
}

/// Join a jailed base with a relative id, returning its absolute path.
pub(crate) fn jailed(base: &Path, id: &str) -> PResult<PathBuf> {
    Ok(fsutil::safe_join(base, id)?)
}
