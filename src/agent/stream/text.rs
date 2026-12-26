//! Text clipping, path shortening and JSON extraction shared by the parsers.

use super::MAX_PREVIEW_BYTES;
use serde_json::Value;

pub(super) fn clip(text: &str, max: usize) -> String {
    crate::fsutil::clip_text(text, max)
}

/// Truncate `text` to at most `max_bytes` UTF-8 bytes without splitting a char.
pub fn clip_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let ellipsis = "…";
    if max_bytes < ellipsis.len() {
        let mut end = 0;
        for (idx, ch) in text.char_indices() {
            let next = idx + ch.len_utf8();
            if next > max_bytes {
                break;
            }
            end = next;
        }
        return text[..end].to_owned();
    }
    let budget = max_bytes - ellipsis.len();
    let mut end = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > budget {
            break;
        }
        end = next;
    }
    let mut out = String::with_capacity(end + ellipsis.len());
    out.push_str(&text[..end]);
    out.push_str(ellipsis);
    out
}

pub fn clip_preview(text: &str) -> String {
    clip_bytes(text.trim(), MAX_PREVIEW_BYTES)
}

pub(super) fn nonempty_preview(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| clip_bytes(trimmed, MAX_PREVIEW_BYTES))
}

pub(super) fn first_line(text: &str) -> &str {
    let trimmed = text.trim();
    match trimmed.find('\n') {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    }
}

pub(super) fn base_name(path: &str) -> &str {
    if path.is_empty() {
        return "";
    }
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub(super) fn short_path(path: &str) -> String {
    let norm = path.replace('\\', "/");
    if let Some(idx) = norm.rfind("/study/") {
        return norm[idx + "/study/".len()..].to_owned();
    }
    let parts: Vec<&str> = norm.split('/').collect();
    if parts.len() > 2 {
        parts[parts.len() - 2..].join("/")
    } else {
        norm
    }
}

pub(super) fn strip_prefixes(text: &str, prefixes: &[String]) -> String {
    let mut out = text.to_owned();
    for p in prefixes {
        if p.is_empty() {
            continue;
        }
        let slash = p.replace('\\', "/");
        for form in [p.as_str(), slash.as_str()] {
            out = out.replace(&format!("{form}\\"), "");
            out = out.replace(&format!("{form}/"), "");
        }
    }
    out
}

/// Finds a JSON object or array in a model's final message: the whole text,
/// a fenced block, or the outermost `{...}` braces. Matches Go's `ExtractJSON`.
pub fn extract_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let try_parse = |candidate: &str| -> Option<Value> {
        let s = candidate.trim();
        if s.starts_with(['{', '[']) {
            serde_json::from_str::<Value>(s).ok()
        } else {
            None
        }
    };
    if let Some(val) = try_parse(trimmed) {
        return Some(val);
    }
    if let Some(start) = trimmed.find("```") {
        let mut rest = &trimmed[start + 3..];
        if let Some(nl) = rest.find('\n') {
            rest = &rest[nl + 1..];
        }
        if let Some(end) = rest.find("```")
            && let Some(val) = try_parse(&rest[..end])
        {
            return Some(val);
        }
    }
    if let (Some(i), Some(k)) = (trimmed.find('{'), trimmed.rfind('}'))
        && k > i
    {
        return try_parse(&trimmed[i..=k]);
    }
    None
}
