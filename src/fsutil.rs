//! Path validation, locking, atomic persistence, BOM-safe reads and OS helpers.

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Deserialize JSON `null` as `T::default()` (Go emits `null` for nil slices/maps).
pub fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
}
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FsError {
    #[error("path outside the allowed folder")]
    UnsafePath,
    #[error("invalid name '{0}': reserved or malformed on this filesystem")]
    ReservedName(String),
    #[error("path is too long: {0}")]
    PathTooLong(String),
    #[error("name conflict: '{0}' collides with an existing item (case-insensitive)")]
    CaseCollision(String),
    #[error("file is locked by another process ({path}): {detail}")]
    Locked { path: String, detail: String },
    #[error("disk is full while writing {0}")]
    DiskFull(String),
    #[error("filesystem is read-only ({0})")]
    ReadOnlyFs(String),
    #[error("permission denied accessing {0}")]
    PermissionDenied(String),
    #[error("corrupted JSON in {path}: {detail}")]
    CorruptedJson {
        path: String,
        backup: Option<String>,
        detail: String,
    },
    #[error(
        "file {path} uses schema version {found}, which is newer than this Carrel binary supports (v{supported})"
    )]
    NewerSchema {
        path: String,
        found: u32,
        supported: u32,
    },
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}

impl FsError {
    /// Classify an OS I/O error into a typed `FsError` carrying path context.
    pub fn from_io(path: Option<&Path>, error: io::Error) -> Self {
        let label = path
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "file".to_owned());
        if is_sharing_violation(&error) {
            return Self::Locked {
                path: label,
                detail: error.to_string(),
            };
        }
        if is_disk_full(&error) {
            return Self::DiskFull(label);
        }
        if is_read_only_fs(&error) {
            return Self::ReadOnlyFs(label);
        }
        match error.kind() {
            io::ErrorKind::NotFound => Self::Io(error),
            io::ErrorKind::PermissionDenied => Self::PermissionDenied(label),
            _ => Self::Io(error),
        }
    }
}

/// True for Windows sharing/lock violations (ERROR_SHARING_VIOLATION=32, ERROR_LOCK_VIOLATION=33).
pub fn is_sharing_violation(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(32 | 33))
    }
    #[cfg(not(windows))]
    {
        let _ = error;
        false
    }
}

fn is_disk_full(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::StorageFull {
        return true;
    }
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(112 | 39))
    }
    #[cfg(not(windows))]
    {
        matches!(error.raw_os_error(), Some(28))
    }
}

fn is_read_only_fs(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::ReadOnlyFilesystem {
        return true;
    }
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(19))
    }
    #[cfg(not(windows))]
    {
        matches!(error.raw_os_error(), Some(30))
    }
}

/// True for Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`),
/// with or without an extension (e.g. `con.txt`).
pub fn is_windows_reserved_name(segment: &str) -> bool {
    let trimmed = segment.trim_end_matches(['.', ' ']);
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// A single path segment used as a course or lesson id.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && !s.ends_with('.')
        && !s.ends_with(' ')
        && !is_windows_reserved_name(s)
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
                )
        })
}

/// Reject absolute paths, Windows roots, reserved device names, control chars and any `..` segment.
pub fn check_rel(s: &str) -> Result<(), FsError> {
    if s.len() > 240 {
        return Err(FsError::PathTooLong(clip_text(s, 80)));
    }
    if s.chars().any(|c| c.is_control()) {
        return Err(FsError::UnsafePath);
    }
    let r = s.replace('\\', "/");
    if r.starts_with('/') || s.contains(':') || Path::new(&r).is_absolute() {
        return Err(FsError::UnsafePath);
    }
    if Path::new(&r).components().any(|c| {
        matches!(
            c,
            Component::Prefix(_) | Component::RootDir | Component::ParentDir
        )
    }) || r.split('/').any(|seg| seg == "..")
    {
        return Err(FsError::UnsafePath);
    }
    for seg in r.split('/').filter(|seg| !seg.is_empty()) {
        if seg == "." {
            continue;
        }
        if seg.ends_with('.') || seg.ends_with(' ') || is_windows_reserved_name(seg) {
            return Err(FsError::ReservedName(seg.to_owned()));
        }
    }
    Ok(())
}

