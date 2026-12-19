//! Read-only digest discovery, status and page slicing.
//!
//! `study/digest/index.json` is app-owned: this module only reads it. Restricted
//! courses never expose digest lists or PDF paths.

use crate::fsutil::{self, FsError};
use crate::pdf;
pub use crate::timeutil::now_iso;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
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

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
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

fn json_in(root: &Path, rel: &str) -> Value {
    fsutil::safe_join(root, rel)
        .ok()
        .and_then(|p| fsutil::read_json_value(&p))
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

fn skip_dir(name: &str) -> bool {
    crate::materials::skip_dir(name)
        || matches!(name.to_ascii_lowercase().as_str(), "build" | "dist")
}

fn matches_glob(rel: &str, globs: &[String]) -> Result<bool, DigestError> {
    Ok(crate::materials::matches_globs(rel, globs)?)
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
                && entry.figures_pending.is_empty()
                && markdown_ok
                && let Ok((hash, _)) = fsutil::sha256_file(&path)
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

pub fn course_is_restricted(library_root: &Path, course_id: &str) -> Result<bool, DigestError> {
    if !fsutil::valid_name(course_id) {
        return Err(DigestError::Invalid("invalid course id".to_owned()));
    }
    let root = fsutil::safe_join(library_root, ".")?;
    if fsutil::restricted_folders(&root).contains(&course_id.to_ascii_lowercase()) {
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
    let from = a.parse::<i32>().map_err(|_| bad())?;
    if from < 1 {
        return Err(bad());
    }
    if b.is_empty() && !s.contains('-') {
        return Ok((from, from));
    }
    let to = b.parse::<i32>().map_err(|_| bad())?;
    if to < from {
        return Err(bad());
    }
    Ok((from, to))
}

/// Default marker inserted on pages whose PDF text layer is empty.
pub const NO_TEXT_MARK: &str = "(no text layer)";

/// Vision additions merged into one digested PDF page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Addition {
    pub figures: Vec<String>,
    pub text: String,
}

fn strip_figure_lines(body: &str) -> String {
    let mut kept = Vec::new();
    for line in body.split('\n') {
        if line.starts_with("> Figure: ") {
            continue;
        }
        kept.push(line);
    }
    kept.join("\n")
}

fn strip_markdown_timestamp(body: &str) -> String {
    let trimmed = body.trim_end();
    if let Some(idx) = trimmed.rfind("<!-- carrel:")
        && trimmed[idx..].ends_with("-->")
    {
        return trimmed[..idx].trim_end().to_owned();
    }
    body.to_owned()
}

fn add_to_section(sec: &str, addition: &Addition) -> String {
    let (head, raw_body) = match sec.split_once('\n') {
        Some((h, b)) => (h, b),
        None => (sec, ""),
    };
    let without_ts = strip_markdown_timestamp(raw_body);
    let mut body = strip_figure_lines(&without_ts).trim().to_owned();
    let new_text = addition.text.trim();
    if !new_text.is_empty() && (body == NO_TEXT_MARK || body.is_empty()) {
        body = new_text.to_owned();
    }
    let mut out = format!("{head}\n\n{body}\n");
    for fig in &addition.figures {
        let single_line = fig.split_whitespace().collect::<Vec<_>>().join(" ");
        if !single_line.is_empty() {
            out.push_str(&format!("\n> Figure: {single_line}\n"));
        }
    }
    out.push('\n');
    out
}

/// Insert vision additions (`text` replacing `(no text layer)` and `> Figure:`
/// lines) into an existing digest markdown file without duplicating prior figures.
pub fn add_to_pages(
    course_dir: &Path,
    rel: &str,
    adds: &BTreeMap<i32, Addition>,
) -> Result<(), DigestError> {
    fsutil::check_rel(rel)?;
    let study = fsutil::safe_join(course_dir, "study")?;
    let file = fsutil::safe_join(&study, &markdown_path(rel))?;
    fsutil::with_path_lock(&file, || -> Result<(), DigestError> {
        let md = std::fs::read_to_string(&file)?;
        let locs = page_numbers(&md);
        let first = locs.first().map_or(md.len(), |(pos, _)| *pos);
        let mut out = String::with_capacity(md.len() + 256);
        out.push_str(&md[..first]);
        for (i, (start, n)) in locs.iter().enumerate() {
            let end = locs.get(i + 1).map_or(md.len(), |(next, _)| *next);
            let sec = &md[*start..end];
            if let Some(addition) = adds.get(n) {
                out.push_str(&add_to_section(sec, addition));
            } else {
                out.push_str(sec);
            }
        }
        let stamped = format!(
            "{}\n\n<!-- carrel:created={} -->\n",
            out.trim_end(),
            now_iso()
        );
        fsutil::write_atomic(&file, stamped.as_bytes())?;
        Ok(())
    })
}

/// Write extracted page text to the app-owned digest markdown.
pub fn write_local(course_dir: &Path, rel: &str, pages: &[pdf::Page]) -> Result<(), DigestError> {
    fsutil::check_rel(rel)?;
    let study = fsutil::safe_join(course_dir, "study")?;
    let out = fsutil::safe_join(&study, &markdown_path(rel))?;
    let mut sorted = pages.to_vec();
    sorted.sort_by_key(|page| page.n);
    let last = sorted.iter().map(|page| page.n).max().unwrap_or(0);
    let mut markdown = format!("# {rel}\n\n");
    for n in 1..=last.max(0) {
        let text = sorted
            .iter()
            .find(|page| page.n == n)
            .map(|page| page.text.replace("\r\n", "\n").replace('\r', "\n"))
            .unwrap_or_default();
        let text = if text.trim().is_empty() {
            "(no text layer)".to_owned()
        } else {
            text.trim_end_matches(['\n', '\r']).to_owned()
        };
        markdown.push_str(&format!("## p. {n}\n\n{text}\n\n"));
    }
    markdown.push_str(&format!("<!-- carrel:created={} -->\n", now_iso()));
    fsutil::write_atomic(&out, markdown.as_bytes())?;
    Ok(())
}

/// Record a written digest in the app-owned index, with pending figure pages.
pub fn record_pending(
    course_dir: &Path,
    rel: &str,
    model: &str,
    pending_pages: &[i32],
) -> Result<Entry, DigestError> {
    fsutil::check_rel(rel)?;
    let pdf_path = fsutil::safe_join(course_dir, rel)?;
    if !pdf_path.is_file() {
        return Err(DigestError::Invalid(format!("PDF not found: {rel}")));
    }
    let study = fsutil::safe_join(course_dir, "study")?;
    let digest_file = fsutil::safe_join(&study, &markdown_path(rel))?;
    let markdown = std::fs::read_to_string(digest_file)?;
    let count = page_numbers(&markdown).len() as i32;
    if count < 1 {
        return Err(DigestError::Invalid(
            "the digest has no page headings".to_owned(),
        ));
    }
    let missing_pages = missing(&markdown, count);
    if !missing_pages.is_empty() {
        return Err(DigestError::Invalid(format!(
            "the digest lacks pages {} of {count}",
            missing_pages
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let (sha256, size) = fsutil::sha256_file(&pdf_path)?;
    let entry = Entry {
        sha256,
        size,
        pages: count,
        digested: now_iso(),
        model: Some(model.to_owned()),
        figures_pending: pending_pages.to_vec(),
    };
    let index_path = fsutil::safe_join(&study, "digest/index.json")?;
    fsutil::with_path_lock(&index_path, || -> Result<Entry, DigestError> {
        let mut index = load(&study);
        index.files.insert(rel.to_owned(), entry.clone());
        fsutil::write_json_atomic(&index_path, &index)?;
        Ok(entry)
    })
}

/// End-to-end local preparation: extract, write markdown, then index it.
pub fn prepare_local(
    course_dir: &Path,
    rel: &str,
    engine: &dyn pdf::PdfEngine,
) -> Result<Entry, DigestError> {
    let pages = engine
        .pages(rel)
        .map_err(|error| DigestError::Invalid(error.to_string()))?;
    write_local(course_dir, rel, &pages)?;
    let pending: Vec<i32> = pages
        .iter()
        .filter(|page| page.text.trim().is_empty())
        .map(|page| page.n)
        .collect();
    record_pending(course_dir, rel, "pdf", &pending)
}

/// Restricted courses never open a PDF, even through the injected engine.
pub fn prepare_local_in_library(
    library_root: &Path,
    course_id: &str,
    rel: &str,
    engine: &dyn pdf::PdfEngine,
) -> Result<Entry, DigestError> {
    if course_is_restricted(library_root, course_id)? {
        return Err(DigestError::Invalid(
            "restricted course: digest and PDF reads are disabled".to_owned(),
        ));
    }
    let course_dir = fsutil::safe_join(library_root, course_id)?;
    prepare_local(&course_dir, rel, engine)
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

    #[test]
    fn add_to_pages_replaces_no_text_and_dedupes_figures() {
        let tmp = tempfile::tempdir().unwrap();
        let course = tmp.path().join("C");
        std::fs::create_dir_all(course.join("study")).unwrap();
        let pages = vec![
            pdf::Page {
                n: 1,
                text: "Slide one text".to_owned(),
                ..pdf::Page::default()
            },
            pdf::Page {
                n: 2,
                text: String::new(),
                ..pdf::Page::default()
            },
        ];
        write_local(&course, "slides.pdf", &pages).unwrap();

        let mut adds = BTreeMap::new();
        adds.insert(
            1,
            Addition {
                figures: vec!["State diagram\nwith two nodes".to_owned()],
                text: String::new(),
            },
        );
        adds.insert(
            2,
            Addition {
                figures: vec!["Scanned block".to_owned()],
                text: "OCR restored heading".to_owned(),
            },
        );
        add_to_pages(&course, "slides.pdf", &adds).unwrap();
        // Run a second time to verify figure lines are replaced, not duplicated.
        add_to_pages(&course, "slides.pdf", &adds).unwrap();

        let md = std::fs::read_to_string(course.join("study/digest/slides.pdf.md")).unwrap();
        assert!(
            md.contains("> Figure: State diagram with two nodes"),
            "{md}"
        );
        assert_eq!(md.matches("> Figure: State diagram").count(), 1);
        assert!(!md.contains(NO_TEXT_MARK));
        assert!(md.contains("OCR restored heading"), "{md}");
    }
}
