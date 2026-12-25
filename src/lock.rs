//! Per-library single-instance OS advisory lock (`<library>/.carrel.lock`).
//!
//! Uses Rust's standard `File::try_lock()` (exclusive OS advisory lock on Unix,
//! `LockFileEx` on Windows). Because Windows locks also prevent other processes
//! from reading the locked file, live instance metadata (PID, port, URL) is
//! stored in a sibling `.carrel.instance.json` file written atomically after
//! acquiring the lock.

use crate::fsutil::{self, FsError};
use crate::timeutil;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const LOCK_FILE: &str = ".carrel.lock";
pub const CONFIG_LOCK_FILE: &str = ".carrel-cfg.lock";
pub const INSTANCE_FILE: &str = ".carrel.instance.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockMetadata {
    pub pid: u32,
    pub port: u16,
    pub url: String,
    pub started: String,
    pub version: String,
}

#[derive(Debug, Error)]
pub enum LibraryLockError {
    #[error("library is already open in another Carrel instance{}", format_holder(.holder.as_ref()))]
    AlreadyLocked { holder: Option<LockMetadata> },
    #[error("could not acquire library lock: {0}")]
    Io(#[from] FsError),
}

fn format_holder(holder: Option<&LockMetadata>) -> String {
    match holder {
        Some(m) if !m.url.is_empty() => format!(" (PID {}, {})", m.pid, m.url),
        Some(m) => format!(" (PID {})", m.pid),
        None => String::new(),
    }
}

/// Non-destructive lock probe result for `carrel-rs doctor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockStatus {
    Free,
    Locked(Option<LockMetadata>),
    StaleMetadata(LockMetadata),
    Unavailable(String),
}

/// Holds an exclusive OS lock on `<library>/.carrel.lock` until dropped.
#[derive(Debug)]
pub struct LibraryLock {
    file: File,
    lock_path: PathBuf,
    instance_path: PathBuf,
    meta: LockMetadata,
}

impl LibraryLock {
    /// Acquire an exclusive non-blocking lock on `library_root`.
    pub fn acquire(
        library_root: &Path,
        port: u16,
        version: &str,
    ) -> Result<Self, LibraryLockError> {
        let lock_path = library_root.join(LOCK_FILE);
        let instance_path = library_root.join(INSTANCE_FILE);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| LibraryLockError::Io(FsError::from_io(Some(&lock_path), e)))?;

        match file.try_lock() {
            Ok(()) => {
                let url = if port > 0 {
                    format!("http://127.0.0.1:{port}/")
                } else {
                    String::new()
                };
                let meta = LockMetadata {
                    pid: std::process::id(),
                    port,
                    url,
                    started: timeutil::now_iso(),
                    version: version.to_owned(),
                };
                if let Err(err) = fsutil::write_json_atomic(&instance_path, &meta) {
                    tracing::warn!(
                        path = %instance_path.display(),
                        error = %err,
                        "could not write library instance metadata"
                    );
                }
                Ok(Self {
                    file,
                    lock_path,
                    instance_path,
                    meta,
                })
            }
            Err(TryLockError::WouldBlock) => {
                let holder = fsutil::read_json::<LockMetadata>(&instance_path)
                    .ok()
                    .flatten();
                Err(LibraryLockError::AlreadyLocked { holder })
            }
            Err(TryLockError::Error(err)) => Err(LibraryLockError::Io(FsError::from_io(
                Some(&lock_path),
                err,
            ))),
        }
    }

    /// Update the bound port/URL once the HTTP listener finishes binding (e.g. after port fallback).
    pub fn update_port(&mut self, port: u16) {
        self.meta.port = port;
        self.meta.url = if port > 0 {
            format!("http://127.0.0.1:{port}/")
        } else {
            String::new()
        };
        if let Err(err) = fsutil::write_json_atomic(&self.instance_path, &self.meta) {
            tracing::warn!(
                path = %self.instance_path.display(),
                error = %err,
                "could not update library instance port metadata"
            );
        }
    }

    pub fn metadata(&self) -> &LockMetadata {
        &self.meta
    }

    pub fn root(&self) -> Option<&Path> {
        self.lock_path.parent()
    }

    /// Inspect whether `library_root` is currently locked by another process.
    pub fn inspect(library_root: &Path) -> LockStatus {
        if !library_root.is_dir() {
            return LockStatus::Unavailable("library folder is missing or unavailable".into());
        }
        let lock_path = library_root.join(LOCK_FILE);
        let instance_path = library_root.join(INSTANCE_FILE);
        if !lock_path.exists() {
            return match fsutil::read_json::<LockMetadata>(&instance_path)
                .ok()
                .flatten()
            {
                Some(stale) => LockStatus::StaleMetadata(stale),
                None => LockStatus::Free,
            };
        }
        let file = match OpenOptions::new().read(true).write(true).open(&lock_path) {
            Ok(file) => file,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
                ) =>
            {
                return LockStatus::Unavailable(err.to_string());
            }
            Err(err) => {
                // On Windows, a sharing violation (ERROR_SHARING_VIOLATION) reports a live lock.
                #[cfg(windows)]
                {
                    let _ = err;
                    let holder = fsutil::read_json::<LockMetadata>(&instance_path)
                        .ok()
                        .flatten();
                    return LockStatus::Locked(holder);
                }
                #[cfg(not(windows))]
                {
                    return LockStatus::Unavailable(err.to_string());
                }
            }
        };
        match file.try_lock() {
            Ok(()) => {
                let _ = file.unlock();
                match fsutil::read_json::<LockMetadata>(&instance_path)
                    .ok()
                    .flatten()
                {
                    Some(stale) => LockStatus::StaleMetadata(stale),
                    None => LockStatus::Free,
                }
            }
            Err(TryLockError::WouldBlock) => {
                let holder = fsutil::read_json::<LockMetadata>(&instance_path)
                    .ok()
                    .flatten();
                LockStatus::Locked(holder)
            }
            Err(TryLockError::Error(err)) => LockStatus::Unavailable(err.to_string()),
        }
    }
}

