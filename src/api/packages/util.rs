//! Small filesystem, hash and naming helpers shared by package handlers.

use super::{PResult, PackageError};
use crate::{fsutil, timeutil};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn sha256_hex(data: &[u8]) -> String {
    fsutil::sha256_hex(data)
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
    name.starts_with('.') || name.starts_with('_') || crate::materials::skip_dir(name)
}

pub(crate) fn is_package_name(name: &str) -> bool {
    !name.starts_with('.') && name.to_ascii_lowercase().ends_with(".carrel")
}

pub(crate) fn is_course_dir(dir: &Path) -> bool {
    dir.join("study").join("course.json").is_file()
}

pub(crate) fn restricted_folders(root: &Path) -> HashSet<String> {
    fsutil::restricted_folders(root)
}

/// Atomic write: temp file in the same folder, then rename. All paths are jailed by callers.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> PResult<()> {
    Ok(fsutil::write_atomic(path, data)?)
}

pub(crate) fn now_iso() -> String {
    timeutil::now_iso()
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
    let Some(value) = fsutil::read_json::<Value>(path)? else {
        return Ok(None);
    };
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

/// Join a jailed base with a relative id, returning its absolute path.
pub(crate) fn jailed(base: &Path, id: &str) -> PResult<PathBuf> {
    Ok(fsutil::safe_join(base, id)?)
}
