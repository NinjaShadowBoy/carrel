//! Path validation, locking, atomic persistence, BOM-safe reads and OS helpers.

use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Debug)]
pub enum FsError {
    UnsafePath,
    Io(io::Error),
    Json(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsafePath => write!(f, "path outside the allowed folder"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Json(e) => write!(f, "{e}"),
            Self::Invalid(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for FsError {}

impl From<io::Error> for FsError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for FsError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// A single path segment used as a course or lesson id.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && !s.chars().any(|c| {
            matches!(
                c,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            )
        })
}

/// Reject absolute paths, Windows roots and any `..` segment in a client path.
pub fn check_rel(s: &str) -> Result<(), FsError> {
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
    Ok(())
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

/// Return a process-local mutex keyed by normalized path (no leaked boxes).
pub fn path_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = canonicalize_existing(path)
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

pub fn with_path_lock<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    let lock = path_lock(path);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

/// Windows can report `PermissionDenied` while an antivirus or the Search
/// Indexer still holds a handle; retry briefly before giving up.
const PERMISSION_RETRIES: u8 = 3;

fn permission_backoff(attempt: u8) {
    std::thread::sleep(Duration::from_millis(10u64 << attempt));
}

/// Rewrite an existing file in place. Not crash-atomic; only used when the
/// temp-file route is denied and the destination is an existing regular file.
/// `write(true)` without `create(true)` never creates a file and never
/// succeeds on a directory.
fn write_in_place(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()?;
    Ok(())
}

/// Atomic same-directory temp-file write + persist. Callers hold any logical locks.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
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
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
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
                return Err(FsError::Io(error));
            }
            Err(error) => return Err(FsError::Io(error)),
        }
    };

    if let Err(error) = tmp.write_all(bytes).and_then(|()| tmp.flush()) {
        drop(tmp);
        if error.kind() == io::ErrorKind::PermissionDenied && path.is_file() {
            tracing::warn!(
                path = %path.display(),
                stage = "write temp",
                error = %error,
                "temporary file write denied; falling back to in-place write"
            );
            return write_in_place(path, bytes);
        }
        return Err(FsError::Io(error));
    }

    // On Windows a rename over an existing file can transiently fail while an
    // antivirus/Indexer holds a lock. Rename temp file back and retry briefly.
    let mut pending = tmp.persist(path);
    let mut persist_attempt = 0u8;
    loop {
        match pending {
            Ok(_) => return Ok(()),
            Err(err) => {
                let error = err.error;
                // Only retry a transient permission denial on an existing regular file.
                let retryable = error.kind() == io::ErrorKind::PermissionDenied && path.is_file();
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
                return Err(FsError::Io(error));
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
    let result = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ());
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ());
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ());
    result.map_err(|error| error.to_string())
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
}
