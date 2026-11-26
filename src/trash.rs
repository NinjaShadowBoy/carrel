//! Server-side staged deletes and short-lived undo holding area.
//!
//! Reversible deletes stage affected files/directories and pre-edit JSON
//! snapshots under `<root>/.carrel-staged/<token>/` (`meta.json` + `payload/`).
//! Entries are finalized automatically after the undo window (default 15 s) or
//! on the next startup. Entries left in `state == "staging"` due to a crash
//! mid-delete are rolled back automatically on startup.

use crate::fsutil::{self, FsError};
use crate::schema::CURRENT_SCHEMA_VERSION;
use crate::timeutil;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const STAGED_DIR: &str = ".carrel-staged";
pub const DEFAULT_UNDO_TTL_SECS: u64 = 15;

static TOKEN_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum RestoreOp {
    /// A file or directory moved into `payload/<slot>`; restore moves it back to `orig_rel`.
    MoveBack { slot: String, orig_rel: String },
    /// A file whose pre-delete bytes were snapshotted into `payload/<slot>`; restore writes them back.
    RestoreSnapshot { slot: String, orig_rel: String },
    /// Restore a saved settings document verbatim into `config.json`.
    RestoreSettings { settings: Value },
    /// Restore a removed job record into the in-memory/persisted job store.
    RestoreJob { job: Value },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UndoManifest {
    pub schema_version: u32,
    pub token: String,
    pub scope: String,
    pub kind: String,
    pub course: String,
    pub target_id: String,
    pub label: String,
    pub created: String,
    pub expires_at: u64,
    pub state: String,
    pub ops: Vec<RestoreOp>,
    #[serde(default)]
    pub changed_events: Vec<Value>,
}

/// Summary of startup reconciliation returned for telemetry/tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub rolled_back: usize,
    pub finalized: usize,
    pub restored: usize,
}

fn new_token() -> String {
    let now = timeutil::now_unix_secs();
    let seq = TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    format!("u-{now}-{pid:x}-{seq:04x}")
}

pub fn staged_root(root: &Path) -> PathBuf {
    root.join(STAGED_DIR)
}

fn entry_dir(root: &Path, token: &str) -> Result<PathBuf, FsError> {
    if !fsutil::valid_name(token) || !token.starts_with("u-") {
        return Err(FsError::UnsafePath);
    }
    fsutil::safe_join(&staged_root(root), token)
}

/// Active transaction handle while staging a reversible delete.
/// Must be completed with [`StagingTx::commit`]; if dropped without committing
/// (or if the process crashes), startup reconciliation rolls it back.
pub struct StagingTx {
    root: PathBuf,
    dir: PathBuf,
    payload_dir: PathBuf,
    manifest: UndoManifest,
    slot_seq: usize,
    committed: bool,
}

impl StagingTx {
    pub fn begin(
        root: &Path,
        scope: &str,
        kind: &str,
        course: &str,
        target_id: &str,
        label: &str,
    ) -> Result<Self, FsError> {
        let token = new_token();
        let staged = staged_root(root);
        fs::create_dir_all(&staged).map_err(|e| FsError::from_io(Some(&staged), e))?;
        let dir = staged.join(&token);
        let payload_dir = dir.join("payload");
        fs::create_dir_all(&payload_dir).map_err(|e| FsError::from_io(Some(&payload_dir), e))?;
        let now = timeutil::now_unix_secs();
        let manifest = UndoManifest {
            schema_version: CURRENT_SCHEMA_VERSION,
            token,
            scope: scope.to_owned(),
            kind: kind.to_owned(),
            course: course.to_owned(),
            target_id: target_id.to_owned(),
            label: label.to_owned(),
            created: timeutil::now_iso(),
            expires_at: now.saturating_add(DEFAULT_UNDO_TTL_SECS),
            state: "staging".to_owned(),
            ops: Vec::new(),
            changed_events: Vec::new(),
        };
        let tx = Self {
            root: root.to_path_buf(),
            dir,
            payload_dir,
            manifest,
            slot_seq: 0,
            committed: false,
        };
        tx.write_manifest()?;
        Ok(tx)
    }