/// True if `dir` already contains an entry matching `name` case-insensitively
/// (optionally ignoring `ignore_exact` for in-place casing renames).
pub fn has_case_collision(dir: &Path, name: &str, ignore_exact: Option<&str>) -> bool {
    let target = name.to_ascii_lowercase();
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let existing = entry.file_name().to_string_lossy().into_owned();
        if ignore_exact.is_some_and(|ignored| existing == ignored) {
            return false;
        }
        existing.to_ascii_lowercase() == target
    })
}

/// Resolve `rel` under `root`, following symlinks as far as the path exists.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FsError> {
    check_rel(rel)?;
    let joined = root.join(rel.replace('\\', "/"));
    let canon_root = root.canonicalize()?;
    let canon = canonicalize_existing(&joined)?;
    if !canon.starts_with(&canon_root) {
        return Err(FsError::UnsafePath);
    }
    Ok(canon)
}

/// Canonicalize the longest existing prefix, then re-append the missing tail.
pub(crate) fn canonicalize_existing(path: &Path) -> Result<PathBuf, FsError> {
    if let Ok(p) = path.canonicalize() {
        return Ok(p);
    }
    let mut cur = path.to_path_buf();
    let mut tail = Vec::new();
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return Err(FsError::Invalid("path does not exist".into()));
        };
        tail.push(name.to_os_string());
        if !cur.pop() {
            return Err(FsError::Invalid("path does not exist".into()));
        }
    }
    let mut out = cur.canonicalize()?;
    for part in tail.iter().rev() {
        out.push(part);
    }
    Ok(out)
}

fn path_lock_map() -> &'static Mutex<HashMap<PathBuf, Weak<Mutex<()>>>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> = OnceLock::new();
    LOCKS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_key(path: &Path) -> PathBuf {
    canonicalize_existing(path)
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Return a process-local mutex keyed by normalized path without leaking dead entries.
pub fn path_lock(path: &Path) -> Arc<Mutex<()>> {
    let key = lock_key(path);
    let mut guard = path_lock_map().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.get(&key).and_then(Weak::upgrade) {
        return existing;
    }
    if guard.len() > 256 {
        guard.retain(|_, weak| weak.strong_count() > 0);
    }
    let lock = Arc::new(Mutex::new(()));
    guard.insert(key, Arc::downgrade(&lock));
    lock
}

pub fn with_path_lock<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    let key = lock_key(path);
    let lock = {
        let mut guard = path_lock_map().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard.get(&key).and_then(Weak::upgrade) {
            existing
        } else {
            if guard.len() > 256 {
                guard.retain(|_, weak| weak.strong_count() > 0);
            }
            let lock = Arc::new(Mutex::new(()));
            guard.insert(key.clone(), Arc::downgrade(&lock));
            lock
        }
    };
    let out = {
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        f()
    };
    drop(lock);
    let mut guard = path_lock_map().lock().unwrap_or_else(|e| e.into_inner());
    if guard.get(&key).is_some_and(|weak| weak.strong_count() == 0) {
        guard.remove(&key);
    }
    out
}

/// Windows can report `PermissionDenied` or sharing violations while an antivirus,
/// sync client, or the Search Indexer still holds a handle; retry briefly before giving up.
const PERMISSION_RETRIES: u8 = 5;

fn permission_backoff(attempt: u8) {
    std::thread::sleep(Duration::from_millis(15u64 << attempt.min(5)));
}

fn is_transient_lock_err(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || is_sharing_violation(error)
}

/// Rename `from` -> `to`, retrying briefly on transient Windows lock/AV contention.
pub fn rename_retry(from: &Path, to: &Path) -> Result<(), FsError> {
    let mut attempt = 0u8;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if is_transient_lock_err(&error) && attempt < PERMISSION_RETRIES => {
                tracing::warn!(
                    from = %from.display(),
                    to = %to.display(),
                    attempt,
                    error = %error,
                    "rename blocked by file lock; retrying"
                );
                permission_backoff(attempt);
                attempt += 1;
            }
            Err(error) if is_transient_lock_err(&error) => {
                return Err(FsError::Locked {
                    path: from.display().to_string(),
                    detail: error.to_string(),
                });
            }
            Err(error) => return Err(FsError::from_io(Some(to), error)),
        }
    }
}

