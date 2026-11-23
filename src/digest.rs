//! Read-only digest discovery, status and page slicing.
//!
//! `study/digest/index.json` is app-owned: this module only reads it. Restricted
//! courses never expose digest lists or PDF paths.

// Most of this domain surface is exercised through the integration contract
// test's `#[path]` shim, not by the binary target.
#![allow(dead_code)]

use crate::fsutil::{self, FsError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Digest as _;
use std::collections::BTreeMap;
use std::fmt;
use std::io::Read;
use std::path::Path;

const MAX_PDFS: usize = 200;

#[derive(Debug)]
pub enum DigestError {
    Invalid(String),
    Fs(FsError),
}

impl fmt::Display for DigestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) => write!(f, "{s}"),
            Self::Fs(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DigestError {}

impl From<FsError> for DigestError {
    fn from(e: FsError) -> Self {
        Self::Fs(e)
    }
}

impl From<std::io::Error> for DigestError {
    fn from(e: std::io::Error) -> Self {
        Self::Fs(FsError::Io(e))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Entry {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub pages: i32,
    #[serde(default)]
    pub digested: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        default,
        rename = "figures_pending",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub figures_pending: Vec<i32>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Index {
    #[serde(default)]
    pub files: BTreeMap<String, Entry>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct File {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub pages: i32,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub digest: String,
}

fn read_json(path: &Path) -> Result<Value, DigestError> {
    let bytes = std::fs::read(path)?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    Ok(serde_json::from_slice(bytes).unwrap_or(Value::Null))
}

fn json_in(root: &Path, rel: &str) -> Value {
    fsutil::safe_join(root, rel)
        .ok()
        .and_then(|p| read_json(&p).ok())
        .unwrap_or(Value::Null)
}

/// Read the app-owned index. Missing or malformed indexes behave as empty.
pub fn load(study_dir: &Path) -> Index {
    json_in(study_dir, "digest/index.json")
        .get("files")
        .and_then(Value::as_object)
        .map(|files| {
            let mut index = Index::default();
            for (path, value) in files {
                if let Ok(entry) = serde_json::from_value::<Entry>(value.clone()) {
                    index.files.insert(path.clone(), entry);
                }
            }
            index
        })
        .unwrap_or_default()
}

pub fn markdown_path(rel: &str) -> String {
    format!("digest/{}.md", rel.replace('\\', "/"))
}

fn sha256_file(path: &Path) -> Result<(String, i64), DigestError> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = sha2::Sha256::new();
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
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((hex, size))
}

fn skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "study"
            | "node_modules"
            | "target"
            | "build"
            | "dist"
            | ".git"
            | "__pycache__"
            | ".venv"
            | "venv"
            | "_build"
            | "deps"
    )
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut prev = vec![false; t.len() + 1];
    prev[0] = true;
    for pc in &p {
        let mut next = vec![false; t.len() + 1];
        if *pc == '*' {
            next[0] = prev[0];
            for i in 1..=t.len() {
                next[i] = prev[i] || next[i - 1];
            }
        } else {
            for i in 1..=t.len() {
                next[i] = prev[i - 1] && (*pc == '?' || *pc == t[i - 1]);
            }
        }
        prev = next;
    }
    prev[t.len()]
}

fn matches_glob(rel: &str, globs: &[String]) -> Result<bool, DigestError> {
    if globs.is_empty() {
        return Ok(true);
    }
    for glob in globs {
        fsutil::check_rel(glob)?;
        let g = glob.trim().replace('\\', "/");
        if g.is_empty() {
            continue;
        }
        if let Some(prefix) = g.strip_suffix("**")
            && rel.starts_with(prefix)
        {
            return Ok(true);
        }
        if wildcard_match(&g, rel) {
            return Ok(true);
        }
        if !g.contains('/')
            && rel
                .rsplit('/')
                .next()
                .is_some_and(|base| wildcard_match(&g, base))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn walk(
    root: &Path,
    rel: &str,
    globs: &[String],
    out: &mut Vec<String>,
) -> Result<(), DigestError> {
    if out.len() >= MAX_PDFS {
        return Ok(());
    }
    let dir = fsutil::safe_join(root, rel)?;
    let mut entries: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') || skip_dir(name) || !fsutil::valid_name(name) {
            continue;
        }
        entries.push(name.to_owned());
    }
    entries.sort();
    for name in entries {
        if out.len() >= MAX_PDFS {
            break;
        }
        let child = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let path = fsutil::safe_join(root, &child)?;
        if path.is_dir() {
            walk(root, &child, globs, out)?;
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            && matches_glob(&child, globs)?
        {
            out.push(child);
        }
    }
    Ok(())
}

/// Discover PDFs below a course folder, skipping `study/` and build folders.
pub fn pdfs(course_dir: &Path, globs: &[String]) -> Result<Vec<String>, DigestError> {
    let root = fsutil::safe_join(course_dir, ".")?;
    let mut out = Vec::new();
    walk(&root, "", globs, &mut out)?;
    out.sort();
    Ok(out)
}

pub fn status_for(course_dir: &Path, paths: &[String]) -> Result<Vec<File>, DigestError> {
    let study = fsutil::safe_join(course_dir, "study")?;
    let index = load(&study);
    let mut out = Vec::new();
    for rel in paths {
        fsutil::check_rel(rel)?;
        let path = fsutil::safe_join(course_dir, rel)?;
        let Ok(metadata) = path.metadata() else {
            continue;
        };
        let digest = markdown_path(rel);
        let mut row = File {
            path: rel.clone(),
            size: metadata.len() as i64,
            state: "missing".to_owned(),
            digest: digest.clone(),
            ..File::default()
        };
        if let Some(entry) = index.files.get(rel) {
            row.pages = entry.pages;
            row.state = "stale".to_owned();
            let markdown_ok = fsutil::safe_join(&study, &digest).is_ok_and(|p| p.is_file());
            if entry.size == row.size
                && markdown_ok
                && let Ok((hash, _)) = sha256_file(&path)
                && hash == entry.sha256
            {
                row.state = "ready".to_owned();
            }
        }
        out.push(row);
    }
    Ok(out)
}

pub fn status(course_dir: &Path, globs: &[String]) -> Result<Vec<File>, DigestError> {
    status_for(course_dir, &pdfs(course_dir, globs)?)
}

fn restricted_folders(library_root: &Path) -> Vec<String> {
    json_in(library_root, "carrel.json")
        .get("restricted_folders")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_ascii_lowercase)
                .collect()
        })
        .unwrap_or_default()
}