    fn next_slot(&mut self, prefix: &str) -> String {
        self.slot_seq += 1;
        format!("{prefix}-{}", self.slot_seq)
    }

    fn write_manifest(&self) -> Result<(), FsError> {
        fsutil::write_json_atomic(&self.dir.join("meta.json"), &self.manifest)
    }

    /// Snapshot an existing file's bytes before mutating it in place (safe no-op if absent).
    pub fn snapshot_file(&mut self, orig_rel: &str) -> Result<(), FsError> {
        let src = fsutil::safe_join(&self.root, orig_rel)?;
        if !src.is_file() {
            return Ok(());
        }
        let bytes = fs::read(&src).map_err(|e| FsError::from_io(Some(&src), e))?;
        let slot = self.next_slot("snap");
        fsutil::write_atomic(&self.payload_dir.join(&slot), &bytes)?;
        self.manifest.ops.push(RestoreOp::RestoreSnapshot {
            slot,
            orig_rel: orig_rel.replace('\\', "/"),
        });
        self.write_manifest()
    }

    /// Move an existing file or directory out of `orig_rel` into the staging payload.
    pub fn move_path(&mut self, orig_rel: &str) -> Result<bool, FsError> {
        let src = fsutil::safe_join(&self.root, orig_rel)?;
        if fs::symlink_metadata(&src).is_err() {
            return Ok(false);
        }
        let slot = self.next_slot("move");
        let dest = self.payload_dir.join(&slot);
        // Record the op BEFORE moving so a crash right after rename still rolls back cleanly.
        self.manifest.ops.push(RestoreOp::MoveBack {
            slot,
            orig_rel: orig_rel.replace('\\', "/"),
        });
        self.write_manifest()?;
        move_with_fallback(&src, &dest)?;
        Ok(true)
    }

    pub fn add_restore_settings(&mut self, settings: Value) -> Result<(), FsError> {
        self.manifest
            .ops
            .push(RestoreOp::RestoreSettings { settings });
        self.write_manifest()
    }

    pub fn add_restore_job(&mut self, job: Value) -> Result<(), FsError> {
        self.manifest.ops.push(RestoreOp::RestoreJob { job });
        self.write_manifest()
    }

    pub fn add_changed_event(&mut self, event: Value) {
        self.manifest.changed_events.push(event);
    }

    /// Mark staging complete so the entry is eligible for Undo until expiry.
    pub fn commit(mut self) -> Result<UndoManifest, FsError> {
        self.manifest.state = "staged".to_owned();
        self.write_manifest()?;
        self.committed = true;
        Ok(self.manifest.clone())
    }
}

impl Drop for StagingTx {
    fn drop(&mut self) {
        if !self.committed {
            // Roll back any already-moved files if staging errored mid-way.
            let _ = apply_restore_ops(&self.root, &self.payload_dir, &self.manifest.ops);
            let _ = fsutil::remove_dir_all_retry(&self.dir);
        }
    }
}

fn move_with_fallback(src: &Path, dest: &Path) -> Result<(), FsError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| FsError::from_io(Some(parent), e))?;
    }
    match fsutil::rename_retry(src, dest) {
        Ok(()) => Ok(()),
        Err(FsError::Locked { path, detail }) => Err(FsError::Locked { path, detail }),
        Err(_) => {
            copy_recursive(src, dest)?;
            if src.is_dir() {
                fsutil::remove_dir_all_retry(src)
            } else {
                fsutil::remove_file_retry(src)
            }
        }
    }
}