/// Remove a file if present, retrying briefly on transient Windows lock/AV contention.
pub fn remove_file_retry(path: &Path) -> Result<(), FsError> {
    let mut attempt = 0u8;
    loop {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if is_transient_lock_err(&error) && attempt < PERMISSION_RETRIES => {
                tracing::warn!(
                    path = %path.display(),
                    attempt,
                    error = %error,
                    "remove_file blocked by file lock; retrying"
                );
                permission_backoff(attempt);
                attempt += 1;
            }
            Err(error) if is_transient_lock_err(&error) => {
                return Err(FsError::Locked {
                    path: path.display().to_string(),
                    detail: error.to_string(),
                });
            }
            Err(error) => return Err(FsError::from_io(Some(path), error)),
        }
    }
}

/// Remove a directory tree if present, retrying briefly on transient Windows lock/AV contention.
pub fn remove_dir_all_retry(path: &Path) -> Result<(), FsError> {
    let mut attempt = 0u8;
    loop {
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if is_transient_lock_err(&error) && attempt < PERMISSION_RETRIES => {
                tracing::warn!(
                    path = %path.display(),
                    attempt,
                    error = %error,
                    "remove_dir_all blocked by file lock; retrying"
                );
                permission_backoff(attempt);
                attempt += 1;
            }
            Err(error) if is_transient_lock_err(&error) => {
                return Err(FsError::Locked {
                    path: path.display().to_string(),
                    detail: error.to_string(),
                });
            }
            Err(error) => return Err(FsError::from_io(Some(path), error)),
        }
    }
}

/// Clean up stale `.*.tmp` files left behind by a crash mid-write under `root`.
pub fn cleanup_stale_temps(root: &Path) -> usize {
    fn walk(dir: &Path, removed: &mut usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if matches!(
                    name.as_str(),
                    ".git" | "node_modules" | "target" | ".carrel-backups"
                ) {
                    continue;
                }
                walk(&entry.path(), removed);
            } else if ft.is_file()
                && name.starts_with('.')
                && name.ends_with(".tmp")
                && fs::remove_file(entry.path()).is_ok()
            {
                *removed += 1;
            }
        }
    }
    let mut removed = 0;
    walk(root, &mut removed);
    if removed > 0 {
        tracing::info!(
            root = %root.display(),
            removed,
            "cleaned up stale temporary files on startup"
        );
    }
    removed
}

/// Copy a file into `<parent>/.carrel-backups/` before a destructive delete so
/// accidental removals can still be recovered manually on disk.
pub fn backup_file(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup".to_owned());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup_dir = parent.join(".carrel-backups");
    let dest = if fs::create_dir_all(&backup_dir).is_ok() {
        backup_dir.join(format!("{name}.deleted-{stamp}.bak"))
    } else {
        return None;
    };
    fs::copy(path, &dest).ok().map(|_| dest)
}

/// Move or copy a corrupted file aside into `.carrel-backups/` so data is never lost.
pub fn backup_corrupt_file(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "corrupt.json".to_owned());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup_dir = parent.join(".carrel-backups");
    let dest = if fs::create_dir_all(&backup_dir).is_ok() {
        backup_dir.join(format!("{name}.corrupt-{stamp}.bak"))
    } else {
        parent.join(format!("{name}.corrupt-{stamp}.bak"))
    };
    let bytes = fs::read(path).ok()?;
    if fs::write(&dest, &bytes).is_ok() {
        tracing::warn!(
            path = %path.display(),
            backup = %dest.display(),
            "backed up corrupted file"
        );
        return Some(dest);
    }
    None
}

/// Read JSON from `path`; if malformed, back up the corrupt file and return `FsError::CorruptedJson`.
pub fn read_json_recover<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, FsError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(FsError::from_io(Some(path), e)),
    };
    match serde_json::from_slice(strip_bom(&bytes)) {
        Ok(val) => Ok(Some(val)),
        Err(err) => {
            let backup = backup_corrupt_file(path).map(|p| p.display().to_string());
            Err(FsError::CorruptedJson {
                path: path.display().to_string(),
                backup,
                detail: err.to_string(),
            })
        }
    }
}

/// Rewrite an existing file in place. Not crash-atomic; only used when the
/// temp-file route is denied and the destination is an existing regular file.
/// `write(true)` without `create(true)` never creates a file and never
/// succeeds on a directory.
fn write_in_place(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)
        .map_err(|e| FsError::from_io(Some(path), e))?;
    file.write_all(bytes)
        .map_err(|e| FsError::from_io(Some(path), e))?;
    file.flush().map_err(|e| FsError::from_io(Some(path), e))?;
    file.sync_all()
        .map_err(|e| FsError::from_io(Some(path), e))?;
    Ok(())
}