pub fn course_is_restricted(library_root: &Path, course_id: &str) -> Result<bool, DigestError> {
    if !fsutil::valid_name(course_id) {
        return Err(DigestError::Invalid("invalid course id".to_owned()));
    }
    let root = fsutil::safe_join(library_root, ".")?;
    if restricted_folders(&root)
        .iter()
        .any(|name| name == &course_id.to_ascii_lowercase())
    {
        return Ok(true);
    }
    let course = fsutil::safe_join(&root, course_id)?;
    Ok(json_in(&course, "study/course.json")
        .get("restricted")
        .and_then(Value::as_bool)
        .unwrap_or(false))
}

/// Restricted courses return an empty list and never have their PDFs read.
pub fn course_digests(
    library_root: &Path,
    course_id: &str,
    globs: &[String],
) -> Result<Vec<File>, DigestError> {
    if course_is_restricted(library_root, course_id)? {
        return Ok(Vec::new());
    }
    let course = fsutil::safe_join(library_root, course_id)?;
    status(&course, globs)
}

pub fn course_pdfs(
    library_root: &Path,
    course_id: &str,
    globs: &[String],
) -> Result<Vec<String>, DigestError> {
    if course_is_restricted(library_root, course_id)? {
        return Ok(Vec::new());
    }
    let course = fsutil::safe_join(library_root, course_id)?;
    pdfs(&course, globs)
}