fn copy_recursive(src: &Path, dest: &Path) -> Result<(), FsError> {
    let meta = fs::symlink_metadata(src).map_err(|e| FsError::from_io(Some(src), e))?;
    if meta.is_dir() {
        fs::create_dir_all(dest).map_err(|e| FsError::from_io(Some(dest), e))?;
        for entry in fs::read_dir(src).map_err(|e| FsError::from_io(Some(src), e))? {
            let entry = entry.map_err(|e| FsError::from_io(Some(src), e))?;
            copy_recursive(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        let bytes = fs::read(src).map_err(|e| FsError::from_io(Some(src), e))?;
        fsutil::write_atomic(dest, &bytes)
    }
}

fn apply_restore_ops(root: &Path, payload_dir: &Path, ops: &[RestoreOp]) -> Result<(), FsError> {
    for op in ops.iter().rev() {
        match op {
            RestoreOp::MoveBack { slot, orig_rel } => {
                let src = payload_dir.join(slot);
                if fs::symlink_metadata(&src).is_err() {
                    continue;
                }
                let dest = fsutil::safe_join(root, orig_rel)?;
                if fs::symlink_metadata(&dest).is_ok() {
                    if dest.is_dir() {
                        fsutil::remove_dir_all_retry(&dest)?;
                    } else {
                        fsutil::remove_file_retry(&dest)?;
                    }
                }
                move_with_fallback(&src, &dest)?;
            }
            RestoreOp::RestoreSnapshot { slot, orig_rel } => {
                let src = payload_dir.join(slot);
                if !src.is_file() {
                    continue;
                }
                let bytes = fs::read(&src).map_err(|e| FsError::from_io(Some(&src), e))?;
                let dest = fsutil::safe_join(root, orig_rel)?;
                fsutil::write_atomic(&dest, &bytes)?;
            }
            RestoreOp::RestoreSettings { .. } | RestoreOp::RestoreJob { .. } => {}
        }
    }
    Ok(())
}

/// Restore a staged delete by token. Returns the restored manifest (including
/// `RestoreSettings` / `RestoreJob` ops and `changed_events` for the caller).
pub fn restore(root: &Path, token: &str) -> Result<Option<UndoManifest>, FsError> {
    if !fsutil::valid_name(token) || !token.starts_with("u-") {
        return Err(FsError::UnsafePath);
    }
    if !staged_root(root).is_dir() {
        return Ok(None);
    }
    let dir = entry_dir(root, token)?;
    let meta_path = dir.join("meta.json");
    if !meta_path.is_file() {
        return Ok(None);
    }
    fsutil::with_path_lock(&meta_path, || {
        let Some(mut manifest) = fsutil::read_json::<UndoManifest>(&meta_path)? else {
            return Ok(None);
        };
        if manifest.state == "finalizing" {
            return Ok(None);
        }
        manifest.state = "restoring".to_owned();
        fsutil::write_json_atomic(&meta_path, &manifest)?;
        apply_restore_ops(root, &dir.join("payload"), &manifest.ops)?;
        fsutil::remove_dir_all_retry(&dir)?;
        Ok(Some(manifest))
    })
}

/// Finalize (permanently discard) a staged delete by token. Idempotent.
pub fn finalize(root: &Path, token: &str) -> Result<bool, FsError> {
    if !fsutil::valid_name(token) || !token.starts_with("u-") {
        return Err(FsError::UnsafePath);
    }
    if !staged_root(root).is_dir() {
        return Ok(false);
    }
    let dir = entry_dir(root, token)?;
    if !dir.exists() {
        return Ok(false);
    }
    let meta_path = dir.join("meta.json");
    fsutil::with_path_lock(&meta_path, || {
        if let Ok(Some(mut manifest)) = fsutil::read_json::<UndoManifest>(&meta_path) {
            manifest.state = "finalizing".to_owned();
            let _ = fsutil::write_json_atomic(&meta_path, &manifest);
        }
        fsutil::remove_dir_all_retry(&dir)?;
        Ok(true)
    })
}

/// Reconcile `.carrel-staged/` on startup or during periodic reaping.
/// - `staging` -> rolled back (process crashed mid-delete).
/// - `restoring` -> completed restoration (process crashed mid-undo).
/// - `finalizing` -> completed permanent deletion.
/// - `staged` -> finalized when `finalize_all_staged` is true (startup) or `now >= expires_at`.
pub fn reconcile(root: &Path, finalize_all_staged: bool) -> ReconcileReport {
    let mut report = ReconcileReport::default();
    let staged = staged_root(root);
    let Ok(entries) = fs::read_dir(&staged) else {
        return report;
    };
    let now = timeutil::now_unix_secs();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let meta_path = dir.join("meta.json");
        let manifest = match fsutil::read_json::<UndoManifest>(&meta_path) {
            Ok(Some(m)) => m,
            _ => {
                // Corrupt or empty staging dir with no manifest: clean up safely.
                let _ = fsutil::remove_dir_all_retry(&dir);
                report.finalized += 1;
                continue;
            }
        };
        match manifest.state.as_str() {
            "staging" => {
                tracing::warn!(
                    token = %manifest.token,
                    kind = %manifest.kind,
                    "rolling back interrupted staged delete"
                );
                if apply_restore_ops(root, &dir.join("payload"), &manifest.ops).is_ok() {
                    let _ = fsutil::remove_dir_all_retry(&dir);
                    report.rolled_back += 1;
                }
            }
            "restoring" => {
                tracing::warn!(
                    token = %manifest.token,
                    kind = %manifest.kind,
                    "completing interrupted undo restore"
                );
                if apply_restore_ops(root, &dir.join("payload"), &manifest.ops).is_ok() {
                    let _ = fsutil::remove_dir_all_retry(&dir);
                    report.restored += 1;
                }
            }
            "finalizing" => {
                if fsutil::remove_dir_all_retry(&dir).is_ok() {
                    report.finalized += 1;
                }
            }
            "staged"
                if (finalize_all_staged || now >= manifest.expires_at)
                    && fsutil::remove_dir_all_retry(&dir).is_ok() =>
            {
                report.finalized += 1;
            }
            _ => {}
        }
    }
    report
}

/// Count leftover staged delete entries under `root` (used by `carrel-rs doctor`).
pub fn count_pending(root: &Path) -> usize {
    let Ok(entries) = fs::read_dir(staged_root(root)) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_restore_and_crash_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.md");
        fs::write(&file, "original").unwrap();

        // 1. Stage + commit + restore brings file back intact.
        let mut tx = StagingTx::begin(dir.path(), "library", "record", "C", "r1", "Note").unwrap();
        assert!(tx.move_path("notes.md").unwrap());
        let manifest = tx.commit().unwrap();
        assert!(!file.exists());
        assert_eq!(count_pending(dir.path()), 1);

        let restored = restore(dir.path(), &manifest.token).unwrap().unwrap();
        assert_eq!(restored.target_id, "r1");
        assert_eq!(fs::read_to_string(&file).unwrap(), "original");
        assert_eq!(count_pending(dir.path()), 0);

        // 2. Simulate crash mid-delete ("staging" left on disk): startup rolls it back!
        let staged_entry = staged_root(dir.path()).join("u-crash-0001");
        let payload = staged_entry.join("payload");
        fs::create_dir_all(&payload).unwrap();
        fs::rename(&file, payload.join("move-1")).unwrap();
        let crash_manifest = UndoManifest {
            schema_version: CURRENT_SCHEMA_VERSION,
            token: "u-crash-0001".into(),
            scope: "library".into(),
            kind: "record".into(),
            course: "C".into(),
            target_id: "r1".into(),
            label: "Note".into(),
            created: timeutil::now_iso(),
            expires_at: timeutil::now_unix_secs() + 60,
            state: "staging".into(),
            ops: vec![RestoreOp::MoveBack {
                slot: "move-1".into(),
                orig_rel: "notes.md".into(),
            }],
            changed_events: Vec::new(),
        };
        fsutil::write_json_atomic(&staged_entry.join("meta.json"), &crash_manifest).unwrap();
        assert!(!file.exists());

        let report = reconcile(dir.path(), true);
        assert_eq!(report.rolled_back, 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), "original");
        assert_eq!(count_pending(dir.path()), 0);
    }
}