/// Atomic same-directory temp-file write + fsync + persist. Callers hold any logical locks.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| FsError::from_io(Some(parent), e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| FsError::Invalid("file has no name".into()))?;
    let prefix = format!(".{name}.");

    // The temp file itself can be denied even when the destination is fine
    // (antivirus, Search Indexer, protected-folder policy). Retry briefly, then
    // degrade to an in-place rewrite of an existing regular file.
    let mut create_attempt = 0u8;
    let mut tmp = loop {
        match tempfile::Builder::new()
            .prefix(&prefix)
            .suffix(".tmp")
            .tempfile_in(parent)
        {
            Ok(tmp) => break tmp,
            Err(error) if is_transient_lock_err(&error) => {
                if create_attempt < PERMISSION_RETRIES {
                    tracing::warn!(
                        path = %path.display(),
                        stage = "create temp",
                        attempt = create_attempt,
                        error = %error,
                        "temporary file denied; retrying"
                    );
                    permission_backoff(create_attempt);
                    create_attempt += 1;
                    continue;
                }
                if path.is_file() {
                    tracing::warn!(
                        path = %path.display(),
                        stage = "create temp",
                        error = %error,
                        "temporary file denied; falling back to in-place write"
                    );
                    return write_in_place(path, bytes);
                }
                return Err(FsError::from_io(Some(path), error));
            }
            Err(error) => return Err(FsError::from_io(Some(path), error)),
        }
    };

    if let Err(error) = tmp
        .write_all(bytes)
        .and_then(|()| tmp.flush())
        .and_then(|()| tmp.as_file().sync_all())
    {
        drop(tmp);
        if is_transient_lock_err(&error) && path.is_file() {
            tracing::warn!(
                path = %path.display(),
                stage = "write temp",
                error = %error,
                "temporary file write denied; falling back to in-place write"
            );
            return write_in_place(path, bytes);
        }
        return Err(FsError::from_io(Some(path), error));
    }

    // On Windows a rename over an existing file can transiently fail while an
    // antivirus/Indexer/sync client holds a lock. Retry briefly with backoff.
    let mut pending = tmp.persist(path);
    let mut persist_attempt = 0u8;
    loop {
        match pending {
            Ok(_) => return Ok(()),
            Err(err) => {
                let error = err.error;
                let retryable = is_transient_lock_err(&error) && path.is_file();
                if retryable && persist_attempt < PERMISSION_RETRIES {
                    tracing::warn!(
                        path = %path.display(),
                        stage = "persist temp",
                        attempt = persist_attempt,
                        error = %error,
                        "atomic persist denied; retrying"
                    );
                    permission_backoff(persist_attempt);
                    pending = err.file.persist(path);
                    persist_attempt += 1;
                    continue;
                }
                if retryable {
                    tracing::warn!(
                        path = %path.display(),
                        stage = "persist temp",
                        error = %error,
                        "atomic persist still denied; falling back to in-place write"
                    );
                    return write_in_place(path, bytes);
                }
                return Err(FsError::from_io(Some(path), error));
            }
        }
    }
}

/// Atomic same-directory temp-file write + fsync + persist, streaming chunks
/// directly from `reader` so large spilled uploads are never buffered in RAM.
pub fn write_atomic_from_reader<R: Read>(path: &Path, reader: &mut R) -> Result<(), FsError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| FsError::from_io(Some(parent), e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| FsError::Invalid("file has no name".into()))?;
    let prefix = format!(".{name}.");

    let mut create_attempt = 0u8;
    let mut tmp = loop {
        match tempfile::Builder::new()
            .prefix(&prefix)
            .suffix(".tmp")
            .tempfile_in(parent)
        {
            Ok(tmp) => break tmp,
            Err(error) if is_transient_lock_err(&error) && create_attempt < PERMISSION_RETRIES => {
                tracing::warn!(
                    path = %path.display(),
                    stage = "create temp",
                    attempt = create_attempt,
                    error = %error,
                    "temporary file denied; retrying"
                );
                permission_backoff(create_attempt);
                create_attempt += 1;
            }
            Err(error) => return Err(FsError::from_io(Some(path), error)),
        }
    };

    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| FsError::from_io(Some(path), e))?;
        if n == 0 {
            break;
        }
        tmp.write_all(&buf[..n])
            .map_err(|e| FsError::from_io(Some(path), e))?;
    }
    tmp.flush().map_err(|e| FsError::from_io(Some(path), e))?;
    tmp.as_file()
        .sync_all()
        .map_err(|e| FsError::from_io(Some(path), e))?;

    let mut pending = tmp.persist(path);
    let mut persist_attempt = 0u8;
    loop {
        match pending {
            Ok(_) => return Ok(()),
            Err(err) => {
                let error = err.error;
                if is_transient_lock_err(&error) && persist_attempt < PERMISSION_RETRIES {
                    tracing::warn!(
                        path = %path.display(),
                        stage = "persist temp",
                        attempt = persist_attempt,
                        error = %error,
                        "atomic persist denied; retrying"
                    );
                    permission_backoff(persist_attempt);
                    pending = err.file.persist(path);
                    persist_attempt += 1;
                    continue;
                }
                return Err(FsError::from_io(Some(path), error));
            }
        }
    }
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), FsError> {
    let bytes = serde_json::to_vec_pretty(value)?;
    write_atomic(path, &bytes)
}

