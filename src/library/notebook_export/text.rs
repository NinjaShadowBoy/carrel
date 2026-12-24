//! Bounded file reading and Markdown formatting helpers.

use super::{MAX_FIELD_CHARS, MAX_SINGLE_TEXT_BYTES, MAX_TOTAL_BYTES, NotebookExportStats};
use crate::fsutil::{self, FsError};
use crate::materials;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::Path;

pub(super) fn check_material_rel(raw: &str) -> Result<&str, FsError> {
    if raw.is_empty() || raw.contains('\\') || raw.starts_with('/') {
        return Err(FsError::UnsafePath);
    }
    let first = raw.split('/').next().unwrap_or("");
    if first.eq_ignore_ascii_case("study") || first.starts_with('.') || materials::skip_dir(first) {
        return Err(FsError::UnsafePath);
    }
    fsutil::check_rel(raw)?;
    Ok(raw)
}

pub(super) fn is_text_extension(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let Some((_, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext,
        "md" | "txt"
            | "tex"
            | "bib"
            | "csv"
            | "tsv"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "html"
            | "css"
            | "sql"
            | "py"
            | "rs"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "js"
            | "ts"
            | "ex"
            | "exs"
            | "sh"
            | "makefile"
            | "mk"
            | "r"
            | "ocaml"
            | "ml"
            | "mli"
            | "scala"
            | "kt"
            | "vue"
    )
}

pub(super) fn append_bounded_file(out: &mut String, path: &Path, stats: &mut NotebookExportStats) {
    if out.len() >= MAX_TOTAL_BYTES {
        stats.total_cap_hit = true;
        out.push_str("_Skipped: export size cap (32 MiB) reached._");
        return;
    }
    match read_utf8_text_bounded(path) {
        Some((text, truncated, orig_len)) => {
            out.push_str(text.trim_end());
            out.push('\n');
            if truncated {
                write_truncation_notice(out, orig_len);
                stats.truncated_items += 1;
            }
        }
        None => out.push_str("_Skipped: unreadable or binary file._\n"),
    }
}

/// Read up to `MAX_SINGLE_TEXT_BYTES` from a regular file. Rejects files containing NUL bytes.
pub(super) fn read_utf8_text_bounded(path: &Path) -> Option<(String, bool, usize)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let orig_len = meta.len() as usize;
    let mut file = File::open(path).ok()?;
    let to_read = orig_len.min(MAX_SINGLE_TEXT_BYTES);
    let mut buf = vec![0u8; to_read];
    let read = file.read(&mut buf).ok()?;
    buf.truncate(read);
    if buf.contains(&0) {
        return None;
    }
    let truncated = orig_len > read;
    // Strip UTF-8 BOM if present.
    let slice = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&buf);
    let text = match std::str::from_utf8(slice) {
        Ok(s) => s.to_owned(),
        Err(err) if truncated => {
            let valid_up_to = err.valid_up_to();
            String::from_utf8_lossy(&slice[..valid_up_to]).into_owned()
        }
        Err(_) => String::from_utf8_lossy(slice).into_owned(),
    };
    Some((text, truncated, orig_len))
}

pub(super) fn write_truncation_notice(out: &mut String, orig_len: usize) {
    let _ = writeln!(
        out,
        "\n[... truncated at {}; original size: {} ...]",
        format_bytes(MAX_SINGLE_TEXT_BYTES as i64),
        format_bytes(orig_len as i64)
    );
}

pub(super) fn write_fenced_text(out: &mut String, path: &str, text: &str) {
    let ext = path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let fence = if text.contains("```") { "````" } else { "```" };
    let _ = writeln!(out, "{fence}{ext}");
    out.push_str(text);
    if !text.ends_with('\n') {
        out.push('\n');
    }
    let _ = writeln!(out, "{fence}");
}

pub(super) fn format_bilingual_text(value: &Value, primary: &str) -> String {
    match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Object(map) => {
            let mut parts: Vec<String> = Vec::new();
            let mut seen = BTreeSet::new();
            let mut push_lang = |lang: &str| {
                if let Some(s) = map.get(lang).and_then(Value::as_str).map(str::trim)
                    && !s.is_empty()
                    && seen.insert(lang.to_owned())
                {
                    parts.push(format!("{s} [{lang}]"));
                }
            };
            if !primary.is_empty() {
                push_lang(primary);
            }
            push_lang("fr");
            push_lang("en");
            for (k, v) in map {
                if !seen.contains(k)
                    && let Some(s) = v.as_str().map(str::trim)
                    && !s.is_empty()
                {
                    parts.push(format!("{s} [{k}]"));
                }
            }
            parts.join(" / ")
        }
        Value::Null => String::new(),
        other => compact_value(other, 600),
    }
}

pub(super) fn pretty_learner_answer(value: &Value) -> String {
    if value.is_null() {
        return "_(no answer)_".to_owned();
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        return if trimmed.is_empty() {
            "_(empty)_".to_owned()
        } else {
            truncate_chars(trimmed, MAX_FIELD_CHARS)
        };
    }
    let rendered = serde_json::to_string_pretty(value)
        .unwrap_or_else(|_| compact_value(value, MAX_FIELD_CHARS));
    truncate_chars(&rendered, MAX_FIELD_CHARS)
}

pub(super) fn compact_value(value: &Value, max_chars: usize) -> String {
    let raw = match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    truncate_chars(&raw, max_chars)
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected} [truncated]")
    } else {
        collected
    }
}

pub(super) fn format_bytes(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub(super) fn escape_md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}