fn page_numbers(markdown: &str) -> Vec<(usize, i32)> {
    let mut out = Vec::new();
    let mut pos = 0;
    for line in markdown.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r', ' ', '\t']);
        if let Some(n) = body
            .strip_prefix("## p. ")
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse::<i32>().ok())
        {
            out.push((pos, n));
        }
        pos += line.len();
    }
    out
}

/// Pages in `1..=pages` that have no `## p. N` heading.
pub fn missing(markdown: &str, pages: i32) -> Vec<i32> {
    let seen: Vec<i32> = page_numbers(markdown).into_iter().map(|(_, n)| n).collect();
    (1..=pages).filter(|n| !seen.contains(n)).collect()
}

pub fn pages(study_dir: &Path, rel: &str, from: i32, to: i32) -> String {
    if from > to {
        return String::new();
    }
    let Ok(path) = fsutil::safe_join(study_dir, &markdown_path(rel)) else {
        return String::new();
    };
    let Ok(markdown) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let headings = page_numbers(&markdown);
    let mut out = String::new();
    for (i, (start, number)) in headings.iter().enumerate() {
        if *number < from || *number > to {
            continue;
        }
        let end = headings
            .get(i + 1)
            .map_or(markdown.len(), |(next, _)| *next);
        out.push_str(markdown[*start..end].trim_end_matches('\n'));
        out.push_str("\n\n");
    }
    out.trim_end_matches('\n').to_owned()
}

/// Parse references such as `GDGE/2-BDReparties.pdf p.9-14`.
pub fn source_pages(reference: &str) -> Option<(String, i32, i32)> {
    let reference = reference.trim();
    let lower = reference.to_ascii_lowercase();
    let at = lower.find(".pdf")?;
    let file = reference[..at + 4].trim().to_owned();
    let normalized = file.replace('\\', "/");
    let segments: Vec<&str> = normalized.split('/').collect();
    if segments.contains(&"..") {
        return None;
    }
    let clean = segments
        .iter()
        .copied()
        .filter(|s| !s.is_empty() && *s != ".")
        .collect::<Vec<_>>()
        .join("/");
    let mut rest = reference[at + 4..].trim_start();
    rest = rest.strip_prefix(['p', 'P'])?;
    if let Some(after) = rest.strip_prefix('.') {
        rest = after;
    }
    rest = rest.trim_start();
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let from = rest[..digits].parse::<i32>().ok()?;
    rest = rest[digits..].trim_start();
    let to = if let Some(after) = rest.strip_prefix('-') {
        let tail = after.trim_start();
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let to = tail[..digits].parse::<i32>().ok()?;
        if !tail[digits..].trim().is_empty() {
            return None;
        }
        to
    } else {
        if !rest.is_empty() {
            return None;
        }
        from
    };
    if clean.is_empty() {
        return None;
    }
    Some((clean, from.min(to), from.max(to)))
}

pub fn parse_page_range(input: &str) -> Result<(i32, i32), DigestError> {
    let bad = || DigestError::Invalid(format!("bad page range {input:?}: want N or N-M"));
    let s = input.trim();
    let (a, b) = match s.split_once('-') {
        Some(parts) => parts,
        None => (s, ""),
    };
    let from = a.trim().parse::<i32>().map_err(|_| bad())?;
    if from < 1 {
        return Err(bad());
    }
    if b.is_empty() && !s.contains('-') {
        return Ok((from, from));
    }
    let to = b.trim().parse::<i32>().map_err(|_| bad())?;
    if to < from {
        return Err(bad());
    }
    Ok((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_helpers() {
        assert_eq!(missing("## p. 1\n## p. 3\n", 3), vec![2]);
        assert_eq!(markdown_path("a/b.pdf"), "digest/a/b.pdf.md");
        assert_eq!(parse_page_range("2-4").unwrap(), (2, 4));
        assert!(parse_page_range("0").is_err());
    }
}