pub fn write_json_atomic_nl<T: Serialize>(path: &Path, value: &T) -> Result<(), FsError> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

pub fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

pub fn strip_bom_str(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

pub fn read_text(path: &Path) -> Result<Option<String>, FsError> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(strip_bom_str(&s).to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(FsError::Io(e)),
    }
}

pub fn read_text_or_empty(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| strip_bom_str(&s).to_owned())
        .unwrap_or_default()
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, FsError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(strip_bom(&bytes))?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(FsError::Io(e)),
    }
}

pub fn read_json_value(path: &Path) -> Option<serde_json::Value> {
    read_json(path).ok().flatten()
}

pub fn remove_if_exists(path: &Path) -> Result<(), FsError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(FsError::Io(e)),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn sha256_file(path: &Path) -> Result<(String, i64), FsError> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size = 0i64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as i64;
        hash.update(&buf[..n]);
    }
    let hex = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((hex, size))
}

pub fn restricted_folders(root: &Path) -> HashSet<String> {
    read_json_value(&root.join("carrel.json"))
        .and_then(|doc| {
            doc.get("restricted_folders")
                .and_then(|v| v.as_array())
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|v| v.as_str())
                        .map(|s| s.to_ascii_lowercase())
                        .collect()
                })
        })
        .unwrap_or_default()
}

/// True when a course is marked restricted in `study/course.json` or listed in
/// `carrel.json` `restricted_folders`. Restricted courses never have their
/// PDFs read, searched, or cropped autonomously.
pub fn course_is_restricted(library_root: &Path, course_id: &str) -> Result<bool, FsError> {
    if !valid_name(course_id) {
        return Err(FsError::ReservedName(course_id.to_owned()));
    }
    let root = safe_join(library_root, ".")?;
    if restricted_folders(&root).contains(&course_id.to_ascii_lowercase()) {
        return Ok(true);
    }
    let course = safe_join(&root, course_id)?;
    Ok(safe_join(&course, "study/course.json")
        .ok()
        .and_then(|path| read_json_value(&path))
        .unwrap_or(serde_json::Value::Null)
        .get("restricted")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false))
}

pub fn home_dir() -> Option<PathBuf> {
    let primary = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(primary)
        .filter(|v| !v.is_empty())
        .or_else(|| {
            if cfg!(windows) {
                std::env::var_os("HOME").filter(|v| !v.is_empty())
            } else {
                None
            }
        })
        .map(PathBuf::from)
}