impl Drop for LibraryLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.instance_path);
        // On Unix, do NOT unlink the lock file after unlocking: a concurrent opener
        // holding the old inode would race against a new opener creating a fresh inode.
        // Unlock explicitly instead of relying on closing `self.file`: a child process
        // being spawned holds a copy of the descriptor until it execs, and closing
        // ours would leave the library locked for that long.
        let _ = self.file.unlock();
        #[cfg(windows)]
        let _ = fs::remove_file(&self.lock_path);
    }
}

/// Non-blocking exclusive advisory lock on `<config_dir>/.carrel-cfg.lock`.
/// Used on startup to decide whether this process is the sole owner of the
/// shared config directory (so destructive crash recovery is safe).
#[derive(Debug)]
pub struct ConfigLock {
    file: File,
    #[allow(dead_code)]
    lock_path: PathBuf,
}

impl ConfigLock {
    pub fn try_acquire(cfg_dir: &Path) -> Option<Self> {
        let _ = fs::create_dir_all(cfg_dir);
        let lock_path = cfg_dir.join(CONFIG_LOCK_FILE);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .ok()?;
        match file.try_lock() {
            Ok(()) => Some(Self { file, lock_path }),
            Err(_) => None,
        }
    }
}

impl Drop for ConfigLock {
    fn drop(&mut self) {
        let _ = self.file.unlock(); // Explicit for the same reason as `LibraryLock`.
        #[cfg(windows)]
        let _ = fs::remove_file(&self.lock_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquire_blocks_second_holder_and_releases_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = LibraryLock::acquire(dir.path(), 4517, "0.1.0").unwrap();
        first.update_port(4518);
        assert_eq!(first.metadata().port, 4518);

        let err = LibraryLock::acquire(dir.path(), 4519, "0.1.0").unwrap_err();
        match err {
            LibraryLockError::AlreadyLocked { holder } => {
                let holder = holder.expect("holder metadata");
                assert_eq!(holder.port, 4518);
                assert_eq!(holder.url, "http://127.0.0.1:4518/");
            }
            other => panic!("expected AlreadyLocked, got {other:?}"),
        }

        drop(first);
        assert_eq!(LibraryLock::inspect(dir.path()), LockStatus::Free);
        let second = LibraryLock::acquire(dir.path(), 4520, "0.1.0").unwrap();
        assert_eq!(second.metadata().port, 4520);
    }

    #[cfg(unix)]
    #[test]
    fn drop_releases_locks_while_a_spawning_child_holds_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let library = LibraryLock::acquire(dir.path(), 4517, "0.1.0").unwrap();
        let config = ConfigLock::try_acquire(dir.path()).unwrap();
        // A duplicate shares the lock, like the descriptor a forked child inherits.
        let _copies = [
            library.file.try_clone().unwrap(),
            config.file.try_clone().unwrap(),
        ];

        drop(library);
        drop(config);
        assert_eq!(LibraryLock::inspect(dir.path()), LockStatus::Free);
        assert!(ConfigLock::try_acquire(dir.path()).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn unix_drop_preserves_lock_inode_and_removes_instance_json() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let lock_path = dir.path().join(LOCK_FILE);
        let inst_path = dir.path().join(INSTANCE_FILE);

        let guard = LibraryLock::acquire(dir.path(), 4517, "0.2.0").unwrap();
        assert!(inst_path.is_file());
        let inode_before = std::fs::metadata(&lock_path).unwrap().ino();

        drop(guard);
        assert!(!inst_path.exists());
        let inode_after = std::fs::metadata(&lock_path).unwrap().ino();
        assert_eq!(inode_before, inode_after);
    }
}
