//! Strict pure-Rust unified-diff validator and applier.
//!
//! Never shells out to `git apply` or `patch`. Rejects path traversal, absolute
//! paths, binary diffs, symlink/submodule modes, and edits targeting protected
//! directories (`public_tests/`, `hidden_tests/`, `private/`).

use super::types::{DEFAULT_PROTECTED_PREFIXES, ScenarioError};
use crate::fsutil;
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchFileOp {
    Create,
    Modify,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HunkLine {
    Context(String),
    Remove(String),
    Add(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchHunk {
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub lines: Vec<HunkLine>,
    /// True when the old file ended with `\ No newline at end of file`.
    pub old_no_newline: bool,
    /// True when the new file ended with `\ No newline at end of file`.
    pub new_no_newline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePatch {
    pub path: String,
    pub op: PatchFileOp,
    pub hunks: Vec<PatchHunk>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedPatch {
    pub files: Vec<FilePatch>,
}

fn is_forbidden_mode(line: &str) -> bool {
    let trimmed = line.trim();
    for prefix in [
        "new file mode ",
        "deleted file mode ",
        "old mode ",
        "new mode ",
    ] {
        if let Some(mode) = trimmed.strip_prefix(prefix) {
            let mode = mode.trim();
            if mode == "120000" || mode == "160000" {
                return true;
            }
        }
    }
    if let Some(rest) = trimmed.strip_prefix("index ") {
        let mut parts = rest.split_whitespace();
        let _hashes = parts.next();
        if let Some(mode) = parts.next() {
            let mode = mode.trim();
            if mode == "120000" || mode == "160000" {
                return true;
            }
        }
    }
    false
}

fn strip_header_timestamp(raw: &str) -> &str {
    raw.split('\t').next().unwrap_or(raw).trim()
}

fn strip_diff_prefix<'a>(raw: &'a str, prefix: &str) -> &'a str {
    raw.strip_prefix(prefix).unwrap_or(raw)
}

fn normalize_and_check_path(
    raw: &str,
    prefix: Option<&str>,
    protected_prefixes: &[&str],
) -> Result<String, ScenarioError> {
    let cleaned = strip_header_timestamp(raw);
    if cleaned.is_empty() {
        return Err(ScenarioError::InvalidPatch("empty patch path".to_owned()));
    }
    let unprefixed = match prefix {
        Some(p) => strip_diff_prefix(cleaned, p),
        None => cleaned,
    };
    if unprefixed.is_empty() {
        return Err(ScenarioError::InvalidPatch(format!(
            "empty patch path from '{raw}'"
        )));
    }
    if unprefixed.starts_with('/') || unprefixed.starts_with('\\') {
        return Err(ScenarioError::InvalidPatch(format!(
            "absolute path '{unprefixed}' is forbidden"
        )));
    }
    if unprefixed.contains(':') || unprefixed.chars().any(char::is_control) {
        return Err(ScenarioError::InvalidPatch(format!(
            "unsafe path '{unprefixed}'"
        )));
    }
    let posix = unprefixed.replace('\\', "/");
    let parts: Vec<&str> = posix.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return Err(ScenarioError::InvalidPatch(format!(
            "malformed or traversing path '{unprefixed}'"
        )));
    }
    fsutil::check_rel(&posix)
        .map_err(|_| ScenarioError::InvalidPatch(format!("unsafe path '{unprefixed}'")))?;

    let lower = posix.to_ascii_lowercase();
    for protected in protected_prefixes {
        let prot = protected.trim_matches('/').to_ascii_lowercase();
        if prot.is_empty() {
            continue;
        }
        if lower == prot || lower.starts_with(&format!("{prot}/")) {
            return Err(ScenarioError::ProtectedPath(posix));
        }
    }
    Ok(posix)
}

fn parse_range(spec: &str, expected_prefix: char) -> Result<(usize, usize), ScenarioError> {
    let rest = spec
        .strip_prefix(expected_prefix)
        .ok_or_else(|| ScenarioError::InvalidPatch(format!("invalid hunk range '{spec}'")))?;
    if let Some((start_s, count_s)) = rest.split_once(',') {
        let start = start_s
            .parse::<usize>()
            .map_err(|_| ScenarioError::InvalidPatch(format!("invalid hunk start '{spec}'")))?;
        let count = count_s
            .parse::<usize>()
            .map_err(|_| ScenarioError::InvalidPatch(format!("invalid hunk count '{spec}'")))?;
        Ok((start, count))
    } else {
        let start = rest
            .parse::<usize>()
            .map_err(|_| ScenarioError::InvalidPatch(format!("invalid hunk start '{spec}'")))?;
        Ok((start, 1))
    }
}

fn parse_hunk_header(line: &str) -> Result<(usize, usize, usize, usize), ScenarioError> {
    let rest = line
        .strip_prefix("@@ ")
        .ok_or_else(|| ScenarioError::InvalidPatch(format!("invalid hunk header '{line}'")))?;
    let (range_part, _) = rest
        .split_once(" @@")
        .ok_or_else(|| ScenarioError::InvalidPatch(format!("unterminated hunk header '{line}'")))?;
    let mut parts = range_part.split_whitespace();
    let old_part = parts
        .next()
        .ok_or_else(|| ScenarioError::InvalidPatch(format!("missing old range in '{line}'")))?;
    let new_part = parts
        .next()
        .ok_or_else(|| ScenarioError::InvalidPatch(format!("missing new range in '{line}'")))?;
    if parts.next().is_some() {
        return Err(ScenarioError::InvalidPatch(format!(
            "unexpected tokens in hunk header '{line}'"
        )));
    }
    let (old_start, old_count) = parse_range(old_part, '-')?;
    let (new_start, new_count) = parse_range(new_part, '+')?;
    Ok((old_start, old_count, new_start, new_count))
}

fn split_diff_git_paths(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("diff --git ")?;
    let (left, right) = rest.split_once(' ')?;
    Some((left.trim(), right.trim()))
}

/// Strictly parse and validate a unified diff without touching the filesystem.
pub fn validate_patch(
    diff: &str,
    protected_prefixes: &[&str],
) -> Result<ParsedPatch, ScenarioError> {
    if diff.trim().is_empty() {
        return Ok(ParsedPatch::default());
    }

    let lines: Vec<&str> = diff
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut idx = 0usize;
    let mut files = Vec::new();
    let mut seen_paths = HashSet::new();

    while idx < lines.len() {
        let line = lines[idx];
        if line.is_empty() {
            idx += 1;
            continue;
        }
        if line == "GIT binary patch"
            || (line.starts_with("Binary files ") && line.ends_with(" differ"))
        {
            return Err(ScenarioError::InvalidPatch(
                "binary diffs are forbidden".to_owned(),
            ));
        }
        if is_forbidden_mode(line) {
            return Err(ScenarioError::InvalidPatch(format!(
                "forbidden file mode in patch: '{line}'"
            )));
        }

        // Consume optional `diff --git` and metadata lines leading to `---`.
        if line.starts_with("diff --git ") {
            if let Some((left, right)) = split_diff_git_paths(line) {
                let _ = normalize_and_check_path(left, Some("a/"), protected_prefixes)?;
                let _ = normalize_and_check_path(right, Some("b/"), protected_prefixes)?;
            } else {
                return Err(ScenarioError::InvalidPatch(format!(
                    "malformed diff --git header '{line}'"
                )));
            }
            idx += 1;
            let mut saw_header = false;
            while idx < lines.len() {
                let meta = lines[idx];
                if meta.starts_with("--- ") {
                    saw_header = true;
                    break;
                }
                if meta.starts_with("diff --git ") {
                    break;
                }
                if meta == "GIT binary patch"
                    || (meta.starts_with("Binary files ") && meta.ends_with(" differ"))
                {
                    return Err(ScenarioError::InvalidPatch(
                        "binary diffs are forbidden".to_owned(),
                    ));
                }
                if is_forbidden_mode(meta) {
                    return Err(ScenarioError::InvalidPatch(format!(
                        "forbidden file mode in patch: '{meta}'"
                    )));
                }
                if let Some(p) = meta
                    .strip_prefix("rename from ")
                    .or_else(|| meta.strip_prefix("rename to "))
                    .or_else(|| meta.strip_prefix("copy from "))
                    .or_else(|| meta.strip_prefix("copy to "))
                {
                    let _ = normalize_and_check_path(p, None, protected_prefixes)?;
                }
                idx += 1;
            }
            if !saw_header {
                return Err(ScenarioError::InvalidPatch(
                    "diff --git entry missing ---/+++ headers".to_owned(),
                ));
            }
            continue;
        }

        if let Some(old_raw) = line.strip_prefix("--- ") {
            let old_trimmed = strip_header_timestamp(old_raw);
            let old_is_null = old_trimmed == "/dev/null";
            let old_path = if old_is_null {
                None
            } else {
                Some(normalize_and_check_path(
                    old_raw,
                    Some("a/"),
                    protected_prefixes,
                )?)
            };
            idx += 1;
            let plus_line = lines.get(idx).copied().ok_or_else(|| {
                ScenarioError::InvalidPatch("missing +++ header after ---".to_owned())
            })?;
            let new_raw = plus_line.strip_prefix("+++ ").ok_or_else(|| {
                ScenarioError::InvalidPatch(format!("expected +++ header, found '{plus_line}'"))
            })?;
            let new_trimmed = strip_header_timestamp(new_raw);
            let new_is_null = new_trimmed == "/dev/null";
            let new_path = if new_is_null {
                None
            } else {
                Some(normalize_and_check_path(
                    new_raw,
                    Some("b/"),
                    protected_prefixes,
                )?)
            };
            idx += 1;

            let (op, path) = match (old_path, new_path) {
                (None, Some(new_p)) => (PatchFileOp::Create, new_p),
                (Some(old_p), None) => (PatchFileOp::Delete, old_p),
                (Some(old_p), Some(new_p)) => {
                    if old_p != new_p {
                        return Err(ScenarioError::InvalidPatch(format!(
                            "cross-file rename/mismatch '{old_p}' -> '{new_p}' is not supported"
                        )));
                    }
                    (PatchFileOp::Modify, new_p)
                }
                (None, None) => {
                    return Err(ScenarioError::InvalidPatch(
                        "both --- and +++ cannot be /dev/null".to_owned(),
                    ));
                }
            };

            if !seen_paths.insert(path.clone()) {
                return Err(ScenarioError::InvalidPatch(format!(
                    "duplicate patch entry for '{path}'"
                )));
            }

            let mut hunks = Vec::new();
            while idx < lines.len() {
                let hline = lines[idx];
                if hline.starts_with("@@ ") {
                    let (old_start, old_count, new_start, new_count) = parse_hunk_header(hline)?;
                    idx += 1;
                    let mut hlines = Vec::new();
                    let mut seen_old = 0usize;
                    let mut seen_new = 0usize;
                    let mut old_no_newline = false;
                    let mut new_no_newline = false;
                    let mut last_kind: Option<char> = None;

                    while seen_old < old_count || seen_new < new_count {
                        let body = lines.get(idx).copied().ok_or_else(|| {
                            ScenarioError::InvalidPatch(format!(
                                "unexpected end of patch in hunk for '{path}'"
                            ))
                        })?;
                        if body.starts_with("\\ No newline at end of file") {
                            match last_kind {
                                Some(' ') => {
                                    old_no_newline = true;
                                    new_no_newline = true;
                                }
                                Some('-') => old_no_newline = true,
                                Some('+') => new_no_newline = true,
                                _ => {
                                    return Err(ScenarioError::InvalidPatch(
                                        "misplaced '\\ No newline at end of file'".to_owned(),
                                    ));
                                }
                            }
                            idx += 1;
                            continue;
                        }
                        if let Some(rest) = body.strip_prefix(' ') {
                            hlines.push(HunkLine::Context(rest.to_owned()));
                            seen_old += 1;
                            seen_new += 1;
                            last_kind = Some(' ');
                        } else if let Some(rest) = body.strip_prefix('-') {
                            hlines.push(HunkLine::Remove(rest.to_owned()));
                            seen_old += 1;
                            last_kind = Some('-');
                        } else if let Some(rest) = body.strip_prefix('+') {
                            hlines.push(HunkLine::Add(rest.to_owned()));
                            seen_new += 1;
                            last_kind = Some('+');
                        } else {
                            return Err(ScenarioError::InvalidPatch(format!(
                                "invalid hunk line in '{path}': '{body}'"
                            )));
                        }
                        idx += 1;
                    }

                    // Consume trailing `\ No newline at end of file` right after hunk counts are satisfied.
                    while let Some(next_line) = lines.get(idx).copied() {
                        if next_line.starts_with("\\ No newline at end of file") {
                            match last_kind {
                                Some(' ') => {
                                    old_no_newline = true;
                                    new_no_newline = true;
                                }
                                Some('-') => old_no_newline = true,
                                Some('+') => new_no_newline = true,
                                _ => break,
                            }
                            idx += 1;
                        } else {
                            break;
                        }
                    }

                    if seen_old != old_count || seen_new != new_count {
                        return Err(ScenarioError::InvalidPatch(format!(
                            "hunk line count mismatch in '{path}': expected (-{old_count}, +{new_count}), got (-{seen_old}, +{seen_new})"
                        )));
                    }

                    if op == PatchFileOp::Create && old_count != 0 {
                        return Err(ScenarioError::InvalidPatch(format!(
                            "create hunk for '{path}' must have old_count == 0"
                        )));
                    }
                    if op == PatchFileOp::Delete && new_count != 0 {
                        return Err(ScenarioError::InvalidPatch(format!(
                            "delete hunk for '{path}' must have new_count == 0"
                        )));
                    }

                    hunks.push(PatchHunk {
                        old_start,
                        old_count,
                        new_start,
                        new_count,
                        lines: hlines,
                        old_no_newline,
                        new_no_newline,
                    });
                } else if hline.is_empty()
                    || hline.starts_with("diff --git ")
                    || hline.starts_with("--- ")
                {
                    break;
                } else {
                    return Err(ScenarioError::InvalidPatch(format!(
                        "unexpected line after header for '{path}': '{hline}'"
                    )));
                }
            }

            if hunks.is_empty() {
                return Err(ScenarioError::InvalidPatch(format!(
                    "patch entry for '{path}' contains no hunks"
                )));
            }

            files.push(FilePatch { path, op, hunks });
            continue;
        }

        return Err(ScenarioError::InvalidPatch(format!(
            "unexpected line in patch: '{line}'"
        )));
    }

    Ok(ParsedPatch { files })
}

fn ensure_no_symlink_components(base_dir: &Path, rel: &str) -> Result<PathBuf, ScenarioError> {
    let base_meta = fs::symlink_metadata(base_dir).map_err(|source| ScenarioError::Io {
        path: base_dir.to_path_buf(),
        source,
    })?;
    if base_meta.file_type().is_symlink() {
        return Err(ScenarioError::SymlinkForbidden(
            base_dir.display().to_string(),
        ));
    }

    let mut cur = base_dir.to_path_buf();
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return Err(ScenarioError::SymlinkForbidden(rel.to_owned()));
                        }
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => {}
                    Err(err) => {
                        return Err(ScenarioError::Io {
                            path: cur,
                            source: err,
                        });
                    }
                }
            }
            _ => {
                return Err(ScenarioError::InvalidPatch(format!(
                    "unsafe path component in '{rel}'"
                )));
            }
        }
    }

    let joined = fsutil::safe_join(base_dir, rel)?;
    Ok(joined)
}