pub fn home_dir_string() -> String {
    home_dir()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn clip_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

/// Open a URL in the user's default browser (or log it when `CARREL_OPEN_URL_LOG` is set).
pub fn open_browser_url(url: &str) -> Result<(), String> {
    if let Some(log) = std::env::var_os("CARREL_OPEN_URL_LOG").filter(|v| !v.is_empty()) {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|e| e.to_string())?;
        writeln!(file, "{url}").map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(windows)]
    {
        open_in_windows(url)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        open_in_linux(url)
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn open_in_linux(url: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let mut errors = Vec::new();
    for (program, args) in [
        ("xdg-open", [url].as_slice()),
        ("gio", ["open", url].as_slice()),
        ("sensible-browser", [url].as_slice()),
    ] {
        match Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => return Ok(()),
            Err(error) => errors.push(format!("{program}: {error}")),
        }
    }
    Err(errors.join("; "))
}

/// Hand `url` to the shell the way Explorer does for a double-click, then fall
/// back to the launch commands other tools use. `ShellExecuteW` is the only one
/// that reports why it refused: the two fallbacks return success as soon as the
/// helper process starts, so a broken browser association fails silently.
#[cfg(windows)]
fn open_in_windows(url: &str) -> Result<(), String> {
    let mut errors = Vec::new();
    match shell_execute(url) {
        Ok(()) => return Ok(()),
        Err(error) => errors.push(format!("shell: {error}")),
    }
    use std::os::windows::process::CommandExt as _;
    let start = ["/c", "start", "", url];
    let handler = ["url.dll,FileProtocolHandler", url];
    for (program, arguments) in [("cmd", start.as_slice()), ("rundll32", handler.as_slice())] {
        let spawned = std::process::Command::new(program)
            .args(arguments)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW: no console flash
            .spawn();
        match spawned {
            Ok(_) => return Ok(()),
            Err(error) => errors.push(format!("{program}: {error}")),
        }
    }
    Err(errors.join("; "))
}

/// `ShellExecuteW("open", url)`: a return value above 32 means accepted.
/// Initializes COM STA on the calling thread (required by Shell extensions when
/// invoked from a background worker thread) and balances it with `CoUninitialize`.
#[cfg(windows)]
fn shell_execute(url: &str) -> Result<(), String> {
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt as _;
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
    let operation = wide("open");
    let target = wide(url);
    // SAFETY: STA COM init/uninit are balanced on this thread whenever hr >= 0;
    // both wide strings are NUL-terminated and outlive ShellExecuteW.
    let result = unsafe {
        let hr = CoInitializeEx(
            std::ptr::null_mut(),
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        );
        let rc = ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        ) as isize;
        if hr >= 0 {
            CoUninitialize();
        }
        rc
    };
    if result <= 32 {
        return Err(format!("ShellExecuteW returned {result}"));
    }
    Ok(())
}

