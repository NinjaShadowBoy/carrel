//! Safe workspace tar snapshotting and compact unified diff generation.

use super::mount::WorkspaceError;
use crate::fsutil;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use tar::{Builder, Header};

/// Directories always excluded from workspace snapshots and diffs.
pub const SNAPSHOT_EXCLUDED_DIRS: &[&str] =
    &[".git", "node_modules", "target", ".venv", "__pycache__"];

/// Default maximum uncompressed snapshot size (10 MiB).
pub const DEFAULT_MAX_SNAPSHOT_BYTES: u64 = 10 * 1024 * 1024;

/// Maximum diff summary size emitted for rubric grading prompts (64 KiB).
pub const MAX_DIFF_SUMMARY_BYTES: usize = 64 * 1024;

/// Compact diff summary between baseline and learner workspace trees.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDiff {
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub deleted: Vec<String>,
    pub summary: String,
    pub truncated: bool,
}

fn ensure_real_dir(path: &Path) -> Result<PathBuf, WorkspaceError> {
    let meta = fs::symlink_metadata(path).map_err(|source| WorkspaceError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Err(WorkspaceError::SymlinkForbidden(path.display().to_string()));
    }
    if !meta.is_dir() {
        return Err(WorkspaceError::UnsafePath(format!(
            "{} is not a directory",
            path.display()
        )));
    }
    path.canonicalize().map_err(|source| WorkspaceError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn collect_snapshot_files(
    canon_root: &Path,
    include_public_tests: bool,
    max_bytes: u64,
) -> Result<BTreeMap<String, (PathBuf, u64, bool)>, WorkspaceError> {
    fn walk(
        canon_root: &Path,
        dir: &Path,
        prefix: &str,
        include_public_tests: bool,
        total_bytes: &mut u64,
        max_bytes: u64,
        out: &mut BTreeMap<String, (PathBuf, u64, bool)>,
    ) -> Result<(), WorkspaceError> {
        let entries = fs::read_dir(dir).map_err(|source| WorkspaceError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| WorkspaceError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let ft = entry.file_type().map_err(|source| WorkspaceError::Io {
                path: path.clone(),
                source,
            })?;

            if ft.is_symlink() {
                return Err(WorkspaceError::SymlinkForbidden(rel));
            }
            fsutil::check_rel(&rel).map_err(|_| WorkspaceError::UnsafePath(rel.clone()))?;

            if ft.is_dir() {
                if SNAPSHOT_EXCLUDED_DIRS.contains(&name.as_str()) {
                    continue;
                }
                if prefix.is_empty() && name == "private" {
                    continue;
                }
                if prefix.is_empty() && name == "public_tests" && !include_public_tests {
                    continue;
                }
                let canon_dir = path.canonicalize().map_err(|source| WorkspaceError::Io {
                    path: path.clone(),
                    source,
                })?;
                if !canon_dir.starts_with(canon_root) {
                    return Err(WorkspaceError::UnsafePath(rel));
                }
                walk(
                    canon_root,
                    &canon_dir,
                    &rel,
                    include_public_tests,
                    total_bytes,
                    max_bytes,
                    out,
                )?;
            } else if ft.is_file() {
                let canon_file = path.canonicalize().map_err(|source| WorkspaceError::Io {
                    path: path.clone(),
                    source,
                })?;
                if !canon_file.starts_with(canon_root) {
                    return Err(WorkspaceError::UnsafePath(rel));
                }
                let meta =
                    fs::symlink_metadata(&canon_file).map_err(|source| WorkspaceError::Io {
                        path: canon_file.clone(),
                        source,
                    })?;
                if meta.file_type().is_symlink() {
                    return Err(WorkspaceError::SymlinkForbidden(rel));
                }
                let size = meta.len();
                *total_bytes = total_bytes.saturating_add(size);
                if *total_bytes > max_bytes {
                    return Err(WorkspaceError::SizeLimitExceeded {
                        total: *total_bytes,
                        limit: max_bytes,
                    });
                }
                #[cfg(unix)]
                let exec = {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode() & 0o111 != 0
                };
                #[cfg(not(unix))]
                let exec = false;

                out.insert(rel, (canon_file, size, exec));
            } else {
                return Err(WorkspaceError::UnsafePath(format!(
                    "unsupported file type at '{rel}'"
                )));
            }
        }
        Ok(())
    }

    let mut total_bytes = 0u64;
    let mut files = BTreeMap::new();
    walk(
        canon_root,
        canon_root,
        "",
        include_public_tests,
        &mut total_bytes,
        max_bytes,
        &mut files,
    )?;
    Ok(files)
}

/// Pack a workspace directory into a deterministic tar archive suitable for streaming
/// into a clean-room grader container. Skips `.git`, `node_modules`, `target`, `.venv`,
/// `__pycache__`, and `private/`, and rejects any symlink or escaping path.
pub fn snapshot_workspace_tar(
    workspace_dir: &Path,
    include_public_tests: bool,
    max_bytes: u64,
) -> Result<Vec<u8>, WorkspaceError> {
    let canon_root = ensure_real_dir(workspace_dir)?;
    let files = collect_snapshot_files(&canon_root, include_public_tests, max_bytes)?;

    let mut tar_bytes = Vec::new();
    {
        let mut builder = Builder::new(&mut tar_bytes);
        builder.mode(tar::HeaderMode::Deterministic);
        for (rel, (full_path, _expected_size, exec)) in files {
            let bytes = fs::read(&full_path).map_err(|source| WorkspaceError::Io {
                path: full_path,
                source,
            })?;
            let mut header = Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(if exec { 0o755 } else { 0o644 });
            header.set_mtime(0);
            header.set_uid(0);
            header.set_gid(0);
            header.set_cksum();
            builder
                .append_data(&mut header, &rel, Cursor::new(bytes))
                .map_err(|source| WorkspaceError::Io {
                    path: PathBuf::from(&rel),
                    source,
                })?;
        }
        builder.finish().map_err(|source| WorkspaceError::Io {
            path: workspace_dir.to_path_buf(),
            source,
        })?;
    }
    Ok(tar_bytes)
}

fn push_capped(buf: &mut String, text: &str, truncated: &mut bool) {
    if *truncated {
        return;
    }
    if buf.len().saturating_add(text.len()) > MAX_DIFF_SUMMARY_BYTES {
        let remaining = MAX_DIFF_SUMMARY_BYTES.saturating_sub(buf.len());
        let cut = buf_safe_prefix(text, remaining);
        buf.push_str(cut);
        if !buf.ends_with('\n') {
            buf.push('\n');
        }
        buf.push_str("... [diff truncated]\n");
        *truncated = true;
    } else {
        buf.push_str(text);
    }
}

fn buf_safe_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn is_probably_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|&b| b == 0) || std::str::from_utf8(bytes).is_err()
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let body = text.strip_suffix('\n').unwrap_or(text);
    body.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

fn format_modified_diff(rel: &str, old_text: &str, new_text: &str) -> String {
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let ctx_start = prefix.saturating_sub(2);
    let old_ctx_end = (old_end + 2).min(old_lines.len());
    let new_ctx_end = (new_end + 2).min(new_lines.len());

    let old_count = old_ctx_end - ctx_start;
    let new_count = new_ctx_end - ctx_start;
    let start_line = if old_count == 0 {
        ctx_start
    } else {
        ctx_start + 1
    };
    let new_start_line = if new_count == 0 {
        ctx_start
    } else {
        ctx_start + 1
    };

    let mut out = format!(
        "--- a/{rel}\n+++ b/{rel}\n@@ -{start_line},{old_count} +{new_start_line},{new_count} @@\n"
    );
    for line in &old_lines[ctx_start..prefix] {
        out.push(' ');
        out.push_str(line);
        out.push('\n');
    }
    for line in &old_lines[prefix..old_end] {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in &new_lines[prefix..new_end] {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    for line in &old_lines[old_end..old_ctx_end] {
        out.push(' ');
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Compare `baseline_dir` against `workspace_dir`, returning added/modified/deleted
/// relative paths and a compact unified-style diff summary ready for rubric grading.
pub fn compute_workspace_diff(
    baseline_dir: &Path,
    workspace_dir: &Path,
) -> Result<WorkspaceDiff, WorkspaceError> {
    let base_root = ensure_real_dir(baseline_dir)?;
    let work_root = ensure_real_dir(workspace_dir)?;

    let base_files = collect_snapshot_files(&base_root, true, DEFAULT_MAX_SNAPSHOT_BYTES)?;
    let work_files = collect_snapshot_files(&work_root, true, DEFAULT_MAX_SNAPSHOT_BYTES)?;

    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut deleted = Vec::new();
    let mut summary = String::new();
    let mut truncated = false;

    for (rel, (work_path, _, _)) in &work_files {
        match base_files.get(rel) {
            None => {
                added.push(rel.clone());
                let bytes = fs::read(work_path).map_err(|source| WorkspaceError::Io {
                    path: work_path.clone(),
                    source,
                })?;
                if is_probably_binary(&bytes) {
                    push_capped(
                        &mut summary,
                        &format!("Binary file {rel} added\n"),
                        &mut truncated,
                    );
                } else {
                    let text = String::from_utf8_lossy(&bytes);
                    let lines = split_lines(&text);
                    let mut block = format!(
                        "--- /dev/null\n+++ b/{rel}\n@@ -0,0 +1,{} @@\n",
                        lines.len()
                    );
                    for line in lines {
                        block.push('+');
                        block.push_str(line);
                        block.push('\n');
                    }
                    push_capped(&mut summary, &block, &mut truncated);
                }
            }
            Some((base_path, _, _)) => {
                let base_bytes = fs::read(base_path).map_err(|source| WorkspaceError::Io {
                    path: base_path.clone(),
                    source,
                })?;
                let work_bytes = fs::read(work_path).map_err(|source| WorkspaceError::Io {
                    path: work_path.clone(),
                    source,
                })?;
                if base_bytes != work_bytes {
                    modified.push(rel.clone());
                    if is_probably_binary(&base_bytes) || is_probably_binary(&work_bytes) {
                        push_capped(
                            &mut summary,
                            &format!("Binary file {rel} differs\n"),
                            &mut truncated,
                        );
                    } else {
                        let block = format_modified_diff(
                            rel,
                            &String::from_utf8_lossy(&base_bytes),
                            &String::from_utf8_lossy(&work_bytes),
                        );
                        push_capped(&mut summary, &block, &mut truncated);
                    }
                }
            }
        }
    }

    for (rel, (base_path, _, _)) in &base_files {
        if !work_files.contains_key(rel) {
            deleted.push(rel.clone());
            let bytes = fs::read(base_path).map_err(|source| WorkspaceError::Io {
                path: base_path.clone(),
                source,
            })?;
            if is_probably_binary(&bytes) {
                push_capped(
                    &mut summary,
                    &format!("Binary file {rel} deleted\n"),
                    &mut truncated,
                );
            } else {
                let text = String::from_utf8_lossy(&bytes);
                let lines = split_lines(&text);
                let mut block = format!(
                    "--- a/{rel}\n+++ /dev/null\n@@ -1,{} +0,0 @@\n",
                    lines.len()
                );
                for line in lines {
                    block.push('-');
                    block.push_str(line);
                    block.push('\n');
                }
                push_capped(&mut summary, &block, &mut truncated);
            }
        }
    }

    Ok(WorkspaceDiff {
        added,
        modified,
        deleted,
        summary,
        truncated,
    })
}
