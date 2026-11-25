//! Icon search, download, SVG normalization, and course-badge SVG sanitization.
//!
//! Port of Go's `internal/icons` package (`icons.go` and `course.go`):
//! - `devicon:<name>[/<variant>]` from Devicon
//! - `simple:<slug>` from Simple Icons (filled with brand color)
//! - `https://...` SVG or PNG logos
//! - `sanitize_course_svg` / `valid_course_svg` for 24x24 inline course icons

use crate::fsutil;
use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::{Duration, SystemTime};
use ureq::Agent;

/// Edge size (in px) of a normalized SVG icon.
pub const SIZE: i32 = 32;

/// Maximum byte length of a sanitized inline course icon SVG.
pub const MAX_COURSE_SVG_BYTES: usize = 8192;

const DEVICON_BASE: &str = "https://cdn.jsdelivr.net/npm/devicon@2.18.0";
const SIMPLE_BASE: &str = "https://cdn.jsdelivr.net/npm/simple-icons@16";
const MAX_BYTES: usize = 1 << 20;
const CACHE_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// One ranked search result from Devicon or Simple Icons.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IconMatch {
    pub spec: String,
    pub title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
}

pub(crate) type HttpGet<'a> = &'a dyn Fn(&str) -> Result<(Vec<u8>, String), String>;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DeviconVersions {
    #[serde(deserialize_with = "deserialize_null_default")]
    svg: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DeviconEntry {
    #[serde(deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    altnames: Vec<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    versions: DeviconVersions,
    #[serde(deserialize_with = "deserialize_null_default")]
    color: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SimpleAliases {
    #[serde(deserialize_with = "deserialize_null_default")]
    aka: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SimpleEntry {
    #[serde(deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    slug: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    hex: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    aliases: SimpleAliases,
}

fn http_get(url: &str) -> Result<(Vec<u8>, String), String> {
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", "carrel")
        .call()
        .map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    if status == 404 {
        return Err(format!("not found: {url}"));
    }
    if status != 200 {
        return Err(format!("{url}: HTTP {status}"));
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err(format!("{url} is larger than 1 MB"));
    }
    Ok((bytes, content_type))
}

fn cached_index<T: serde::de::DeserializeOwned>(
    cache_dir: &Path,
    name: &str,
    url: &str,
    get: HttpGet<'_>,
) -> Result<T, String> {
    let has_cache_dir = !cache_dir.as_os_str().is_empty();
    let path = cache_dir.join(name);
    if has_cache_dir
        && let Ok(meta) = fs::metadata(&path)
        && let Ok(modified) = meta.modified()
        && let Ok(age) = SystemTime::now().duration_since(modified)
        && age < CACHE_TTL
        && let Ok(bytes) = fs::read(&path)
        && let Ok(parsed) = serde_json::from_slice::<T>(fsutil::strip_bom(&bytes))
    {
        return Ok(parsed);
    }
    let (bytes, _) = match get(url) {
        Ok(res) => res,
        Err(err) => {
            if has_cache_dir
                && let Ok(old) = fs::read(&path)
                && let Ok(parsed) = serde_json::from_slice::<T>(fsutil::strip_bom(&old))
            {
                return Ok(parsed);
            }
            return Err(err);
        }
    };
    let parsed = serde_json::from_slice::<T>(fsutil::strip_bom(&bytes))
        .map_err(|error| format!("bad index {url}: {error}"))?;
    if has_cache_dir {
        let _ = fsutil::write_atomic(&path, &bytes);
    }
    Ok(parsed)
}

fn norm(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        for lc in ch.to_lowercase() {
            if lc.is_ascii_lowercase() || lc.is_ascii_digit() {
                out.push(lc);
            }
        }
    }
    out
}

fn rank_names<'a>(nq: &str, names: impl IntoIterator<Item = &'a str>) -> i32 {
    let mut best = 0;
    for name in names {
        let nn = norm(name);
        if nn.is_empty() {
            continue;
        }
        if nn == nq {
            return 3;
        }
        if nn.starts_with(nq) {
            best = best.max(2);
        } else if nn.contains(nq) {
            best = best.max(1);
        }
    }
    best
}

fn is_safe_name(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|&b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn contains_svg_start(bytes: &[u8]) -> bool {
    bytes.windows(4).any(|w| w.eq_ignore_ascii_case(b"<svg"))
}

/// Search Devicon and Simple Icons for `query`, returning up to 12 ranked matches.
pub fn search(cache_dir: &Path, query: &str) -> Result<Vec<IconMatch>, String> {
    search_with(cache_dir, query, &http_get)
}

pub(crate) fn search_with(
    cache_dir: &Path,
    query: &str,
    get: HttpGet<'_>,
) -> Result<Vec<IconMatch>, String> {
    let nq = norm(query);
    if nq.is_empty() {
        return Err("empty query".to_owned());
    }
    let mut out: Vec<(IconMatch, i32)> = Vec::new();
    let dev_res = cached_index::<Vec<DeviconEntry>>(
        cache_dir,
        "devicon.json",
        &format!("{DEVICON_BASE}/devicon.json"),
        get,
    );
    if let Ok(dev) = &dev_res {
        for d in dev {
            if d.versions.svg.is_empty() {
                continue;
            }
            let r = rank_names(
                &nq,
                std::iter::once(d.name.as_str()).chain(d.altnames.iter().map(String::as_str)),
            );
            if r > 0 {
                out.push((
                    IconMatch {
                        spec: format!("devicon:{}", d.name),
                        title: d.name.clone(),
                        variants: d.versions.svg.clone(),
                        color: d.color.clone(),
                    },
                    r * 10 + 1,
                ));
            }
        }
    }
    let si_res = cached_index::<Vec<SimpleEntry>>(
        cache_dir,
        "simple-icons.json",
        &format!("{SIMPLE_BASE}/data/simple-icons.json"),
        get,
    );
    if let Ok(si) = &si_res {
        for s in si {
            let r = rank_names(
                &nq,
                [s.slug.as_str(), s.title.as_str()]
                    .into_iter()
                    .chain(s.aliases.aka.iter().map(String::as_str)),
            );
            if r > 0 {
                out.push((
                    IconMatch {
                        spec: format!("simple:{}", s.slug),
                        title: s.title.clone(),
                        variants: Vec::new(),
                        color: format!("#{}", s.hex),
                    },
                    r * 10,
                ));
            }
        }
    }
    if let (Err(derr), Err(serr)) = (&dev_res, &si_res) {
        return Err(format!("cannot load icon indexes: {derr}; {serr}"));
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out.truncate(12);
    Ok(out.into_iter().map(|(m, _)| m).collect())
}

/// Download `spec` (`devicon:...`, `simple:...`, or `https://...`), normalize SVG
/// logos to `SIZE x SIZE`, write `out_path` atomically, and return a summary line.
pub fn fetch(cache_dir: &Path, spec: &str, out_path: &Path) -> Result<String, String> {
    fetch_with(cache_dir, spec, out_path, &http_get)
}

pub(crate) fn fetch_with(
    cache_dir: &Path,
    spec: &str,
    out_path: &Path,
    get: HttpGet<'_>,
) -> Result<String, String> {
    let ext = out_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    if ext != ".svg" && ext != ".png" {
        return Err("the output file must end in .svg or .png".to_owned());
    }
    let data: Vec<u8>;
    let what: String;
    if let Some(rest) = spec.strip_prefix("devicon:") {
        let (name_raw, variant) = rest.split_once('/').unwrap_or((rest, ""));
        let name = name_raw.to_ascii_lowercase();
        if !is_safe_name(&name) || (!variant.is_empty() && !is_safe_name(variant)) {
            return Err(format!("bad devicon name {spec:?}"));
        }
        let mut variants: Vec<String> = if variant.is_empty() {
            [
                "original",
                "plain",
                "line",
                "original-wordmark",
                "plain-wordmark",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        } else {
            vec![variant.to_owned()]
        };
        if variant.is_empty()
            && let Ok(dev) = cached_index::<Vec<DeviconEntry>>(
                cache_dir,
                "devicon.json",
                &format!("{DEVICON_BASE}/devicon.json"),
                get,
            )
        {
            for d in dev {
                if d.name == name && !d.versions.svg.is_empty() {
                    variants = d.versions.svg;
                }
            }
        }
        let mut fetched = None;
        let mut last_err = String::new();
        let mut chosen_variant = String::new();
        for v in &variants {
            let url = format!("{DEVICON_BASE}/icons/{name}/{name}-{v}.svg");
            match get(&url) {
                Ok((bytes, _)) => {
                    fetched = Some(bytes);
                    chosen_variant = v.clone();
                    break;
                }
                Err(err) => last_err = err,
            }
        }
        let Some(bytes) = fetched else {
            return Err(format!(
                "devicon {name:?}: {last_err} (try `carrel icon search {name}`)"
            ));
        };
        data = bytes;
        what = format!("Devicon {name} ({chosen_variant})");
    } else if let Some(rest) = spec.strip_prefix("simple:") {
        let slug = rest.to_ascii_lowercase();
        if !is_safe_name(&slug) {
            return Err(format!("bad Simple Icons slug {spec:?}"));
        }
        let url = format!("{SIMPLE_BASE}/icons/{slug}.svg");
        let (bytes, _) = get(&url).map_err(|err| {
            format!("simple icon {slug:?}: {err} (try `carrel icon search {slug}`)")
        })?;
        let mut color = String::new();
        if let Ok(si) = cached_index::<Vec<SimpleEntry>>(
            cache_dir,
            "simple-icons.json",
            &format!("{SIMPLE_BASE}/data/simple-icons.json"),
            get,
        ) {
            for s in si {
                if s.slug == slug {
                    color = format!("#{}", s.hex);
                }
            }
        }
        data = fill(&bytes, &color);
        what = format!("Simple Icons {slug}");
    } else if spec.starts_with("https://") {
        let (bytes, ctype) = get(spec)?;
        if is_png(&bytes) {
            if ext != ".png" {
                return Err("this URL is a PNG: write it to a .png file".to_owned());
            }
            fsutil::write_atomic(out_path, &bytes).map_err(|e| e.to_string())?;
            let base = out_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Ok(format!(
                "wrote {} (PNG from {spec}); scale it in PlantUML, e.g. img:{base}{{scale=0.25}}",
                out_path.display()
            ));
        }
        let head = &bytes[..bytes.len().min(2048)];
        if !ctype.to_ascii_lowercase().contains("svg") && !contains_svg_start(head) {
            return Err(format!("{spec} is neither SVG nor PNG ({ctype})"));
        }
        data = bytes;
        what = spec.to_owned();
    } else {
        return Err("spec must be devicon:<name>, simple:<slug> or an https:// URL".to_owned());
    }

    if ext != ".svg" {
        return Err("this icon is an SVG: write it to a .svg file".to_owned());
    }
    let svg = normalize(&data)?;
    fsutil::write_atomic(out_path, &svg).map_err(|e| e.to_string())?;
    Ok(format!(
        "wrote {} ({what}, {SIZE}x{SIZE} px)",
        out_path.display()
    ))
}

#[inline]
pub(crate) fn is_svg_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

pub(crate) fn find_svg_open_tag(s: &str) -> Option<(usize, usize)> {
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<svg") {
        let start = pos + rel;
        let next = bytes.get(start + 4).copied();
        if !next.is_some_and(|b| is_svg_ws(b) || b == b'>' || b == b'/') {
            pos = start + 4;
            continue;
        }
        let mut i = start + 4;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            match quote {
                Some(q) if bytes[i] == q => quote = None,
                None if bytes[i] == b'"' || bytes[i] == b'\'' => quote = Some(bytes[i]),
                None if bytes[i] == b'>' => return Some((start, i + 1)),
                _ => {}
            }
            i += 1;
        }
        return None;
    }
    None
}

/// Returns `(full_start, full_end, val_start, val_end)` for every `\s<name>\s*=\s*("..."|'...')`
/// outside quoted attribute values inside an opening tag.
pub(crate) fn find_attr_spans(tag: &str, name: &str) -> Vec<(usize, usize, usize, usize)> {
    let mut spans = Vec::new();
    let bytes = tag.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if let Some(q) = quote {
            if bytes[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            quote = Some(bytes[i]);
            i += 1;
            continue;
        }
        if is_svg_ws(bytes[i]) {
            let attr_start = i + 1;
            if tag[attr_start..].len() >= name.len()
                && tag[attr_start..attr_start + name.len()].eq_ignore_ascii_case(name)
            {
                let mut k = attr_start + name.len();
                while k < bytes.len() && is_svg_ws(bytes[k]) {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'=' {
                    k += 1;
                    while k < bytes.len() && is_svg_ws(bytes[k]) {
                        k += 1;
                    }
                    if k < bytes.len() && (bytes[k] == b'"' || bytes[k] == b'\'') {
                        let q = bytes[k];
                        let val_start = k + 1;
                        let mut val_end = val_start;
                        while val_end < bytes.len() && bytes[val_end] != q {
                            val_end += 1;
                        }
                        if val_end < bytes.len() {
                            spans.push((i, val_end + 1, val_start, val_end));
                            i = val_end + 1;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    spans
}

pub(crate) fn remove_attr(tag: &str, name: &str) -> String {
    let spans = find_attr_spans(tag, name);
    if spans.is_empty() {
        return tag.to_owned();
    }
    let mut out = String::with_capacity(tag.len());
    let mut last = 0;
    for (start, end, _, _) in spans {
        out.push_str(&tag[last..start]);
        last = end;
    }
    out.push_str(&tag[last..]);
    out
}

fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    find_attr_spans(tag, name)
        .into_iter()
        .next()
        .map(|(_, _, val_start, val_end)| &tag[val_start..val_end])
}

fn has_event_handler_attr(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_svg_ws(bytes[i]) || bytes[i] == b'/' {
            let j = i + 1;
            if j + 2 < bytes.len()
                && bytes[j].eq_ignore_ascii_case(&b'o')
                && bytes[j + 1].eq_ignore_ascii_case(&b'n')
                && bytes[j + 2].is_ascii_alphabetic()
            {
                let mut k = j + 3;
                while k < bytes.len() && bytes[k].is_ascii_alphabetic() {
                    k += 1;
                }
                while k < bytes.len() && is_svg_ws(bytes[k]) {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'=' {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn has_unsafe_attr_url(s: &str, reject_data: bool) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_svg_ws(bytes[i]) || bytes[i] == b'/' {
            let rest = &s[i + 1..];
            let attr_len = if rest.len() >= 10 && rest[..10].eq_ignore_ascii_case("xlink:href") {
                10
            } else if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("href") {
                4
            } else if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("src") {
                3
            } else {
                0
            };
            if attr_len > 0 {
                let mut k = i + 1 + attr_len;
                while k < bytes.len() && is_svg_ws(bytes[k]) {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'=' {
                    k += 1;
                    while k < bytes.len() && is_svg_ws(bytes[k]) {
                        k += 1;
                    }
                    if k < bytes.len() && (bytes[k] == b'"' || bytes[k] == b'\'') {
                        k += 1;
                        while k < bytes.len() && is_svg_ws(bytes[k]) {
                            k += 1;
                        }
                    }
                    let val = &s[k..];
                    if starts_with_ci(val, "http://")
                        || starts_with_ci(val, "https://")
                        || val.starts_with("//")
                        || (reject_data && starts_with_ci(val, "data:"))
                    {
                        return true;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

fn has_unsafe_css_url(s: &str, reject_data: bool) -> bool {
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("url") {
        let start = pos + rel;
        let prev_ok =
            start == 0 || (!bytes[start - 1].is_ascii_alphanumeric() && bytes[start - 1] != b'_');
        if prev_ok {
            let mut k = start + 3;
            while k < bytes.len() && is_svg_ws(bytes[k]) {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'(' {
                k += 1;
                while k < bytes.len() && is_svg_ws(bytes[k]) {
                    k += 1;
                }
                if k < bytes.len() && (bytes[k] == b'"' || bytes[k] == b'\'') {
                    k += 1;
                    while k < bytes.len() && is_svg_ws(bytes[k]) {
                        k += 1;
                    }
                }
                let val = &lower[k..];
                if val.starts_with("http://")
                    || val.starts_with("https://")
                    || val.starts_with("//")
                    || (reject_data && val.starts_with("data:"))
                {
                    return true;
                }
            }
        }
        pos = start + 3;
    }
    false
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

pub(crate) fn has_unsafe_svg(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("<script")
        || lower.contains("<foreignobject")
        || lower.contains("javascript:")
        || lower.contains("<!entity")
        || has_event_handler_attr(s)
        || has_unsafe_attr_url(s, false)
        || has_unsafe_css_url(s, false)
}

fn parse_view_box(vb: &str) -> Result<(f64, f64, f64, f64), String> {
    let parts: Vec<&str> = vb
        .split([' ', ',', '\t', '\n', '\r'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 4 {
        return Err(format!("bad viewBox {vb:?}"));
    }
    let mut vals = [0.0f64; 4];
    for (slot, part) in vals.iter_mut().zip(parts) {
        let parsed = part
            .parse::<f64>()
            .map_err(|_| format!("bad viewBox {vb:?}"))?;
        if !parsed.is_finite() {
            return Err(format!("bad viewBox {vb:?}"));
        }
        *slot = parsed;
    }
    Ok((vals[0], vals[1], vals[2], vals[3]))
}

fn num_prefix(s: &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    let val = s[..end].parse::<f64>().ok()?;
    val.is_finite().then_some(val)
}

fn format_num(f: f64) -> String {
    let formatted = format!("{f:.4}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" || trimmed == "-" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Validate an SVG and redraw it inside a `SIZE x SIZE` viewBox, centered while
/// preserving its aspect ratio.
pub fn normalize(raw: &[u8]) -> Result<Vec<u8>, String> {
    let text = String::from_utf8_lossy(raw);
    if has_unsafe_svg(&text) {
        return Err(
            "the SVG contains scripts, event handlers or entities; pick another source".to_owned(),
        );
    }
    let (loc_start, loc_end) =
        find_svg_open_tag(&text).ok_or_else(|| "not an SVG file".to_owned())?;
    let lower = text.to_ascii_lowercase();
    let end = lower
        .rfind("</svg>")
        .filter(|&pos| pos >= loc_end)
        .ok_or_else(|| "not an SVG file (no closing tag)".to_owned())?;

    let root_slice = &text[loc_start..loc_end];
    let (min_x, min_y, w, h) = if let Some(vb) = attr_value(root_slice, "viewBox") {
        parse_view_box(vb)?
    } else {
        let w_opt = attr_value(root_slice, "width").and_then(num_prefix);
        let h_opt = attr_value(root_slice, "height").and_then(num_prefix);
        match (w_opt, h_opt) {
            (Some(w), Some(h)) => (0.0, 0.0, w, h),
            _ => {
                return Err(
                    "the SVG has neither a viewBox nor a numeric width and height".to_owned(),
                );
            }
        }
    };
    if w <= 0.0 || h <= 0.0 {
        return Err("the SVG has an empty size".to_owned());
    }

    let size_f = f64::from(SIZE);
    let scale = size_f / w.max(h);
    let dx = (size_f - w * scale) / 2.0 - min_x * scale;
    let dy = (size_f - h * scale) / 2.0 - min_y * scale;

    let mut root = remove_attr(root_slice, "width");
    root = remove_attr(&root, "height");
    root = remove_attr(&root, "viewBox");
    if root.len() >= 4 {
        root.replace_range(
            ..4,
            &format!(r#"<svg width="{SIZE}" height="{SIZE}" viewBox="0 0 {SIZE} {SIZE}""#),
        );
    }

    let mut out = String::with_capacity(text.len() + 96);
    out.push_str(&text[..loc_start]);
    out.push_str(&root);
    out.push_str(&format!(
        r#"<g transform="translate({} {}) scale({})">"#,
        format_num(dx),
        format_num(dy),
        format_num(scale)
    ));
    out.push_str(&text[loc_end..end]);
    out.push_str("</g>");
    out.push_str(&text[end..]);
    Ok(out.into_bytes())
}

fn fill(bytes: &[u8], color: &str) -> Vec<u8> {
    if color.is_empty() {
        return bytes.to_vec();
    }
    let text = String::from_utf8_lossy(bytes);
    let Some((loc_start, loc_end)) = find_svg_open_tag(&text) else {
        return bytes.to_vec();
    };
    let root_slice = &text[loc_start..loc_end];
    if !find_attr_spans(root_slice, "fill").is_empty() {
        return bytes.to_vec();
    }
    let mut root = root_slice.to_owned();
    if root.len() >= 4 {
        root.replace_range(..4, &format!(r#"<svg fill="{color}""#));
    }
    let mut out = String::with_capacity(text.len() + color.len() + 10);
    out.push_str(&text[..loc_start]);
    out.push_str(&root);
    out.push_str(&text[loc_end..]);
    out.into_bytes()
}

// ---------------------------------------------------------------------------
// Course badge icon sanitization (port of internal/icons/course.go)
// ---------------------------------------------------------------------------

fn extract_course_svg_block(raw: &str) -> Result<&str, String> {
    let Some((open_start, open_end)) = find_svg_open_tag(raw) else {
        return Err("no <svg> element found".to_owned());
    };
    if raw[..open_end].trim_end().ends_with("/>") {
        return Err("missing closing </svg> tag".to_owned());
    }
    let lower = raw.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut depth = 1usize;
    let mut i = open_end;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if lower[i..].starts_with("</svg") {
                let mut k = i + 5;
                while k < bytes.len() && is_svg_ws(bytes[k]) {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'>' {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(&raw[open_start..=k]);
                    }
                    i = k + 1;
                    continue;
                }
            } else if lower[i..].starts_with("<svg")
                && bytes
                    .get(i + 4)
                    .copied()
                    .is_some_and(|b| is_svg_ws(b) || b == b'>' || b == b'/')
            {
                let mut k = i + 4;
                let mut quote: Option<u8> = None;
                while k < bytes.len() {
                    match quote {
                        Some(q) if bytes[k] == q => quote = None,
                        None if bytes[k] == b'"' || bytes[k] == b'\'' => quote = Some(bytes[k]),
                        None if bytes[k] == b'>' => break,
                        _ => {}
                    }
                    k += 1;
                }
                if k < bytes.len() {
                    if !raw[i..k].trim_end().ends_with('/') {
                        depth += 1;
                    }
                    i = k + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    Err("missing closing </svg> tag".to_owned())
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn strip_tag_block_ci(input: &str, tag: &str) -> String {
    let mut out = input.to_owned();
    let open_needle = format!("<{}", tag.to_ascii_lowercase());
    let close_needle = format!("</{}", tag.to_ascii_lowercase());
    let mut search_from = 0usize;
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(rel) = lower[search_from..].find(&open_needle) else {
            break;
        };
        let start = search_from + rel;
        let after = lower.as_bytes().get(start + open_needle.len()).copied();
        if !after.is_some_and(|b| is_svg_ws(b) || b == b'>' || b == b'/') {
            search_from = start + open_needle.len();
            continue;
        }
        let mut i = start + open_needle.len();
        let mut quote: Option<u8> = None;
        let bytes = out.as_bytes();
        while i < bytes.len() {
            match quote {
                Some(q) if bytes[i] == q => quote = None,
                None if bytes[i] == b'"' || bytes[i] == b'\'' => quote = Some(bytes[i]),
                None if bytes[i] == b'>' => break,
                _ => {}
            }
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if out[start..i].trim_end().ends_with('/') {
            out.replace_range(start..=i, "");
            continue;
        }
        let mut scan = i + 1;
        let mut closed_end = None;
        let lower_after = out.to_ascii_lowercase();
        while let Some(crel) = lower_after[scan..].find(&close_needle) {
            let cstart = scan + crel;
            let mut k = cstart + close_needle.len();
            while k < lower_after.len() && is_svg_ws(lower_after.as_bytes()[k]) {
                k += 1;
            }
            if k < lower_after.len() && lower_after.as_bytes()[k] == b'>' {
                closed_end = Some(k + 1);
                break;
            }
            scan = cstart + close_needle.len();
        }
        if let Some(end) = closed_end {
            out.replace_range(start..end, "");
        } else {
            search_from = i + 1;
        }
    }
    out
}

fn contains_tag_word_ci(lower: &str, needle: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(needle) {
        let end = pos + rel + needle.len();
        let next = bytes.get(end).copied();
        if next.is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'_') {
            return true;
        }
        pos = end;
    }
    false
}

fn has_course_unsafe(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("<script")
        || lower.contains("<foreignobject")
        || lower.contains("<image")
        || lower.contains("<iframe")
        || lower.contains("<object")
        || lower.contains("<embed")
        || contains_tag_word_ci(&lower, "<use")
        || lower.contains("javascript:")
        || lower.contains("<!entity")
        || has_event_handler_attr(s)
        || has_unsafe_attr_url(s, true)
        || has_unsafe_css_url(s, true)
}

fn has_course_primitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [
        "<path",
        "<circle",
        "<rect",
        "<line",
        "<polyline",
        "<polygon",
        "<ellipse",
    ]
    .iter()
    .any(|tag| contains_tag_word_ci(&lower, tag))
}

fn replace_bw_color_attr(s: &str, attr_name: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(attr_name) {
        let i = pos + rel;
        let prev_ok = i == 0
            || (!bytes[i - 1].is_ascii_alphanumeric()
                && bytes[i - 1] != b'_'
                && bytes[i - 1] != b'-');
        if !prev_ok {
            pos = i + attr_name.len();
            continue;
        }
        let mut k = i + attr_name.len();
        while k < bytes.len() && is_svg_ws(bytes[k]) {
            k += 1;
        }
        if k >= bytes.len() || bytes[k] != b'=' {
            pos = i + attr_name.len();
            continue;
        }
        k += 1;
        while k < bytes.len() && is_svg_ws(bytes[k]) {
            k += 1;
        }
        if k >= bytes.len() || (bytes[k] != b'"' && bytes[k] != b'\'') {
            pos = k;
            continue;
        }
        let q = bytes[k];
        let val_start = k + 1;
        let mut val_end = val_start;
        while val_end < bytes.len() && bytes[val_end] != q {
            val_end += 1;
        }
        if val_end >= bytes.len() {
            break;
        }
        let val = &lower[val_start..val_end];
        if matches!(
            val,
            "#000000" | "#000" | "#ffffff" | "#fff" | "black" | "white"
        ) {
            out.push_str(&s[last..i]);
            out.push_str(&format!(r#"{attr_name}="currentColor""#));
            last = val_end + 1;
            pos = last;
        } else {
            pos = val_end + 1;
        }
    }
    out.push_str(&s[last..]);
    out
}

/// Extract, validate, and normalize an SVG intended as a 24x24 course badge icon
/// inheriting `currentColor`.
pub fn sanitize_course_svg(raw: &str) -> Result<String, String> {
    let block = extract_course_svg_block(raw)?;
    let mut m = strip_comments(block);
    for tag in ["title", "desc", "metadata", "style"] {
        m = strip_tag_block_ci(&m, tag);
    }
    m = m.trim().to_owned();
    if m.len() > MAX_COURSE_SVG_BYTES {
        return Err(format!(
            "SVG is too large ({} bytes, max {MAX_COURSE_SVG_BYTES})",
            m.len()
        ));
    }
    if has_course_unsafe(&m) {
        return Err("SVG contains disallowed elements or attributes".to_owned());
    }
    if !has_course_primitive(&m) {
        return Err("SVG contains no drawing shapes".to_owned());
    }
    let (loc_start, loc_end) =
        find_svg_open_tag(&m).ok_or_else(|| "malformed <svg> tag".to_owned())?;
    let end = m
        .to_ascii_lowercase()
        .rfind("</svg>")
        .filter(|&pos| pos >= loc_end)
        .ok_or_else(|| "missing closing </svg> tag".to_owned())?;

    let root_slice = &m[loc_start..loc_end];
    let inner_raw = m[loc_end..end].trim();

    let (min_x, min_y, w, h) = if let Some(vb) = attr_value(root_slice, "viewBox") {
        parse_view_box(vb)?
    } else {
        let w_opt = attr_value(root_slice, "width").and_then(num_prefix);
        let h_opt = attr_value(root_slice, "height").and_then(num_prefix);
        match (w_opt, h_opt) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => (0.0, 0.0, w, h),
            _ => (0.0, 0.0, 24.0, 24.0),
        }
    };
    if w <= 0.0 || h <= 0.0 {
        return Err("SVG has an empty viewBox".to_owned());
    }

    let mut root = remove_attr(root_slice, "width");
    root = remove_attr(&root, "height");
    root = remove_attr(&root, "viewBox");
    root = remove_attr(&root, "class");
    root = remove_attr(&root, "style");
    root = replace_bw_color_attr(&root, "stroke");
    root = replace_bw_color_attr(&root, "fill");
    if find_attr_spans(&root, "xmlns").is_empty() && root.len() >= 4 {
        root.replace_range(..4, r#"<svg xmlns="http://www.w3.org/2000/svg""#);
    }
    if root.len() >= 4 {
        root.replace_range(..4, r#"<svg viewBox="0 0 24 24""#);
    }

    let mut inner = replace_bw_color_attr(inner_raw, "stroke");
    inner = replace_bw_color_attr(&inner, "fill");

    let mut out = String::with_capacity(root.len() + inner.len() + 64);
    out.push_str(&root);
    if min_x != 0.0
        || min_y != 0.0
        || (w - 24.0).abs() > f64::EPSILON
        || (h - 24.0).abs() > f64::EPSILON
    {
        let scale = 24.0 / w.max(h);
        let dx = (24.0 - w * scale) / 2.0 - min_x * scale;
        let dy = (24.0 - h * scale) / 2.0 - min_y * scale;
        out.push_str(&format!(
            r#"<g transform="translate({} {}) scale({})">"#,
            format_num(dx),
            format_num(dy),
            format_num(scale)
        ));
        out.push_str(&inner);
        out.push_str("</g>");
    } else {
        out.push_str(&inner);
    }
    out.push_str("</svg>");

    if out.len() > MAX_COURSE_SVG_BYTES {
        return Err(format!(
            "SVG is too large ({} bytes, max {MAX_COURSE_SVG_BYTES})",
            out.len()
        ));
    }
    Ok(out)
}

/// Report whether `svg` is a safe, valid inline course icon SVG.
pub fn valid_course_svg(svg: &str) -> bool {
    if svg.is_empty() || svg.len() > MAX_COURSE_SVG_BYTES {
        return false;
    }
    let trimmed = svg.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("<svg")
        && lower.ends_with("</svg>")
        && !has_course_unsafe(trimmed)
        && has_course_primitive(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rescales_and_centers() {
        let out = normalize(
            br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="128px" height="64" viewBox="0 0 128 64"><path d="M0 0"/></svg>"#,
        )
        .unwrap();
        let s = String::from_utf8(out).unwrap();
        assert_eq!(
            s,
            r#"<?xml version="1.0"?><svg width="32" height="32" viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><g transform="translate(0 8) scale(0.25)"><path d="M0 0"/></g></svg>"#
        );

        let from_size =
            String::from_utf8(normalize(br#"<svg width="48" height="24"><rect/></svg>"#).unwrap())
                .unwrap();
        assert!(from_size.contains("translate(0 8) scale(0.6667)"));

        let offset =
            String::from_utf8(normalize(br#"<svg viewBox="-10 -10 20 20"><rect/></svg>"#).unwrap())
                .unwrap();
        assert!(offset.contains("translate(16 16) scale(1.6)"));

        for bad in [
            r#"<svg viewBox="0 0 1 1"><script>alert(1)</script></svg>"#,
            r#"<svg viewBox="0 0 1 1" onload="x()"></svg>"#,
            r#"<svg viewBox="0 0 1 1"><a href="javascript:x()"/></svg>"#,
            r#"<svg viewBox="0 0 1 1"><image href="https://evil.example/x.png"/></svg>"#,
            r#"<svg><rect/></svg>"#,
            r#"<html>not svg</html>"#,
        ] {
            assert!(normalize(bad.as_bytes()).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn fill_applies_only_when_absent() {
        let filled = String::from_utf8(fill(
            br#"<svg viewBox="0 0 24 24"><path/></svg>"#,
            "#231F20",
        ))
        .unwrap();
        assert_eq!(
            filled,
            r##"<svg fill="#231F20" viewBox="0 0 24 24"><path/></svg>"##
        );

        let keep = br#"<svg fill="red" viewBox="0 0 24 24"/>"#;
        assert_eq!(fill(keep, "#000"), keep);
    }

    #[test]
    fn sanitize_course_svg_valid_and_fenced() {
        let raw = "Here is an icon:\n```svg\n<svg width=\"48\" height=\"48\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"#000000\" stroke-width=\"2\"><circle cx=\"12\" cy=\"12\" r=\"9\"/></svg>\n```\nEnjoy!";
        let got = sanitize_course_svg(raw).unwrap();
        assert!(got.contains(r#"viewBox="0 0 24 24""#));
        assert!(got.contains(r#"xmlns="http://www.w3.org/2000/svg""#));
        assert!(got.contains(r#"stroke="currentColor""#));
        assert!(!got.contains(" width="));
        assert!(!got.contains(" height="));
        assert!(!got.contains("Here is an icon"));
        assert!(valid_course_svg(&got));

        let scaled = sanitize_course_svg(
            r#"<svg viewBox="0 0 48 48"><path d="M4 4h40v40H4z" fill="black"/></svg>"#,
        )
        .unwrap();
        assert!(scaled.contains("scale(0.5)"));
        assert!(scaled.contains(r#"fill="currentColor""#));
        assert!(valid_course_svg(&scaled));
    }

    #[test]
    fn sanitize_course_svg_rejects_unsafe_and_malformed() {
        let bad_cases = [
            "no svg here",
            r#"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="5"/>"#,
            r#"<svg viewBox="0 0 24 24"></svg>"#,
            r#"<svg viewBox="0 0 24 24"><script>alert(1)</script><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><foreignObject width="10" height="10"/><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24" onload="x()"><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24" onclick="x()"><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><a href="javascript:alert(1)"><circle cx="12" cy="12" r="5"/></a></svg>"#,
            r#"<svg viewBox="0 0 24 24"><a href="https://evil.example/x"><circle cx="12" cy="12" r="5"/></a></svg>"#,
            r#"<svg viewBox="0 0 24 24"><path xlink:href="https://evil.example/x" d="M0 0"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><path src="https://evil.example/x" d="M0 0"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><image href="https://evil.example/x.png"/></svg>"#,
        ];
        for bad in bad_cases {
            assert!(
                sanitize_course_svg(bad).is_err(),
                "expected rejection for {bad}"
            );
        }
        assert!(!valid_course_svg(
            r#"<svg viewBox="0 0 24 24"><script>x</script><circle cx="1" cy="1" r="1"/></svg>"#
        ));
    }

    #[test]
    fn search_and_fetch_work_from_cache_and_mock() {
        let cache = tempfile::tempdir().unwrap();
        let devicon_json = br##"[{"name":"rust","altnames":["rustlang"],"versions":{"svg":["original","plain"]},"color":"#000000"}]"##;
        let simple_json =
            br#"[{"title":"Rust","slug":"rust","hex":"000000","aliases":{"aka":["rust-lang"]}}]"#;
        fsutil::write_atomic(&cache.path().join("devicon.json"), devicon_json).unwrap();
        fsutil::write_atomic(&cache.path().join("simple-icons.json"), simple_json).unwrap();

        let hits = search(cache.path(), "rust").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].spec, "devicon:rust");
        assert_eq!(hits[1].spec, "simple:rust");
        assert_eq!(hits[1].color, "#000000");

        let out_dir = tempfile::tempdir().unwrap();
        let out_svg = out_dir.path().join("rust.svg");
        let desc = fetch_with(cache.path(), "simple:rust", &out_svg, &|url| {
            assert_eq!(url, format!("{SIMPLE_BASE}/icons/rust.svg"));
            Ok((
                br#"<svg viewBox="0 0 24 24"><path d="M2 2h20v20H2z"/></svg>"#.to_vec(),
                "image/svg+xml".to_owned(),
            ))
        })
        .unwrap();
        assert!(desc.contains("32x32 px"));
        let written = fs::read_to_string(&out_svg).unwrap();
        assert!(written.contains(r##"fill="#000000""##));
        assert!(written.contains(r#"viewBox="0 0 32 32""#));

        assert!(fetch(cache.path(), "bad:spec", &out_svg).is_err());
        assert!(fetch(cache.path(), "simple:../etc", &out_svg).is_err());
    }
}
