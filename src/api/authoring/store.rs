//! Atomic writes and per-path locks for the app-owned files authoring updates.
//! Mirrors the pattern in `api/content/store.rs`; owned by the authoring wave.

use crate::{
    api::ApiError,
    fsutil::{self, FsError},
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Resolve a slash-separated rel under an existing `root`, allowing a missing
/// tail (e.g. a course folder still being created). Mirrors `fsutil::safe_join`
/// but canonicalizes the root once, so intermediate folders need not exist yet.
pub fn safe_rel(root: &Path, rel: &str) -> Result<PathBuf, ApiError> {
    fsutil::check_rel(rel)?;
    let canon_root = root.canonicalize().map_err(FsError::from)?;
    let mut joined = root.to_path_buf();
    for part in rel.split('/').filter(|part| !part.is_empty()) {
        joined.push(part);
    }
    let canon = canonicalize_existing(&joined)?;
    if !canon.starts_with(&canon_root) {
        return Err(FsError::UnsafePath.into());
    }
    Ok(canon)
}

fn canonicalize_existing(path: &Path) -> Result<PathBuf, ApiError> {
    if let Ok(canon) = path.canonicalize() {
        return Ok(canon);
    }
    let mut current = path.to_path_buf();
    let mut tail = Vec::new();
    while !current.exists() {
        let name = current
            .file_name()
            .ok_or_else(|| FsError::Invalid("path does not exist".into()))?;
        tail.push(name.to_os_string());
        if !current.pop() {
            return Err(FsError::Invalid("path does not exist".into()).into());
        }
    }
    let mut out = current.canonicalize().map_err(FsError::from)?;
    for part in tail.iter().rev() {
        out.push(part);
    }
    Ok(out)
}

fn path_lock(path: &Path) -> Arc<Mutex<()>> {
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// Serialize a read-modify-write of one app-owned file.
pub fn with_lock<T>(path: &Path, f: impl FnOnce() -> Result<T, ApiError>) -> Result<T, ApiError> {
    let lock = path_lock(path);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ApiError> {
    match fs::read(path) {
        Ok(bytes) => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            Ok(Some(serde_json::from_slice(bytes).map_err(FsError::from)?))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(FsError::Io(e).into()),
    }
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), ApiError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| FsError::Invalid(e.to_string()))?;
    write_bytes(path, &bytes)
}

pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    let parent = path
        .parent()
        .ok_or_else(|| FsError::Invalid("file has no parent folder".into()))?;
    fs::create_dir_all(parent).map_err(FsError::from)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| FsError::Invalid("file has no name".into()))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.{nanos}.{seq}.tmp"));
    if let Err(e) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(FsError::Io(e).into());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(FsError::Io(e).into());
    }
    Ok(())
}