/// True on Windows when this process is running below Medium Integrity (for
/// example because the binary inherited `Mandatory Label\Low Mandatory Level`
/// from a sandboxed folder), which blocks browser activation and writes to
/// normal user folders. Always `false` on non-Windows platforms.
pub fn is_low_integrity_process() -> bool {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn OpenProcessToken(process: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
            fn GetTokenInformation(
                token: *mut c_void,
                info_class: u32,
                info: *mut c_void,
                len: u32,
                ret_len: *mut u32,
            ) -> i32;
            fn GetSidSubAuthorityCount(sid: *mut c_void) -> *mut u8;
            fn GetSidSubAuthority(sid: *mut c_void, sub: u32) -> *mut u32;
        }
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_INTEGRITY_LEVEL: u32 = 25;
        const SECURITY_MANDATORY_MEDIUM_RID: u32 = 0x2000;
        // SAFETY: all handles/buffers are local and validated before dereference.
        unsafe {
            let mut token: *mut c_void = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0
                || token.is_null()
            {
                return false;
            }
            let mut needed = 0u32;
            GetTokenInformation(
                token,
                TOKEN_INTEGRITY_LEVEL,
                std::ptr::null_mut(),
                0,
                &mut needed,
            );
            if needed < std::mem::size_of::<*mut c_void>() as u32 {
                CloseHandle(token);
                return false;
            }
            let mut buf = vec![0u8; needed as usize];
            let ok = GetTokenInformation(
                token,
                TOKEN_INTEGRITY_LEVEL,
                buf.as_mut_ptr().cast::<c_void>(),
                needed,
                &mut needed,
            );
            CloseHandle(token);
            if ok == 0 {
                return false;
            }
            // First field of TOKEN_MANDATORY_LABEL is SID_AND_ATTRIBUTES.Sid.
            let sid = std::ptr::read_unaligned(buf.as_ptr().cast::<*mut c_void>());
            if sid.is_null() {
                return false;
            }
            let count_ptr = GetSidSubAuthorityCount(sid);
            if count_ptr.is_null() || *count_ptr == 0 {
                return false;
            }
            let rid_ptr = GetSidSubAuthority(sid, u32::from(*count_ptr - 1));
            !rid_ptr.is_null() && *rid_ptr < SECURITY_MANDATORY_MEDIUM_RID
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Turns on VT (ANSI) processing for the attached console and reports whether
/// coloured output will render. A redirected stdout, `NO_COLOR`, or a console
/// that refuses the mode all mean plain text.
pub fn enable_ansi_console() -> bool {
    use std::io::IsTerminal as _;
    let enabled = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    #[cfg(windows)]
    {
        enabled && enable_virtual_terminal()
    }
    #[cfg(not(windows))]
    {
        enabled
    }
}

/// `ENABLE_VIRTUAL_TERMINAL_PROCESSING` on the standard output console. The
/// console a double-click creates starts without it and would print escape
/// codes as literal text, so colours are only safe once this succeeds.
#[cfg(windows)]
fn enable_virtual_terminal() -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn GetConsoleMode(console: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: *mut c_void, mode: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = u32::MAX - 10; // -11
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    // SAFETY: the handle comes from this process, the mode word points at a
    // live local, and the calls only read and set console state.
    unsafe {
        let console = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(console, &mut mode) == 0 {
            return false;
        }
        if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
            return true;
        }
        SetConsoleMode(console, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names() {
        for s in ["GDGE", "0001-intro", "a.b"] {
            assert!(valid_name(s), "{s}");
        }
        for s in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "C:x",
            "a*b",
            "a:b",
            "a?b",
            "a\0b",
            &"x".repeat(201),
        ] {
            assert!(!valid_name(s), "{s}");
        }
    }

    #[test]
    fn traversal_rejected() {
        for s in [
            "../x",
            "a/../b",
            "a\\..\\b",
            "C:/x",
            "C:x",
            "/x",
            "\\\\server\\share",
            "x:",
        ] {
            assert!(check_rel(s).is_err(), "{s}");
        }
        assert!(check_rel("study/lessons/0001-intro").is_ok());
    }

    #[test]
    fn symlink_escape() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "x").unwrap();
        let link = root.path().join("link");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(outside.path(), &link);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(outside.path(), &link);
        // Creating symlinks needs Developer Mode on Windows; skip there.
        if linked.is_err() {
            return;
        }
        assert!(safe_join(root.path(), "link/secret.txt").is_err());
        assert!(safe_join(root.path(), "link").is_err());
        assert!(safe_join(root.path(), "study/course.json").is_ok());
    }

    #[test]
    fn write_atomic_rejects_directory_and_leaves_no_temp_files() {
        let root = tempfile::tempdir().unwrap();

        // A directory destination must fail: neither retry nor fallback may create a file.
        let as_dir = root.path().join("config.json");
        fs::create_dir(&as_dir).unwrap();
        assert!(write_atomic(&as_dir, b"{}").is_err());
        assert!(as_dir.is_dir());

        // A normal write succeeds and leaves no temp files behind.
        let dest = root.path().join("settings.json");
        write_atomic(&dest, b"{\"ok\":true}").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"{\"ok\":true}");
        let leftovers: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn with_path_lock_serializes_concurrent_access_and_prunes_dead_entries() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("shared.json");
        let in_section = Arc::new(AtomicUsize::new(0));
        let overlap = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(4));

        let mut handles = Vec::new();
        for _ in 0..4 {
            let p = target.clone();
            let inside = Arc::clone(&in_section);
            let saw_overlap = Arc::clone(&overlap);
            let b = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                b.wait();
                for _ in 0..25 {
                    with_path_lock(&p, || {
                        if inside.fetch_add(1, Ordering::SeqCst) > 0 {
                            saw_overlap.fetch_add(1, Ordering::SeqCst);
                        }
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    });
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(overlap.load(Ordering::SeqCst), 0);

        for i in 0..1000 {
            let unique = root.path().join(format!("ephemeral-{i}.json"));
            let _ = path_lock(&unique);
        }
        for i in 0..1000 {
            let unique = root.path().join(format!("with-lock-{i}.json"));
            with_path_lock(&unique, || {});
        }
        let map_len = path_lock_map().lock().unwrap().len();
        assert!(
            map_len <= 257,
            "path lock map must prune dead Weak entries, got {map_len}"
        );
    }

    #[test]
    fn write_atomic_from_reader_streams_exact_bytes() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("nested").join("streamed.bin");
        let data: Vec<u8> = (0..(200 * 1024)).map(|i| (i % 251) as u8).collect();
        let mut cursor = io::Cursor::new(&data);
        write_atomic_from_reader(&dest, &mut cursor).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
    }
}