fn split_lines_preserve_trailing(text: &str) -> (Vec<String>, bool) {
    if text.is_empty() {
        return (Vec::new(), false);
    }
    let has_trailing = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    let lines = body
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
        .collect();
    (lines, has_trailing)
}

fn join_lines_preserve_trailing(lines: &[String], has_trailing: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = lines.join("\n");
    if has_trailing {
        out.push('\n');
    }
    out
}

fn apply_hunks_to_content(
    path: &str,
    original: &str,
    hunks: &[PatchHunk],
) -> Result<String, ScenarioError> {
    let (old_lines, old_trailing) = split_lines_preserve_trailing(original);
    let mut new_lines: Vec<String> = Vec::new();
    let mut cursor = 0usize;
    let mut trailing = old_trailing;

    for hunk in hunks {
        let target_start = if hunk.old_count == 0 {
            hunk.old_start
        } else {
            hunk.old_start.checked_sub(1).ok_or_else(|| {
                ScenarioError::PatchApplyFailed(format!("invalid hunk start 0 in '{path}'"))
            })?
        };
        if target_start < cursor || target_start > old_lines.len() {
            return Err(ScenarioError::PatchApplyFailed(format!(
                "hunk start {} out of bounds for '{path}' (len {})",
                hunk.old_start,
                old_lines.len()
            )));
        }
        new_lines.extend_from_slice(&old_lines[cursor..target_start]);
        cursor = target_start;

        for line in &hunk.lines {
            match line {
                HunkLine::Context(expected) => {
                    let actual = old_lines.get(cursor).ok_or_else(|| {
                        ScenarioError::PatchApplyFailed(format!(
                            "context past EOF in '{path}' at line {}",
                            cursor + 1
                        ))
                    })?;
                    if actual != expected {
                        return Err(ScenarioError::PatchApplyFailed(format!(
                            "context mismatch in '{path}' at line {}",
                            cursor + 1
                        )));
                    }
                    new_lines.push(actual.clone());
                    cursor += 1;
                }
                HunkLine::Remove(expected) => {
                    let actual = old_lines.get(cursor).ok_or_else(|| {
                        ScenarioError::PatchApplyFailed(format!(
                            "remove past EOF in '{path}' at line {}",
                            cursor + 1
                        ))
                    })?;
                    if actual != expected {
                        return Err(ScenarioError::PatchApplyFailed(format!(
                            "remove mismatch in '{path}' at line {}",
                            cursor + 1
                        )));
                    }
                    cursor += 1;
                }
                HunkLine::Add(added) => {
                    new_lines.push(added.clone());
                }
            }
        }

        if cursor == old_lines.len() || hunk.new_no_newline {
            trailing = !hunk.new_no_newline;
        }
    }

    if cursor < old_lines.len() {
        new_lines.extend_from_slice(&old_lines[cursor..]);
        trailing = old_trailing;
    }

    Ok(join_lines_preserve_trailing(&new_lines, trailing))
}

