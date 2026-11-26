//! Schema versioning, backups, and forward migration for persisted JSON files.
//!
//! Backward compatible with `docs/formats.md`: files without `schema_version`
//! are treated as version 0 (legacy format) and migrated forward to
//! `CURRENT_SCHEMA_VERSION` after creating a backup. Files carrying a version
//! newer than `CURRENT_SCHEMA_VERSION` are rejected untouched.

use crate::fsutil::{self, FsError};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Highest persisted schema version supported by this binary.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Summary returned by [`inspect_file_schema`] for `carrel-rs doctor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemaCheck {
    Missing,
    Current(u32),
    Legacy(u32),
    TooNew { found: u32, supported: u32 },
    Corrupt(String),
}

/// Inspect `schema_version` on a parsed JSON document.
/// Missing `schema_version` is treated as v0 (legacy). Newer versions return
/// `FsError::NewerSchema` without modifying the file.
pub fn check_schema_version(path: &Path, doc: &Value) -> Result<u32, FsError> {
    let Some(raw) = doc.get("schema_version") else {
        return Ok(0);
    };
    let Some(ver) = raw.as_u64() else {
        return Err(FsError::Invalid(format!(
            "{}: invalid schema_version (expected non-negative integer)",
            path.display()
        )));
    };
    let found = u32::try_from(ver).unwrap_or(u32::MAX);
    if found > CURRENT_SCHEMA_VERSION {
        return Err(FsError::NewerSchema {
            path: path.display().to_string(),
            found,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    Ok(found)
}

/// Stamp `schema_version` onto a JSON object before persisting it.
pub fn stamp_schema(doc: &mut Value) {
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("schema_version".to_owned(), json!(CURRENT_SCHEMA_VERSION));
    }
}

/// Create a one-time pre-migration backup in `<parent>/.carrel-backups/`.
pub fn backup_before_migration(path: &Path, from_version: u32) -> Result<Option<PathBuf>, FsError> {
    if !path.is_file() {
        return Ok(None);
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let backup_dir = parent.join(".carrel-backups");
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file.json".to_owned());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    fs::create_dir_all(&backup_dir).map_err(|e| FsError::from_io(Some(&backup_dir), e))?;
    let dest = backup_dir.join(format!("{file_name}.v{from_version}-{stamp}.bak"));
    let bytes = fs::read(path).map_err(|e| FsError::from_io(Some(path), e))?;
    fsutil::write_atomic(&dest, &bytes)?;
    tracing::info!(
        source = %path.display(),
        backup = %dest.display(),
        from_version,
        to_version = CURRENT_SCHEMA_VERSION,
        "backed up persisted file before schema migration"
    );
    Ok(Some(dest))
}

/// Validate and migrate a JSON document in memory from v0 -> v1.
/// Returns `Ok(true)` if the document was upgraded (and backed up on disk),
/// `Ok(false)` if already at the current version, or `Err(FsError::NewerSchema)`
/// if the file was written by a newer Carrel binary (leaving it untouched).
pub fn migrate_json_value(path: &Path, doc: &mut Value) -> Result<bool, FsError> {
    let found = check_schema_version(path, doc)?;
    if found >= CURRENT_SCHEMA_VERSION {
        return Ok(false);
    }
    let _ = backup_before_migration(path, found);
    stamp_schema(doc);
    Ok(true)
}

/// Read, validate schema version, and optionally migrate a JSON file on disk.
/// If `persist_migration` is true, v0 files are backed up and atomically upgraded to v1.
/// If `persist_migration` is false, no files or backups are written on disk.
/// Newer schema versions are rejected untouched with `FsError::NewerSchema`.
pub fn load_checked_json(path: &Path, persist_migration: bool) -> Result<Option<Value>, FsError> {
    let Some(mut doc) = fsutil::read_json_recover::<Value>(path)? else {
        return Ok(None);
    };
    if persist_migration {
        if migrate_json_value(path, &mut doc)? {
            fsutil::write_json_atomic(path, &doc)?;
        }
    } else {
        let found = check_schema_version(path, &doc)?;
        if found < CURRENT_SCHEMA_VERSION {
            stamp_schema(&mut doc);
        }
    }
    Ok(Some(doc))
}

/// Non-destructive schema probe used by `carrel-rs doctor`.
pub fn inspect_file_schema(path: &Path) -> SchemaCheck {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SchemaCheck::Missing,
        Err(e) => return SchemaCheck::Corrupt(e.to_string()),
    };
    let doc: Value = match serde_json::from_slice(fsutil::strip_bom(&bytes)) {
        Ok(v) => v,
        Err(e) => return SchemaCheck::Corrupt(e.to_string()),
    };
    match check_schema_version(path, &doc) {
        Ok(0) => SchemaCheck::Legacy(0),
        Ok(v) => SchemaCheck::Current(v),
        Err(FsError::NewerSchema {
            found, supported, ..
        }) => SchemaCheck::TooNew { found, supported },
        Err(e) => SchemaCheck::Corrupt(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_v0_with_backup_and_rejects_newer_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("config.json");
        let raw_v0 = r#"{"settings":{"theme":"dark"}}"#;
        fs::write(&legacy, raw_v0).unwrap();

        let loaded = load_checked_json(&legacy, true).unwrap().unwrap();
        assert_eq!(loaded["schema_version"], CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded["settings"]["theme"], "dark");
        let backups: Vec<_> = fs::read_dir(dir.path().join(".carrel-backups"))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(backups[0].path()).unwrap(), raw_v0);

        let future = dir.path().join("future.json");
        let raw_v99 = r#"{"schema_version":99,"settings":{"theme":"light"}}"#;
        fs::write(&future, raw_v99).unwrap();
        let err = load_checked_json(&future, true).unwrap_err();
        assert!(matches!(
            err,
            FsError::NewerSchema {
                found: 99,
                supported: 1,
                ..
            }
        ));
        assert_eq!(fs::read_to_string(&future).unwrap(), raw_v99);
    }
}