enum PlannedWrite {
    Write { path: PathBuf, content: String },
    Delete { path: PathBuf },
}

/// Validate and atomically apply a unified diff onto `base_dir` using default protected prefixes.
pub fn apply_unified_diff(base_dir: &Path, diff: &str) -> Result<Vec<String>, ScenarioError> {
    apply_unified_diff_with_protected(base_dir, diff, DEFAULT_PROTECTED_PREFIXES)
}

/// Validate and apply a unified diff onto `base_dir`, protecting `protected_prefixes`.
/// All hunks are verified in memory before any file on disk is modified.
pub fn apply_unified_diff_with_protected(
    base_dir: &Path,
    diff: &str,
    protected_prefixes: &[&str],
) -> Result<Vec<String>, ScenarioError> {
    let parsed = validate_patch(diff, protected_prefixes)?;
    let mut plan = Vec::with_capacity(parsed.files.len());
    let mut touched = Vec::with_capacity(parsed.files.len());

    for file_patch in &parsed.files {
        let target = ensure_no_symlink_components(base_dir, &file_patch.path)?;
        match file_patch.op {
            PatchFileOp::Create => {
                if target.exists() {
                    return Err(ScenarioError::PatchApplyFailed(format!(
                        "cannot create '{}': file already exists",
                        file_patch.path
                    )));
                }
                let content = apply_hunks_to_content(&file_patch.path, "", &file_patch.hunks)?;
                plan.push(PlannedWrite::Write {
                    path: target,
                    content,
                });
            }
            PatchFileOp::Modify => {
                let original = fs::read_to_string(&target).map_err(|source| ScenarioError::Io {
                    path: target.clone(),
                    source,
                })?;
                let content =
                    apply_hunks_to_content(&file_patch.path, &original, &file_patch.hunks)?;
                plan.push(PlannedWrite::Write {
                    path: target,
                    content,
                });
            }
            PatchFileOp::Delete => {
                let original = fs::read_to_string(&target).map_err(|source| ScenarioError::Io {
                    path: target.clone(),
                    source,
                })?;
                let remaining =
                    apply_hunks_to_content(&file_patch.path, &original, &file_patch.hunks)?;
                if !remaining.is_empty() {
                    return Err(ScenarioError::PatchApplyFailed(format!(
                        "delete patch for '{}' leaves unexpected content",
                        file_patch.path
                    )));
                }
                plan.push(PlannedWrite::Delete { path: target });
            }
        }
        touched.push(file_patch.path.clone());
    }

    for action in plan {
        match action {
            PlannedWrite::Write { path, content } => {
                fsutil::write_atomic(&path, content.as_bytes())?;
            }
            PlannedWrite::Delete { path } => {
                fsutil::remove_file_retry(&path)?;
            }
        }
    }

    Ok(touched)
}
