//! Physics free-body/optics and IEC/IEEE circuit schematic renderer (`engine: "scene"`).

use super::labelplace::{
    CircuitLabelPlacer, PhysicsLabelPlacer, resolve_scene_label, write_arrow_head,
};
use super::layout::{LabelCandidate, SVG_TEXT_HALO};
use super::png::{jpeg_dimensions, png_dimensions};
use super::theme::{
    ColorAccent, ColorAccentSoft, ColorBG, ColorInk, ColorMuted, ColorRule, ColorSurface,
    ColorSurface2, ColorWarn, ToneStyle, esc, math_attr, plain_math_fallback, semantic_attrs,
    svg_open, tone,
};
use super::util::base64_encode;
use super::{Options, VisualError};
use crate::fsutil::{self, FsError};
use crate::visual::envelope::{Fig, Text, term_for};
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::fmt::Write as _;
use std::path::Path;

fn de_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct SceneSpec {
    pub(super) mode: String,

    // Physics mode fields
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) bounds: Option<[f64; 4]>,
    pub(super) grid: bool,
    pub(super) axes: bool,
    #[serde(deserialize_with = "de_null_default")]
    pub(super) elements: Vec<SceneElement>,

    // Circuit mode fields
    pub(super) grid_size: f64,
    #[serde(deserialize_with = "de_null_default")]
    pub(super) components: Vec<SceneComponent>,
    #[serde(deserialize_with = "de_null_default")]
    pub(super) wires: Vec<SceneWire>,
    #[serde(deserialize_with = "de_null_default")]
    pub(super) nodes: Vec<SceneNode>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct SceneElement {
    pub(super) id: String,
    #[serde(rename = "type")]
    pub(super) typ: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
    pub(super) anchor: String,
    pub(super) src: String,
    pub(super) asset: String,
    pub(super) flip: String,
    pub(super) r: f64,
    pub(super) height: f64,
    pub(super) rot: f64,
    pub(super) from: [f64; 2],
    pub(super) to: [f64; 2],
    #[serde(deserialize_with = "de_null_default")]
    pub(super) points: Vec<[f64; 2]>,
    pub(super) kind: String,
    pub(super) focal: f64,
    pub(super) coils: i32,
    pub(super) vertex: [f64; 2],
    pub(super) start_deg: f64,
    pub(super) end_deg: f64,
    pub(super) dashed: bool,
    pub(super) label_id: String,
    pub(super) label: Text,
    pub(super) label_pos: String,
    pub(super) label_dx: f64,
    pub(super) label_dy: f64,
    pub(super) tone: String,
    pub(super) term: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct CircuitAnchor {
    pub(super) relative_to: String,
    pub(super) side: String,
    pub(super) dx: f64,
    pub(super) dy: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct SceneComponent {
    pub(super) id: String,
    #[serde(rename = "type")]
    pub(super) typ: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) rot: f64,
    pub(super) label_id: String,
    pub(super) label: Text,
    pub(super) value: String,
    pub(super) tone: String,
    pub(super) term: String,
    pub(super) at: Option<CircuitAnchor>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct SceneWire {
    pub(super) id: String,
    #[serde(deserialize_with = "de_null_default")]
    pub(super) points: Vec<[f64; 2]>,
    pub(super) label_id: String,
    pub(super) label: Text,
    pub(super) tone: String,
    pub(super) ortho: bool,
    pub(super) routing: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct SceneNode {
    pub(super) id: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) label_id: String,
    pub(super) label: Text,
    pub(super) tone: String,
}

/// Compiles a `.fig.json` with `engine: "scene"` into a semantic SVG using local files only.
pub fn render_scene(file_path: &Path, fig: &Fig, opts: &Options) -> Result<Vec<u8>, VisualError> {
    render_scene_with(file_path, fig, opts, None)
}

pub(crate) type AssetFetcher<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;

/// Compiles a `.fig.json` with `engine: "scene"`, optionally delegating `asset` specs to `fetch_asset`.
pub(crate) fn render_scene_with(
    file_path: &Path,
    fig: &Fig,
    opts: &Options,
    fetch_asset: Option<AssetFetcher<'_>>,
) -> Result<Vec<u8>, VisualError> {
    let spec: SceneSpec = serde_json::from_value(fig.spec.clone())
        .map_err(|e| VisualError::Invalid(format!("scene spec: {e}")))?;
    let mode = spec.mode.trim().to_ascii_lowercase();
    match mode.as_str() {
        "" | "physics" => render_physics_scene(file_path, fig, &spec, opts, fetch_asset),
        "circuit" => render_circuit_scene(fig, &spec, opts),
        _ => Err(VisualError::Invalid(format!(
            "scene: unknown mode {:?} (expected \"physics\" or \"circuit\")",
            spec.mode
        ))),
    }
}

// --- Regex-free SVG embedding and sanitization helpers ---

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn root_svg_open_tag(svg: &str) -> Option<&str> {
    let lower = svg.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<svg") {
        let start = pos + rel;
        let next = lower.as_bytes().get(start + 4).copied();
        if next.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            let gt = svg[start..].find('>')?;
            return Some(&svg[start..=start + gt]);
        }
        pos = start + 4;
    }
    None
}

fn find_tag_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    for (idx, _) in tag.match_indices(name) {
        let prev = if idx == 0 {
            None
        } else {
            tag.as_bytes().get(idx - 1).copied()
        };
        if prev.is_some_and(is_word_byte) {
            continue;
        }
        let rest = tag[idx + name.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        if let Some(end) = rest.find('"') {
            return Some(&rest[..end]);
        }
    }
    None
}

fn num_prefix(s: &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    s[..end].parse::<f64>().ok()
}

fn view_box_box(raw: &str) -> (f64, f64, f64, f64) {
    let Some(tag) = root_svg_open_tag(raw) else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let Some(vb) = find_tag_attr(tag, "viewBox") else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let normalized = vb.replace(',', " ");
    let parts: Vec<&str> = normalized.split_whitespace().collect();
    if parts.len() != 4 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    match (
        parts[0].parse::<f64>(),
        parts[1].parse::<f64>(),
        parts[2].parse::<f64>(),
        parts[3].parse::<f64>(),
    ) {
        (Ok(x), Ok(y), Ok(w), Ok(h)) => (x, y, w, h),
        _ => (0.0, 0.0, 0.0, 0.0),
    }
}

fn parse_root_svg_box(raw: &str) -> (f64, f64, f64) {
    let (vx, _, vw, vh) = view_box_box(raw);
    if vw > 0.0 && vh > 0.0 {
        return (vx, vw, vh);
    }
    let Some(tag) = root_svg_open_tag(raw) else {
        return (0.0, 0.0, 0.0);
    };
    let w = find_tag_attr(tag, "width")
        .and_then(num_prefix)
        .unwrap_or(0.0);
    let h = find_tag_attr(tag, "height")
        .and_then(num_prefix)
        .unwrap_or(0.0);
    (0.0, w, h)
}

fn svg_inner(raw: &str) -> String {
    let s = fsutil::strip_bom_str(raw);
    let lower = s.to_ascii_lowercase();
    let mut start = 0;
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<svg") {
        let idx = pos + rel;
        let next = lower.as_bytes().get(idx + 4).copied();
        if next.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            start = s[idx..].find('>').map_or(0, |gt| idx + gt + 1);
            break;
        }
        pos = idx + 4;
    }
    let rest = &s[start..];
    let rest_lower = rest.to_ascii_lowercase();
    let trimmed = if let Some(end_idx) = rest_lower.rfind("</svg>") {
        &rest[..end_idx]
    } else {
        rest
    };
    trimmed.trim().to_owned()
}

fn strip_delimited_ci(input: &str, open: &str, close: &str) -> String {
    let mut out = input.to_owned();
    let open_l = open.to_ascii_lowercase();
    let close_l = close.to_ascii_lowercase();
    while let Some(start) = out.to_ascii_lowercase().find(&open_l) {
        let lower = out.to_ascii_lowercase();
        if let Some(rel_end) = lower[start + open_l.len()..].find(&close_l) {
            let end = start + open_l.len() + rel_end + close_l.len();
            out.replace_range(start..end, "");
        } else {
            out.truncate(start);
            break;
        }
    }
    out
}

fn strip_tag_block_ci(input: &str, tag: &str) -> String {
    let mut out = input.to_owned();
    let needle = format!("<{}", tag.to_ascii_lowercase());
    let close_needle = format!("</{}", tag.to_ascii_lowercase());
    let mut search_from = 0;
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(rel) = lower[search_from..].find(&needle) else {
            break;
        };
        let start = search_from + rel;
        let after = lower.as_bytes().get(start + needle.len()).copied();
        if !after.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            search_from = start + needle.len();
            continue;
        }
        let Some(gt_rel) = out[start..].find('>') else {
            out.truncate(start);
            break;
        };
        let gt = start + gt_rel;
        if out[..gt].trim_end().ends_with('/') {
            out.replace_range(start..=gt, "");
            continue;
        }
        if let Some(close_rel) = out.to_ascii_lowercase()[gt + 1..].find(&close_needle) {
            let close_start = gt + 1 + close_rel;
            let close_end = out[close_start..]
                .find('>')
                .map_or(out.len(), |i| close_start + i + 1);
            out.replace_range(start..close_end, "");
        } else {
            out.replace_range(start..=gt, "");
        }
    }
    out
}

fn strip_prefixed_elements_ci(input: &str, prefix: &str) -> String {
    let mut out = input.to_owned();
    let needle = format!("<{}:", prefix.to_ascii_lowercase());
    let mut search_from = 0;
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(rel) = lower[search_from..].find(&needle) else {
            break;
        };
        let start = search_from + rel;
        let name_end = lower[start + 1..]
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .map_or(out.len(), |i| start + 1 + i);
        let tag_name = out[start + 1..name_end].to_owned();
        let before_len = out.len();
        out = strip_tag_block_ci(&out, &tag_name);
        if out.len() == before_len {
            search_from = start + needle.len();
        }
    }
    out
}

fn strip_prefixed_attrs_ci(input: &str, attr_prefix: &str) -> String {
    let mut out = input.to_owned();
    let needle = format!("{}:", attr_prefix.to_ascii_lowercase());
    let mut search_from = 0;
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(rel) = lower[search_from..].find(&needle) else {
            break;
        };
        let pos = search_from + rel;
        let bytes = out.as_bytes();
        if pos == 0 || !bytes[pos - 1].is_ascii_whitespace() {
            search_from = pos + needle.len();
            continue;
        }
        let mut ws_start = pos;
        while ws_start > 0 && bytes[ws_start - 1].is_ascii_whitespace() {
            ws_start -= 1;
        }
        let mut cur = pos + needle.len();
        while cur < bytes.len()
            && (bytes[cur].is_ascii_alphanumeric() || bytes[cur] == b'_' || bytes[cur] == b'-')
        {
            cur += 1;
        }
        while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
            cur += 1;
        }
        if cur >= bytes.len() || bytes[cur] != b'=' {
            search_from = pos + needle.len();
            continue;
        }
        cur += 1;
        while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
            cur += 1;
        }
        let Some(&q @ (b'"' | b'\'')) = bytes.get(cur) else {
            search_from = pos + needle.len();
            continue;
        };
        cur += 1;
        while cur < bytes.len() && bytes[cur] != q {
            cur += 1;
        }
        if cur < bytes.len() {
            cur += 1;
        }
        out.replace_range(ws_start..cur, "");
        search_from = ws_start;
    }
    out
}

fn strip_event_attrs_ci(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            let ws_start = i;
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j + 2 < bytes.len()
                && bytes[j].eq_ignore_ascii_case(&b'o')
                && bytes[j + 1].eq_ignore_ascii_case(&b'n')
                && bytes[j + 2].is_ascii_alphabetic()
            {
                let mut k = j + 2;
                while k < bytes.len() && bytes[k].is_ascii_alphabetic() {
                    k += 1;
                }
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'=' {
                    k += 1;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if k < bytes.len() && (bytes[k] == b'"' || bytes[k] == b'\'') {
                        let q = bytes[k];
                        k += 1;
                        while k < bytes.len() && bytes[k] != q {
                            k += 1;
                        }
                        if k < bytes.len() {
                            k += 1;
                        }
                        i = k;
                        continue;
                    }
                }
            }
            out.push_str(&input[ws_start..j]);
            i = j;
        } else if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn replace_ci(input: &str, needle: &str, replacement: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let needle_l = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    for (idx, _) in lower.match_indices(&needle_l) {
        out.push_str(&input[last..idx]);
        out.push_str(replacement);
        last = idx + needle_l.len();
    }
    out.push_str(&input[last..]);
    out
}

fn replace_xlink_href_ci(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("xlink:href") {
        let start = cursor + rel;
        if start > 0 && is_word_byte(bytes[start - 1]) {
            out.push_str(&input[cursor..start + 10]);
            cursor = start + 10;
            continue;
        }
        let mut eq = start + 10;
        while eq < bytes.len() && bytes[eq].is_ascii_whitespace() {
            eq += 1;
        }
        if eq < bytes.len() && bytes[eq] == b'=' {
            out.push_str(&input[cursor..start]);
            out.push_str("href=");
            cursor = eq + 1;
        } else {
            out.push_str(&input[cursor..start + 10]);
            cursor = start + 10;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn sanitize_scene_svg(s: &str) -> String {
    let mut out = strip_delimited_ci(s, "<?", "?>");
    out = strip_tag_block_ci(&out, "metadata");
    out = strip_prefixed_elements_ci(&out, "sodipodi");
    out = strip_prefixed_elements_ci(&out, "inkscape");
    out = strip_prefixed_attrs_ci(&out, "sodipodi");
    out = strip_prefixed_attrs_ci(&out, "inkscape");
    out = replace_xlink_href_ci(&out);
    out = strip_tag_block_ci(&out, "script");
    out = strip_event_attrs_ci(&out);
    replace_ci(&out, "javascript:", "")
}

fn rewrite_id_attrs(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find("id=\"") {
        let start = cursor + rel;
        if start > 0 && is_word_byte(bytes[start - 1]) {
            out.push_str(&input[cursor..start + 4]);
            cursor = start + 4;
            continue;
        }
        let val_start = start + 4;
        let Some(end_rel) = input[val_start..].find('"') else {
            break;
        };
        if end_rel == 0 {
            out.push_str(&input[cursor..val_start + 1]);
            cursor = val_start + 1;
            continue;
        }
        out.push_str(&input[cursor..val_start]);
        out.push_str(prefix);
        out.push_str(&input[val_start..val_start + end_rel]);
        out.push('"');
        cursor = val_start + end_rel + 1;
    }
    out.push_str(&input[cursor..]);
    out
}

fn rewrite_url_refs(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find("url(#") {
        let start = cursor + rel;
        let val_start = start + 5;
        let mut end = val_start;
        let mut closed = false;
        for (off, ch) in input[val_start..].char_indices() {
            if ch == ')' {
                end = val_start + off;
                closed = true;
                break;
            }
            if ch.is_whitespace() || ch == '"' || ch == '\'' {
                break;
            }
        }
        if closed && end > val_start {
            out.push_str(&input[cursor..val_start]);
            out.push_str(prefix);
            out.push_str(&input[val_start..end]);
            out.push(')');
            cursor = end + 1;
        } else {
            out.push_str(&input[cursor..val_start]);
            cursor = val_start;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn rewrite_href_refs(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find("href=\"#") {
        let start = cursor + rel;
        if start > 0 && is_word_byte(bytes[start - 1]) {
            out.push_str(&input[cursor..start + 7]);
            cursor = start + 7;
            continue;
        }
        let val_start = start + 7;
        let Some(end_rel) = input[val_start..].find('"') else {
            break;
        };
        if end_rel == 0 {
            out.push_str(&input[cursor..val_start + 1]);
            cursor = val_start + 1;
            continue;
        }
        out.push_str(&input[cursor..val_start]);
        out.push_str(prefix);
        out.push_str(&input[val_start..val_start + end_rel]);
        out.push('"');
        cursor = val_start + end_rel + 1;
    }
    out.push_str(&input[cursor..]);
    out
}

fn wrap_flip_x(inner_svg: String, rx: f64, w: f64, flip: &str) -> String {
    if flip.trim().eq_ignore_ascii_case("x") {
        format!(
            r#"<g transform="translate({:.1} 0) scale(-1 1)">{inner_svg}</g>"#,
            2.0 * rx + w
        )
    } else {
        inner_svg
    }
}

fn embed_scene_svg(raw: &[u8], idx: usize, rx: f64, ry: f64, w: f64, h: f64, flip: &str) -> String {
    let s = String::from_utf8_lossy(raw);
    let (mut vx, mut vy, mut vw, mut vh) = view_box_box(&s);
    if vw <= 0.0 || vh <= 0.0 {
        let (_, pw, ph) = parse_root_svg_box(&s);
        if pw > 0.0 && ph > 0.0 {
            (vx, vy, vw, vh) = (0.0, 0.0, pw, ph);
        } else {
            (vx, vy, vw, vh) = (0.0, 0.0, 48.0, 48.0);
        }
    }
    let prefix = format!("scene-img-{idx}-");
    let inner = sanitize_scene_svg(&svg_inner(&s));
    let inner = rewrite_id_attrs(&inner, &prefix);
    let inner = rewrite_url_refs(&inner, &prefix);
    let inner = rewrite_href_refs(&inner, &prefix);
    let svg_tag = format!(
        r#"<svg x="{rx:.1}" y="{ry:.1}" width="{w:.1}" height="{h:.1}" viewBox="{vx:.2} {vy:.2} {vw:.2} {vh:.2}" preserveAspectRatio="xMidYMid meet">{inner}</svg>"#
    );
    wrap_flip_x(svg_tag, rx, w, flip)
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(fsutil::strip_bom(bytes));
    let lower = text.trim_start().to_ascii_lowercase();
    (lower.starts_with("<svg")
        || lower.starts_with("<?xml")
        || lower.starts_with("<!doctype")
        || lower.starts_with("<!--"))
        && lower.contains("<svg")
}

#[allow(clippy::too_many_arguments)]
fn embed_scene_image_bytes(
    bytes: &[u8],
    ext_hint: &str,
    idx: usize,
    rx: f64,
    ry: f64,
    w: f64,
    h: f64,
    flip: &str,
) -> Option<String> {
    let is_png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let is_jpg = bytes.starts_with(&[0xff, 0xd8, 0xff]);
    if ext_hint == ".png" || is_png {
        if !is_png || png_dimensions(bytes).is_err() {
            return None;
        }
        let img = format!(
            r#"<image href="data:image/png;base64,{}" x="{rx:.1}" y="{ry:.1}" width="{w:.1}" height="{h:.1}" preserveAspectRatio="xMidYMid meet"/>"#,
            base64_encode(bytes)
        );
        return Some(wrap_flip_x(img, rx, w, flip));
    }
    if ext_hint == ".jpg" || ext_hint == ".jpeg" || is_jpg {
        if !is_jpg || jpeg_dimensions(bytes).is_err() {
            return None;
        }
        let img = format!(
            r#"<image href="data:image/jpeg;base64,{}" x="{rx:.1}" y="{ry:.1}" width="{w:.1}" height="{h:.1}" preserveAspectRatio="xMidYMid meet"/>"#,
            base64_encode(bytes)
        );
        return Some(wrap_flip_x(img, rx, w, flip));
    }
    if ext_hint == ".svg" || looks_like_svg(bytes) {
        return Some(embed_scene_svg(bytes, idx, rx, ry, w, h, flip));
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn resolve_scene_image(
    file_path: &Path,
    idx: usize,
    el: &SceneElement,
    rx: f64,
    ry: f64,
    w: f64,
    h: f64,
    fetch_asset: Option<AssetFetcher<'_>>,
) -> Result<Option<String>, VisualError> {
    let base = file_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let src = el.src.trim();
    if !src.is_empty() {
        fsutil::check_rel(src)?;
        let path = match fsutil::safe_join(base, src) {
            Ok(p) => p,
            Err(FsError::UnsafePath) => return Err(VisualError::Fs(FsError::UnsafePath)),
            Err(_) => return Ok(None),
        };
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(None);
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| format!(".{}", s.to_ascii_lowercase()))
            .unwrap_or_default();
        return Ok(embed_scene_image_bytes(
            &bytes, &ext, idx, rx, ry, w, h, &el.flip,
        ));
    }
    let asset = el.asset.trim();
    if !asset.is_empty() {
        if let Some(fetcher) = fetch_asset {
            if let Ok(bytes) = fetcher(asset) {
                return Ok(embed_scene_image_bytes(
                    &bytes, "", idx, rx, ry, w, h, &el.flip,
                ));
            }
            return Ok(None);
        }
        let cached_rel = format!("assets/scene-{idx}.svg");
        if let Ok(path) = fsutil::safe_join(base, &cached_rel)
            && let Ok(bytes) = std::fs::read(&path)
        {
            return Ok(embed_scene_image_bytes(
                &bytes, ".svg", idx, rx, ry, w, h, &el.flip,
            ));
        }
    }
    Ok(None)
}

fn resolve_anchor_box(
    anchor: &str,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
    idx: usize,
) -> Result<(f64, f64), VisualError> {
    match anchor.trim().to_ascii_lowercase().as_str() {
        "" | "center" => Ok((cx - w / 2.0, cy - h / 2.0)),
        "bottom-left" => Ok((cx, cy - h)),
        "bottom" => Ok((cx - w / 2.0, cy - h)),
        "top-left" => Ok((cx, cy)),
        _ => Err(VisualError::Invalid(format!(
            "scene physics: element[{idx}] has invalid anchor {anchor:?}"
        ))),
    }
}

fn scene_languages(opts: &Options) -> (&str, &str) {
    let primary = if opts.primary_language.is_empty() {
        "en"
    } else {
        opts.primary_language.as_str()
    };
    let lang = if opts.lang.is_empty() {
        primary
    } else {
        opts.lang.as_str()
    };
    (lang, primary)
}

// --- Mode 1: Physics (2D vectors, optics, mechanics & geometry) ---

fn render_physics_scene(
    file_path: &Path,
    fig: &Fig,
    spec: &SceneSpec,
    opts: &Options,
    fetch_asset: Option<AssetFetcher<'_>>,
) -> Result<Vec<u8>, VisualError> {
    if spec.elements.is_empty() {
        return Err(VisualError::Invalid(
            "scene physics: elements must not be empty".to_owned(),
        ));
    }

    let (xmin, ymin, xmax, ymax) = spec.bounds.unwrap_or([0.0, 0.0, 10.0, 6.0]).into();
    if !xmin.is_finite()
        || !ymin.is_finite()
        || !xmax.is_finite()
        || !ymax.is_finite()
        || xmax <= xmin
        || ymax <= ymin
    {
        return Err(VisualError::Invalid(format!(
            "scene physics: invalid bounds [{xmin}, {ymin}, {xmax}, {ymax}]"
        )));
    }

    let (lang, primary) = scene_languages(opts);
    let title = if fig.title.is_empty() {
        String::new()
    } else {
        fig.title.resolve(lang, primary)
    };
    let title_h = if title.is_empty() { 0.0 } else { 34.0 };

    let svg_w = if spec.width > 0.0 { spec.width } else { 640.0 };
    let svg_h = if spec.height > 0.0 {
        spec.height
    } else {
        400.0 + title_h
    };

    let (pad_l, pad_r, pad_t, pad_b) = (36.0, 36.0, 24.0 + title_h, 32.0);
    let avail_w = (svg_w - pad_l - pad_r).max(40.0);
    let avail_h = (svg_h - pad_t - pad_b).max(40.0);

    let world_w = xmax - xmin;
    let world_h = ymax - ymin;
    let scale = (avail_w / world_w).min(avail_h / world_h);
    let off_x = pad_l + (avail_w - world_w * scale) / 2.0;
    let off_y = pad_t + (avail_h - world_h * scale) / 2.0;

    let sx = |wx: f64| -> f64 { off_x + (wx - xmin) * scale };
    let sy = |wy: f64| -> f64 { off_y + (ymax - wy) * scale };

    let mut b = svg_open(svg_w, svg_h, "scene", true);
    b.push('\n');
    let _ = writeln!(
        b,
        r#"<rect x="0" y="0" width="{svg_w:.1}" height="{svg_h:.1}" fill="{ColorBG}"/>"#
    );

    if !title.is_empty() {
        let _ = writeln!(
            b,
            r#"<text x="{:.1}" y="24" text-anchor="middle" font-size="14" font-weight="600" fill="{ColorInk}"{}>{}</text>"#,
            svg_w / 2.0,
            math_attr(&title),
            esc(&plain_math_fallback(&title))
        );
    }

    if spec.grid {
        b.push_str("<g class=\"scene-grid\">\n");
        let mut gx = xmin.ceil();
        while gx <= xmax.floor() {
            let x = sx(gx);
            let _ = writeln!(
                b,
                r#"<line x1="{x:.1}" y1="{:.1}" x2="{x:.1}" y2="{:.1}" stroke="{ColorRule}" stroke-width="1"/>"#,
                sy(ymin),
                sy(ymax)
            );
            gx += 1.0;
        }
        let mut gy = ymin.ceil();
        while gy <= ymax.floor() {
            let y = sy(gy);
            let _ = writeln!(
                b,
                r#"<line x1="{:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{ColorRule}" stroke-width="1"/>"#,
                sx(xmin),
                sx(xmax)
            );
            gy += 1.0;
        }
        b.push_str("</g>\n");
    }

    if spec.axes {
        b.push_str("<g class=\"scene-axes\">\n");
        let y0 = sy(0.0_f64.clamp(ymin, ymax));
        let x0 = sx(0.0_f64.clamp(xmin, xmax));
        let _ = writeln!(
            b,
            r#"<line x1="{:.1}" y1="{y0:.1}" x2="{:.1}" y2="{y0:.1}" stroke="{ColorMuted}" stroke-width="1.2"/>"#,
            sx(xmin),
            sx(xmax)
        );
        let _ = writeln!(
            b,
            r#"<line x1="{x0:.1}" y1="{:.1}" x2="{x0:.1}" y2="{:.1}" stroke="{ColorMuted}" stroke-width="1.2"/>"#,
            sy(ymin),
            sy(ymax)
        );
        b.push_str("</g>\n");
    }

    let mut placer = PhysicsLabelPlacer::new(spec, &sx, &sy, scale, svg_w, svg_h, title_h, &title);

    for (idx, el) in spec.elements.iter().enumerate() {
        let kind = el.typ.trim().to_ascii_lowercase();
        let region_id = el.id.as_str();
        let term_id = term_for(fig, region_id, &el.term);
        let (lbl_text, lid) = resolve_scene_label(fig, region_id, &el.label_id, &el.label, lang);
        let st = if el.tone.is_empty() {
            ToneStyle {
                fill: ColorSurface.to_owned(),
                stroke: ColorInk.to_owned(),
                text: ColorInk.to_owned(),
            }
        } else {
            tone(&el.tone)
        };

        match kind.as_str() {
            "block" | "rect" => {
                let w = el.w * scale;
                let h = el.h * scale;
                let (cx, cy) = (sx(el.x), sy(el.y));
                let (rx, ry) = resolve_anchor_box(&el.anchor, cx, cy, w, h, idx)?;
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                if el.rot != 0.0 {
                    let _ = write!(
                        b,
                        r#"<g transform="rotate({:.2} {cx:.1} {cy:.1})">"#,
                        -el.rot
                    );
                }
                let _ = write!(
                    b,
                    r#"<rect x="{rx:.1}" y="{ry:.1}" width="{w:.1}" height="{h:.1}" rx="3" fill="{}" stroke="{}" stroke-width="1.8"/>"#,
                    st.fill, st.stroke
                );
                if el.rot != 0.0 {
                    b.push_str("</g>");
                }
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" font-weight="500" fill="{}"{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "image" => {
                let w = el.w * scale;
                let h = el.h * scale;
                let (cx, cy) = (sx(el.x), sy(el.y));
                let (rx, ry) = resolve_anchor_box(&el.anchor, cx, cy, w, h, idx)?;
                match resolve_scene_image(file_path, idx, el, rx, ry, w, h, fetch_asset)? {
                    Some(embedded) => b.push_str(&embedded),
                    None => {
                        let _ = write!(
                            b,
                            r#"<rect x="{rx:.1}" y="{ry:.1}" width="{w:.1}" height="{h:.1}" fill="{ColorSurface2}" stroke="{ColorMuted}" data-scene-warning="image unavailable: {}"/>"#,
                            esc(&el.id)
                        );
                    }
                }
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, region_id, &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
            }

            "circle" | "mass" => {
                let mut r = el.r * scale;
                if r <= 0.0 {
                    r = 0.35 * scale;
                }
                let (cx, cy) = (sx(el.x), sy(el.y));
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="{}" stroke="{}" stroke-width="1.8"/>"#,
                    st.fill, st.stroke
                );
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" font-weight="500" fill="{}"{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "incline" | "polygon" => {
                if el.points.len() < 3 {
                    return Err(VisualError::Invalid(format!(
                        "scene physics: element[{idx}] ({kind}) requires at least 3 points"
                    )));
                }
                let mut pts = String::new();
                for (i, p) in el.points.iter().enumerate() {
                    if i > 0 {
                        pts.push(' ');
                    }
                    let _ = write!(pts, "{:.1},{:.1}", sx(p[0]), sy(p[1]));
                }
                let fill = if el.tone.is_empty() {
                    ColorSurface2
                } else {
                    st.fill.as_str()
                };
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<polygon points="{pts}" fill="{fill}" stroke="{}" stroke-width="1.8" stroke-linejoin="round"/>"#,
                    st.stroke
                );
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" fill="{}"{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "vector" => {
                let (x1, y1) = (sx(el.from[0]), sy(el.from[1]));
                let (x2, y2) = (sx(el.to[0]), sy(el.to[1]));
                let stroke = if el.tone.is_empty() {
                    ColorAccent
                } else {
                    st.stroke.as_str()
                };
                let dash = if el.dashed {
                    r#" stroke-dasharray="5 4""#
                } else {
                    ""
                };
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{stroke}" stroke-width="2.2" stroke-linecap="round"{dash}/>"#
                );
                write_arrow_head(&mut b, x1, y1, x2, y2, 9.0, stroke);
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" font-weight="600" fill="{stroke}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "ray" => {
                if el.points.len() < 2 {
                    return Err(VisualError::Invalid(format!(
                        "scene physics: element[{idx}] (ray) requires at least 2 points"
                    )));
                }
                let stroke = if el.tone.is_empty() {
                    ColorWarn
                } else {
                    st.stroke.as_str()
                };
                let dash = if el.dashed {
                    r#" stroke-dasharray="5 4""#
                } else {
                    ""
                };
                let mut pts = String::new();
                for (i, p) in el.points.iter().enumerate() {
                    if i > 0 {
                        pts.push(' ');
                    }
                    let _ = write!(pts, "{:.1},{:.1}", sx(p[0]), sy(p[1]));
                }
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<polyline points="{pts}" fill="none" stroke="{stroke}" stroke-width="1.8" stroke-linejoin="round"{dash}/>"#
                );
                for pair in el.points.windows(2) {
                    let (ax, ay) = (sx(pair[0][0]), sy(pair[0][1]));
                    let (bx, by) = (sx(pair[1][0]), sy(pair[1][1]));
                    write_arrow_head(
                        &mut b,
                        ax,
                        ay,
                        (ax + bx) / 2.0,
                        (ay + by) / 2.0,
                        7.0,
                        stroke,
                    );
                }
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 11.5, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="11.5" fill="{stroke}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "lens" => {
                let (cx, cy) = (sx(el.x), sy(el.y));
                let mut lh = el.height * scale;
                if lh <= 0.0 {
                    lh = 3.0 * scale;
                }
                let half_h = lh / 2.0;
                let lens_kind = el.kind.trim().to_ascii_lowercase();
                let stroke = if el.tone.is_empty() {
                    ColorAccent
                } else {
                    st.stroke.as_str()
                };
                let fill = if el.tone.is_empty() {
                    ColorAccentSoft
                } else {
                    st.fill.as_str()
                };
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<line x1="{:.1}" y1="{cy:.1}" x2="{:.1}" y2="{cy:.1}" stroke="{ColorMuted}" stroke-width="1" stroke-dasharray="4 4"/>"#,
                    sx(xmin),
                    sx(xmax)
                );
                if lens_kind == "concave" {
                    let w = (lh * 0.14).max(10.0);
                    let _ = write!(
                        b,
                        r#"<path d="M {:.1} {:.1} L {:.1} {:.1} Q {:.1} {cy:.1} {:.1} {:.1} L {:.1} {:.1} Q {:.1} {cy:.1} {:.1} {:.1} Z" fill="{fill}" fill-opacity="0.7" stroke="{stroke}" stroke-width="1.8"/>"#,
                        cx - w / 2.0,
                        cy - half_h,
                        cx + w / 2.0,
                        cy - half_h,
                        cx + w * 0.15,
                        cx + w / 2.0,
                        cy + half_h,
                        cx - w / 2.0,
                        cy + half_h,
                        cx - w * 0.15,
                        cx - w / 2.0,
                        cy - half_h
                    );
                } else {
                    let bulge = (lh * 0.16).max(10.0);
                    let _ = write!(
                        b,
                        r#"<path d="M {cx:.1} {:.1} Q {:.1} {cy:.1} {cx:.1} {:.1} Q {:.1} {cy:.1} {cx:.1} {:.1} Z" fill="{fill}" fill-opacity="0.7" stroke="{stroke}" stroke-width="1.8"/>"#,
                        cy - half_h,
                        cx + bulge,
                        cy + half_h,
                        cx - bulge,
                        cy - half_h
                    );
                }
                if el.focal > 0.0 {
                    let f_px = el.focal * scale;
                    for (fx, txt) in [(cx - f_px, "F"), (cx + f_px, "F'")] {
                        let _ = write!(
                            b,
                            r#"<line x1="{fx:.1}" y1="{:.1}" x2="{fx:.1}" y2="{:.1}" stroke="{ColorInk}" stroke-width="1.6"/>"#,
                            cy - 5.0,
                            cy + 5.0
                        );
                        let _ = write!(
                            b,
                            r#"<text x="{fx:.1}" y="{:.1}" text-anchor="middle" font-size="11" font-weight="600" fill="{ColorInk}"{SVG_TEXT_HALO}>{}</text>"#,
                            cy + 18.0,
                            esc(txt)
                        );
                    }
                }
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" font-weight="500" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "mirror" => {
                let (cx, cy) = (sx(el.x), sy(el.y));
                let mut mh = el.height * scale;
                if mh <= 0.0 {
                    mh = 3.0 * scale;
                }
                let half_h = mh / 2.0;
                let m_kind = el.kind.trim().to_ascii_lowercase();
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                match m_kind.as_str() {
                    "concave" => {
                        let curve = (mh * 0.15).max(10.0);
                        let _ = write!(
                            b,
                            r#"<path d="M {:.1} {:.1} Q {:.1} {cy:.1} {:.1} {:.1}" fill="none" stroke="{}" stroke-width="2.5"/>"#,
                            cx - curve / 2.0,
                            cy - half_h,
                            cx + curve,
                            cx - curve / 2.0,
                            cy + half_h,
                            st.stroke
                        );
                    }
                    "convex" => {
                        let curve = (mh * 0.15).max(10.0);
                        let _ = write!(
                            b,
                            r#"<path d="M {:.1} {:.1} Q {:.1} {cy:.1} {:.1} {:.1}" fill="none" stroke="{}" stroke-width="2.5"/>"#,
                            cx + curve / 2.0,
                            cy - half_h,
                            cx - curve,
                            cx + curve / 2.0,
                            cy + half_h,
                            st.stroke
                        );
                    }
                    _ => {
                        let _ = write!(
                            b,
                            r#"<line x1="{cx:.1}" y1="{:.1}" x2="{cx:.1}" y2="{:.1}" stroke="{}" stroke-width="2.5"/>"#,
                            cy - half_h,
                            cy + half_h,
                            st.stroke
                        );
                        let mut hy = cy - half_h + 6.0;
                        while hy <= cy + half_h - 4.0 {
                            let _ = write!(
                                b,
                                r#"<line x1="{cx:.1}" y1="{hy:.1}" x2="{:.1}" y2="{:.1}" stroke="{ColorMuted}" stroke-width="1"/>"#,
                                cx + 7.0,
                                hy + 5.0
                            );
                            hy += 10.0;
                        }
                    }
                }
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "spring" => {
                let (x1, y1) = (sx(el.from[0]), sy(el.from[1]));
                let (x2, y2) = (sx(el.to[0]), sy(el.to[1]));
                let coils = if el.coils > 0 { el.coils } else { 6 };
                let (dx, dy) = (x2 - x1, y2 - y1);
                let len = dx.hypot(dy);
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                if len > 1e-6 {
                    let (ux, uy) = (dx / len, dy / len);
                    let (nx, ny) = (-uy, ux);
                    let lead = (len * 0.15).min(14.0);
                    let amp = 7.0;
                    let mut d = String::new();
                    let _ = write!(
                        d,
                        "M {x1:.1} {y1:.1} L {:.1} {:.1}",
                        x1 + ux * lead,
                        y1 + uy * lead
                    );
                    let body_len = len - 2.0 * lead;
                    let steps = coils * 2;
                    for i in 1..=steps {
                        let t = f64::from(i) / f64::from(steps);
                        let mut px = x1 + ux * (lead + body_len * t);
                        let mut py = y1 + uy * (lead + body_len * t);
                        if i < steps {
                            let sign = if i % 2 == 0 { -1.0 } else { 1.0 };
                            px += nx * amp * sign;
                            py += ny * amp * sign;
                        }
                        let _ = write!(d, " L {px:.1} {py:.1}");
                    }
                    let _ = write!(d, " L {x2:.1} {y2:.1}");
                    let _ = write!(
                        b,
                        r#"<path d="{d}" fill="none" stroke="{}" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>"#,
                        st.stroke
                    );
                }
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "line" => {
                let (x1, y1) = (sx(el.from[0]), sy(el.from[1]));
                let (x2, y2) = (sx(el.to[0]), sy(el.to[1]));
                let dash = if el.dashed {
                    r#" stroke-dasharray="5 4""#
                } else {
                    ""
                };
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{}" stroke-width="1.6"{dash}/>"#,
                    st.stroke
                );
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 11.5, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="11.5" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "angle" => {
                let (vx, vy) = (sx(el.vertex[0]), sy(el.vertex[1]));
                let mut r = el.r * scale;
                if r <= 0.0 {
                    r = 28.0;
                }
                let s_rad = el.start_deg * PI / 180.0;
                let e_rad = el.end_deg * PI / 180.0;
                let x1 = vx + r * s_rad.cos();
                let y1 = vy - r * s_rad.sin();
                let x2 = vx + r * e_rad.cos();
                let y2 = vy - r * e_rad.sin();
                let diff = el.end_deg - el.start_deg;
                let large_arc = i32::from(diff.abs() > 180.0);
                let sweep = i32::from(diff < 0.0);
                let _ = write!(b, "<g{}>", semantic_attrs("", region_id, &term_id, ""));
                let _ = write!(
                    b,
                    r#"<path d="M {x1:.1} {y1:.1} A {r:.1} {r:.1} 0 {large_arc} {sweep} {x2:.1} {y2:.1}" fill="none" stroke="{}" stroke-width="1.6"/>"#,
                    st.stroke
                );
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.0, false);
                    let _ = write!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, "", &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
                b.push_str("</g>\n");
            }

            "label" => {
                if !lbl_text.is_empty() {
                    let (lx, ly, anc) = placer.place(idx, el, &lbl_text, 12.5, true);
                    let _ = writeln!(
                        b,
                        r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" dominant-baseline="central" font-size="12.5" font-weight="500" fill="{}"{SVG_TEXT_HALO}{}>{}</text>"#,
                        st.text,
                        semantic_attrs(&lid, region_id, &term_id, &lbl_text),
                        esc(&plain_math_fallback(&lbl_text))
                    );
                }
            }

            _ => {
                return Err(VisualError::Invalid(format!(
                    "scene physics: unknown element type {:?} at index {idx}",
                    el.typ
                )));
            }
        }
    }

    b.push_str(&placer.warning_svg());
    b.push_str("</svg>\n");
    Ok(b.into_bytes())
}

// --- Mode 2: Circuit (IEC/IEEE schematic netlist) ---

fn circuit_wire_is_ortho(w: &SceneWire) -> bool {
    w.ortho || w.routing.trim().eq_ignore_ascii_case("ortho")
}

fn circuit_ortho_points(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len() * 2);
    out.push(points[0]);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a[0] != b[0] && a[1] != b[1] {
            out.push([b[0], a[1]]);
        }
        out.push(b);
    }
    out
}

fn resolve_circuit_components(
    components: &[SceneComponent],
    grid: f64,
) -> Result<Vec<[f64; 2]>, VisualError> {
    let mut resolved = vec![[0.0, 0.0]; components.len()];
    let mut by_id = HashMap::with_capacity(components.len());
    for (i, c) in components.iter().enumerate() {
        if !c.id.is_empty() {
            by_id.insert(c.id.as_str(), i);
        }
    }

    const MAX_PASSES: usize = 8;
    for _pass in 0..MAX_PASSES {
        let mut changed = false;
        for (i, c) in components.iter().enumerate() {
            let (mut x, mut y) = (c.x, c.y);
            if let Some(at) = &c.at
                && !at.relative_to.trim().is_empty()
            {
                let ref_id = at.relative_to.trim();
                let Some(&ref_idx) = by_id.get(ref_id) else {
                    return Err(VisualError::Invalid(format!(
                        "scene circuit: component[{i}] ({}) references unknown relative_to {ref_id:?}",
                        c.id
                    )));
                };
                let ref_pt = resolved[ref_idx];
                let (mut dx, mut dy) = (at.dx, at.dy);
                let side = at.side.trim().to_ascii_uppercase();
                let mut def_x = 110.0 / grid;
                let mut def_y = 90.0 / grid;
                if def_x <= 0.0 {
                    def_x = 1.7;
                }
                if def_y <= 0.0 {
                    def_y = 1.4;
                }
                match side.as_str() {
                    "E" => {
                        if dx == 0.0 {
                            dx = def_x;
                        }
                        x = ref_pt[0] + dx;
                        y = ref_pt[1] + dy;
                    }
                    "W" => {
                        if dx == 0.0 {
                            dx = -def_x;
                        }
                        x = ref_pt[0] + dx;
                        y = ref_pt[1] + dy;
                    }
                    "S" => {
                        if dy == 0.0 {
                            dy = def_y;
                        }
                        x = ref_pt[0] + dx;
                        y = ref_pt[1] + dy;
                    }
                    "N" => {
                        if dy == 0.0 {
                            dy = -def_y;
                        }
                        x = ref_pt[0] + dx;
                        y = ref_pt[1] + dy;
                    }
                    _ => {
                        return Err(VisualError::Invalid(format!(
                            "scene circuit: component[{i}] ({}) has invalid anchor side {:?}",
                            c.id, at.side
                        )));
                    }
                }
            }
            if resolved[i][0] != x || resolved[i][1] != y {
                resolved[i] = [x, y];
                changed = true;
            }
        }
        if !changed {
            return Ok(resolved);
        }
    }

    Ok(resolved)
}

fn render_circuit_scene(
    fig: &Fig,
    spec: &SceneSpec,
    opts: &Options,
) -> Result<Vec<u8>, VisualError> {
    if spec.components.is_empty() {
        return Err(VisualError::Invalid(
            "scene circuit: components must not be empty".to_owned(),
        ));
    }

    let grid = if spec.grid_size > 0.0 {
        spec.grid_size
    } else {
        64.0
    };

    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut expand = |x: f64, y: f64| {
        if x < min_x {
            min_x = x;
        }
        if x > max_x {
            max_x = x;
        }
        if y < min_y {
            min_y = y;
        }
        if y > max_y {
            max_y = y;
        }
    };

    let resolved = resolve_circuit_components(&spec.components, grid)?;

    for (idx, c) in spec.components.iter().enumerate() {
        if circuit_symbol_svg(&c.typ.trim().to_ascii_lowercase()).is_none() {
            return Err(VisualError::Invalid(format!(
                "scene circuit: unknown component type {:?} at index {idx}",
                c.typ
            )));
        }
        expand(resolved[idx][0], resolved[idx][1]);
    }
    for w in &spec.wires {
        let pts = if circuit_wire_is_ortho(w) {
            circuit_ortho_points(&w.points)
        } else {
            w.points.clone()
        };
        for p in pts {
            expand(p[0], p[1]);
        }
    }
    for n in &spec.nodes {
        expand(n.x, n.y);
    }

    let (lang, primary) = scene_languages(opts);
    let title = if fig.title.is_empty() {
        String::new()
    } else {
        fig.title.resolve(lang, primary)
    };
    let title_h = if title.is_empty() { 0.0 } else { 34.0 };

    let (pad_x, pad_y) = (76.0, 64.0);
    let svg_w = 320.0_f64.max((max_x - min_x) * grid + pad_x * 2.0);
    let svg_h = 220.0_f64.max((max_y - min_y) * grid + pad_y * 2.0 + title_h);

    let gx = |x: f64| -> f64 { pad_x + (x - min_x) * grid };
    let gy = |y: f64| -> f64 { pad_y + title_h + (y - min_y) * grid };

    let mut placer = CircuitLabelPlacer::new(&resolved, &gx, &gy, svg_w, svg_h, title_h, &title);

    let mut b = svg_open(svg_w, svg_h, "scene", true);
    b.push('\n');
    let _ = writeln!(
        b,
        r#"<rect x="0" y="0" width="{svg_w:.1}" height="{svg_h:.1}" fill="{ColorBG}"/>"#
    );

    if !title.is_empty() {
        let _ = writeln!(
            b,
            r#"<text x="{:.1}" y="24" text-anchor="middle" font-size="14" font-weight="600" fill="{ColorInk}"{}>{}</text>"#,
            svg_w / 2.0,
            math_attr(&title),
            esc(&plain_math_fallback(&title))
        );
    }

    // 1. Wires
    for w in &spec.wires {
        if w.points.len() < 2 {
            continue;
        }
        let stroke = if w.tone.is_empty() {
            ColorInk.to_owned()
        } else {
            tone(&w.tone).stroke
        };
        let pts_list = if circuit_wire_is_ortho(w) {
            circuit_ortho_points(&w.points)
        } else {
            w.points.clone()
        };
        let mut pts = String::new();
        for (i, p) in pts_list.iter().enumerate() {
            if i > 0 {
                pts.push(' ');
            }
            let _ = write!(pts, "{:.1},{:.1}", gx(p[0]), gy(p[1]));
        }
        let _ = write!(b, "<g{}>", semantic_attrs("", &w.id, "", ""));
        let _ = write!(
            b,
            r#"<polyline points="{pts}" fill="none" stroke="{stroke}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        );
        let (lbl_text, lid) = resolve_scene_label(fig, &w.id, &w.label_id, &w.label, lang);
        if !lbl_text.is_empty() && pts_list.len() >= 2 {
            let (ax, ay) = (gx(pts_list[0][0]), gy(pts_list[0][1]));
            let (bx, by) = (gx(pts_list[1][0]), gy(pts_list[1][1]));
            let (mx, my) = ((ax + bx) / 2.0, (ay + by) / 2.0);
            write_arrow_head(&mut b, ax, ay, mx, my, 6.0, &stroke);
            let cands = [
                LabelCandidate {
                    x: mx,
                    y: my - 10.0,
                    anchor: "middle",
                    pen: 0.0,
                },
                LabelCandidate {
                    x: mx,
                    y: my + 18.0,
                    anchor: "middle",
                    pen: 4.0,
                },
                LabelCandidate {
                    x: mx + 12.0,
                    y: my - 10.0,
                    anchor: "start",
                    pen: 8.0,
                },
                LabelCandidate {
                    x: mx - 12.0,
                    y: my - 10.0,
                    anchor: "end",
                    pen: 8.0,
                },
            ];
            let (lx, ly, anc) = placer.place(&cands, &lbl_text, 11.5);
            let _ = write!(
                b,
                r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" font-size="11.5" font-weight="500" fill="{stroke}"{SVG_TEXT_HALO}{}>{}</text>"#,
                semantic_attrs(&lid, "", "", &lbl_text),
                esc(&plain_math_fallback(&lbl_text))
            );
        }
        b.push_str("</g>\n");
    }

    // 2. Components
    for (idx, c) in spec.components.iter().enumerate() {
        let c_type = c.typ.trim().to_ascii_lowercase();
        let sym = circuit_symbol_svg(&c_type).unwrap_or("");
        let (cx, cy) = (gx(resolved[idx][0]), gy(resolved[idx][1]));
        let stroke = if c.tone.is_empty() {
            ColorInk.to_owned()
        } else {
            tone(&c.tone).stroke
        };
        let term_id = term_for(fig, &c.id, &c.term);
        let (lbl_text, lid) = resolve_scene_label(fig, &c.id, &c.label_id, &c.label, lang);
        let display_text = if !c.value.is_empty() {
            if !lbl_text.is_empty() {
                format!("{lbl_text} = {}", c.value)
            } else {
                c.value.clone()
            }
        } else {
            lbl_text
        };

        let rot = if c.rot == 0.0 { 0.0 } else { c.rot };
        let _ = write!(b, "<g{}>", semantic_attrs("", &c.id, &term_id, ""));
        let _ = write!(
            b,
            r#"<g transform="translate({cx:.1} {cy:.1}) rotate({rot:.0})" fill="none" stroke="{stroke}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">"#
        );
        let _ = write!(
            b,
            r#"<rect x="-22" y="-18" width="44" height="36" fill="{ColorBG}" stroke="none"/>"#
        );
        b.push_str(r#"<g transform="translate(-24 -24)">"#);
        b.push_str(sym);
        b.push_str("</g></g>");

        if !display_text.is_empty() {
            let rot_mod = (c.rot.round() as i64).rem_euclid(180);
            let is_vertical =
                rot_mod == 90 || c_type == "voltage-source" || c_type == "current-source";
            let cands: Vec<LabelCandidate> = if c_type == "ground" {
                vec![
                    LabelCandidate {
                        x: cx,
                        y: cy + 34.0,
                        anchor: "middle",
                        pen: 0.0,
                    },
                    LabelCandidate {
                        x: cx + 24.0,
                        y: cy + 12.0,
                        anchor: "start",
                        pen: 5.0,
                    },
                    LabelCandidate {
                        x: cx - 24.0,
                        y: cy + 12.0,
                        anchor: "end",
                        pen: 5.0,
                    },
                ]
            } else if is_vertical {
                if cx <= pad_x + grid * 0.5 {
                    vec![
                        LabelCandidate {
                            x: cx - 22.0,
                            y: cy + 4.0,
                            anchor: "end",
                            pen: 0.0,
                        },
                        LabelCandidate {
                            x: cx + 24.0,
                            y: cy + 4.0,
                            anchor: "start",
                            pen: 3.0,
                        },
                        LabelCandidate {
                            x: cx,
                            y: cy - 28.0,
                            anchor: "middle",
                            pen: 10.0,
                        },
                        LabelCandidate {
                            x: cx,
                            y: cy + 34.0,
                            anchor: "middle",
                            pen: 12.0,
                        },
                    ]
                } else {
                    vec![
                        LabelCandidate {
                            x: cx + 26.0,
                            y: cy + 4.0,
                            anchor: "start",
                            pen: 0.0,
                        },
                        LabelCandidate {
                            x: cx - 24.0,
                            y: cy + 4.0,
                            anchor: "end",
                            pen: 3.0,
                        },
                        LabelCandidate {
                            x: cx,
                            y: cy - 28.0,
                            anchor: "middle",
                            pen: 10.0,
                        },
                        LabelCandidate {
                            x: cx,
                            y: cy + 34.0,
                            anchor: "middle",
                            pen: 12.0,
                        },
                    ]
                }
            } else {
                vec![
                    LabelCandidate {
                        x: cx,
                        y: cy - 24.0,
                        anchor: "middle",
                        pen: 0.0,
                    },
                    LabelCandidate {
                        x: cx,
                        y: cy + 32.0,
                        anchor: "middle",
                        pen: 4.0,
                    },
                    LabelCandidate {
                        x: cx + 28.0,
                        y: cy - 16.0,
                        anchor: "start",
                        pen: 8.0,
                    },
                    LabelCandidate {
                        x: cx - 28.0,
                        y: cy - 16.0,
                        anchor: "end",
                        pen: 8.0,
                    },
                ]
            };
            let (lx, ly, anchor) = placer.place(&cands, &display_text, 11.5);
            let _ = write!(
                b,
                r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anchor}" font-size="11.5" font-weight="500" fill="{ColorInk}"{SVG_TEXT_HALO}{}>{}</text>"#,
                semantic_attrs(&lid, "", &term_id, &display_text),
                esc(&plain_math_fallback(&display_text))
            );
        }
        b.push_str("</g>\n");
    }

    // 3. Nodes (junction dots)
    for n in &spec.nodes {
        let (nx, ny) = (gx(n.x), gy(n.y));
        let fill = if n.tone.is_empty() {
            ColorInk.to_owned()
        } else {
            tone(&n.tone).stroke
        };
        let (lbl_text, lid) = resolve_scene_label(fig, &n.id, &n.label_id, &n.label, lang);
        let _ = write!(b, "<g{}>", semantic_attrs("", &n.id, "", ""));
        let _ = write!(
            b,
            r#"<circle cx="{nx:.1}" cy="{ny:.1}" r="3.5" fill="{fill}"/>"#
        );
        if !lbl_text.is_empty() {
            let cands = [
                LabelCandidate {
                    x: nx + 8.0,
                    y: ny - 8.0,
                    anchor: "start",
                    pen: 0.0,
                },
                LabelCandidate {
                    x: nx - 8.0,
                    y: ny - 8.0,
                    anchor: "end",
                    pen: 2.0,
                },
                LabelCandidate {
                    x: nx + 8.0,
                    y: ny + 15.0,
                    anchor: "start",
                    pen: 5.0,
                },
                LabelCandidate {
                    x: nx - 8.0,
                    y: ny + 15.0,
                    anchor: "end",
                    pen: 6.0,
                },
                LabelCandidate {
                    x: nx,
                    y: ny - 12.0,
                    anchor: "middle",
                    pen: 8.0,
                },
            ];
            let (lx, ly, anc) = placer.place(&cands, &lbl_text, 11.5);
            let _ = write!(
                b,
                r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anc}" font-size="11.5" font-weight="600" fill="{fill}"{SVG_TEXT_HALO}{}>{}</text>"#,
                semantic_attrs(&lid, "", "", &lbl_text),
                esc(&plain_math_fallback(&lbl_text))
            );
        }
        b.push_str("</g>\n");
    }

    b.push_str("</svg>\n");
    Ok(b.into_bytes())
}

/// Returns the inner SVG primitives (in a 48x48 box centered at 24,24) for each supported IEC/IEEE symbol.
fn circuit_symbol_svg(kind: &str) -> Option<&'static str> {
    match kind {
        "resistor" => Some(
            r#"<line x1="2" y1="24" x2="12" y2="24"/><rect x="12" y="17" width="24" height="14"/><line x1="36" y1="24" x2="46" y2="24"/>"#,
        ),
        "capacitor" => Some(
            r#"<line x1="2" y1="24" x2="20" y2="24"/><line x1="20" y1="11" x2="20" y2="37"/><line x1="28" y1="11" x2="28" y2="37"/><line x1="28" y1="24" x2="46" y2="24"/>"#,
        ),
        "inductor" => Some(
            r#"<line x1="2" y1="26" x2="9" y2="26"/><path d="M9 26a5 5 0 0 1 10 0a5 5 0 0 1 10 0a5 5 0 0 1 10 0"/><line x1="39" y1="26" x2="46" y2="26"/>"#,
        ),
        "voltage-source" => Some(
            r#"<line x1="24" y1="2" x2="24" y2="10"/><circle cx="24" cy="24" r="14"/><line x1="24" y1="38" x2="24" y2="46"/><line x1="24" y1="15" x2="24" y2="21"/><line x1="21" y1="18" x2="27" y2="18"/><line x1="21" y1="30" x2="27" y2="30"/>"#,
        ),
        "current-source" => Some(
            r#"<line x1="24" y1="2" x2="24" y2="10"/><circle cx="24" cy="24" r="14"/><line x1="24" y1="38" x2="24" y2="46"/><line x1="24" y1="32" x2="24" y2="16"/><polyline points="19,21 24,16 29,21"/>"#,
        ),
        "battery" => Some(
            r#"<line x1="2" y1="24" x2="17" y2="24"/><line x1="17" y1="11" x2="17" y2="37"/><line x1="23" y1="17" x2="23" y2="31"/><line x1="29" y1="11" x2="29" y2="37"/><line x1="35" y1="17" x2="35" y2="31"/><line x1="35" y1="24" x2="46" y2="24"/>"#,
        ),
        "diode" => Some(
            r#"<line x1="2" y1="24" x2="15" y2="24"/><polygon points="15,13 15,35 33,24"/><line x1="33" y1="13" x2="33" y2="35"/><line x1="33" y1="24" x2="46" y2="24"/>"#,
        ),
        "led" => Some(
            r#"<line x1="2" y1="28" x2="14" y2="28"/><polygon points="14,18 14,38 30,28"/><line x1="30" y1="18" x2="30" y2="38"/><line x1="30" y1="28" x2="46" y2="28"/><line x1="24" y1="14" x2="31" y2="7"/><polyline points="26,7 31,7 31,12"/><line x1="31" y1="17" x2="38" y2="10"/><polyline points="33,10 38,10 38,15"/>"#,
        ),
        "ground" => Some(
            r#"<line x1="24" y1="6" x2="24" y2="24"/><line x1="10" y1="24" x2="38" y2="24"/><line x1="15" y1="31" x2="33" y2="31"/><line x1="20" y1="38" x2="28" y2="38"/>"#,
        ),
        "switch" => Some(
            r#"<line x1="2" y1="28" x2="13" y2="28"/><circle cx="15" cy="28" r="2.5"/><line x1="17" y1="26" x2="32" y2="15"/><circle cx="33" cy="28" r="2.5"/><line x1="35" y1="28" x2="46" y2="28"/>"#,
        ),
        "opamp" => Some(
            r#"<polygon points="10,7 10,41 38,24"/><line x1="2" y1="16" x2="10" y2="16"/><line x1="2" y1="32" x2="10" y2="32"/><line x1="38" y1="24" x2="46" y2="24"/><line x1="14" y1="16" x2="20" y2="16"/><line x1="17" y1="13" x2="17" y2="19"/><line x1="14" y1="32" x2="20" y2="32"/>"#,
        ),
        "and-gate" => Some(
            r#"<line x1="2" y1="16" x2="12" y2="16"/><line x1="2" y1="32" x2="12" y2="32"/><path d="M12 10h12a14 14 0 0 1 0 28H12Z"/><line x1="38" y1="24" x2="46" y2="24"/>"#,
        ),
        "or-gate" => Some(
            r#"<line x1="2" y1="16" x2="14" y2="16"/><line x1="2" y1="32" x2="14" y2="32"/><path d="M11 10q6 14 0 28h10c9 0 15-6 18-14-3-8-9-14-18-14Z"/><line x1="39" y1="24" x2="46" y2="24"/>"#,
        ),
        "not-gate" => Some(
            r#"<line x1="2" y1="24" x2="11" y2="24"/><polygon points="11,11 11,37 33,24"/><circle cx="36.5" cy="24" r="3.5"/><line x1="40" y1="24" x2="46" y2="24"/>"#,
        ),
        "xor-gate" => Some(
            r#"<line x1="2" y1="16" x2="11" y2="16"/><line x1="2" y1="32" x2="11" y2="32"/><path d="M9 10q6 14 0 28"/><path d="M14 10q6 14 0 28h8c8 0 14-6 17-14-3-8-9-14-17-14Z"/><line x1="39" y1="24" x2="46" y2="24"/>"#,
        ),
        "transistor-npn" => Some(
            r#"<circle cx="26" cy="24" r="15"/><line x1="4" y1="24" x2="19" y2="24"/><line x1="19" y1="14" x2="19" y2="34"/><line x1="19" y1="19" x2="32" y2="11"/><line x1="32" y1="11" x2="32" y2="4"/><line x1="19" y1="29" x2="32" y2="37"/><line x1="32" y1="37" x2="32" y2="44"/><polyline points="26,37 32,37 30,31"/>"#,
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visual::envelope::parse_fig;
    use crate::visual::quality::analyze_svg;
    use image::{DynamicImage, ImageFormat};
    use std::io::Cursor;

    fn render_from_json(path: &Path, json_str: &str, lang: &str) -> Result<String, VisualError> {
        let fig = parse_fig(json_str.as_bytes())?;
        let opts = Options {
            lang: lang.to_owned(),
            primary_language: lang.to_owned(),
        };
        let bytes = render_scene(path, &fig, &opts)?;
        Ok(String::from_utf8(bytes).expect("utf-8 svg"))
    }

    #[test]
    fn physics_incline_renders_semantic_svg() {
        let src = r#"{
          "version": 1,
          "engine": "scene",
          "title": { "en": "Block on an Inclined Plane", "fr": "Bloc sur plan incliné" },
          "labels": {
            "vec-n": { "en": "Normal $\\vec{N}$", "fr": "Réaction normale $\\vec{N}$" }
          },
          "terms": {
            "vec-f": "static-friction"
          },
          "spec": {
            "bounds": [0, 0, 10, 6],
            "grid": true,
            "axes": true,
            "elements": [
              { "id": "ramp", "type": "incline", "points": [[1, 1], [8, 1], [8, 4.5]], "label": { "en": "Incline", "fr": "Plan" } },
              { "id": "blk", "type": "block", "x": 4.8, "y": 3.2, "w": 1.4, "h": 0.9, "rot": 26.5, "label": { "en": "$m$", "fr": "$m$" }, "tone": "focus" },
              { "id": "vec-g", "type": "vector", "from": [4.8, 3.2], "to": [4.8, 1.5], "label": { "en": "$m\\vec{g}$", "fr": "$m\\vec{g}$" }, "tone": "bad" },
              { "id": "vec-n", "type": "vector", "from": [4.8, 3.2], "to": [4.1, 4.6], "tone": "ok" },
              { "id": "vec-f", "type": "vector", "from": [4.8, 3.2], "to": [6.0, 3.8], "label": { "en": "$\\vec{f}$", "fr": "$\\vec{f}$" }, "tone": "warn", "dashed": true },
              { "id": "theta", "type": "angle", "vertex": [1, 1], "start_deg": 0, "end_deg": 26.5, "r": 1.1, "label": { "en": "$\\theta$", "fr": "$\\theta$" } },
              { "id": "sp", "type": "spring", "from": [5.5, 3.55], "to": [7.5, 4.55], "coils": 5 }
            ]
          }
        }"#;
        let svg = render_from_json(Path::new("incline.fig.json"), src, "fr").unwrap();
        for want in [
            r#"data-carrel-engine="scene""#,
            r#"data-carrel-theme="adaptive""#,
            "var(--diag-bg, #ffffff)",
            "Bloc sur plan incliné",
            r#"data-region="blk""#,
            r#"data-label-id="vec-n""#,
            "Réaction normale",
            r#"data-term="static-friction""#,
            r#"data-math="$\theta$""#,
            "<polygon",
            "<rect",
            "<path",
        ] {
            assert!(svg.contains(want), "missing {want:?} in:\n{svg}");
        }
        assert!(!svg.contains("data-scene-warning="));
        let metrics = analyze_svg(svg.as_bytes(), "scene", src);
        assert!(
            metrics.warnings.is_empty(),
            "warnings: {:?}",
            metrics.warnings
        );
    }

    #[test]
    fn physics_ray_optics_and_all_elements_render() {
        let src = r#"{
          "version": 1,
          "engine": "scene",
          "title": { "en": "Thin Convex Lens", "fr": "Lentille mince convergente" },
          "spec": {
            "mode": "physics",
            "bounds": [0, 0, 12, 6],
            "elements": [
              { "id": "L1", "type": "lens", "x": 6, "y": 3, "height": 4, "kind": "convex", "focal": 2, "label": { "en": "Lens" } },
              { "id": "L2", "type": "lens", "x": 11, "y": 3, "height": 3, "kind": "concave" },
              { "id": "M1", "type": "mirror", "x": 0.8, "y": 3, "height": 3, "kind": "flat" },
              { "id": "M2", "type": "mirror", "x": 1.4, "y": 3, "height": 2.5, "kind": "concave" },
              { "id": "obj", "type": "vector", "from": [2, 3], "to": [2, 4.5], "label": { "en": "Object $AB$" }, "tone": "cat-1" },
              { "id": "img", "type": "vector", "from": [10, 3], "to": [10, 1.5], "label": { "en": "Image $A'B'$" }, "tone": "cat-2" },
              { "id": "r1", "type": "ray", "points": [[2, 4.5], [6, 4.5], [10, 1.5]], "tone": "warn" },
              { "id": "r2", "type": "ray", "points": [[2, 4.5], [6, 3], [10, 1.5]], "tone": "warn", "dashed": true },
              { "id": "c1", "type": "circle", "x": 4, "y": 1.2, "r": 0.3, "label": { "en": "$q$" } },
              { "id": "cap", "type": "label", "x": 8, "y": 5.2, "label": { "en": "Real inverted" } }
            ]
          }
        }"#;
        let svg = render_from_json(Path::new("optics.fig.json"), src, "en").unwrap();
        for want in [
            "Thin Convex Lens",
            r#"data-region="L1""#,
            ">F<",
            ">F&#39;<",
            r#"data-region="r1""#,
            "<polyline",
            "Object AB",
            r#"data-math="Object $AB$""#,
            "Real inverted",
        ] {
            assert!(svg.contains(want), "missing {want:?}");
        }
    }

    #[test]
    fn circuit_schematic_relative_placement_and_ortho_wires() {
        let src = r#"{
          "version": 1,
          "engine": "scene",
          "title": { "en": "RC Low-Pass + Op-Amp Buffer", "fr": "Filtre RC passe-bas + suiveur" },
          "labels": { "r1": { "en": "$R_1$", "fr": "$R_1$" } },
          "terms": { "u1": "op-amp" },
          "spec": {
            "mode": "circuit",
            "components": [
              { "id": "vin", "type": "voltage-source", "x": 0, "y": 1, "label": { "en": "$V_{in}$" }, "value": "5 V" },
              { "id": "r1", "type": "resistor", "x": 1, "y": 0, "value": "10 kΩ", "tone": "focus" },
              { "id": "c1", "type": "capacitor", "x": 2, "y": 1, "rot": 90, "label": { "en": "$C_1$" }, "value": "100 nF" },
              { "id": "u1", "type": "opamp", "x": 3, "y": 0, "label": { "en": "U1" } },
              { "id": "g1", "type": "and-gate", "x": 5, "y": 0, "label": { "en": "AND" } },
              { "id": "gnd", "type": "ground", "x": 2, "y": 2 }
            ],
            "wires": [
              { "id": "w1", "points": [[0, 0], [1, 0], [2, 0], [3, 0]], "label": { "en": "$i(t)$" } },
              { "id": "w2", "points": [[2, 0], [2, 1], [2, 2]] }
            ],
            "nodes": [
              { "id": "n-vout", "x": 2, "y": 0, "label": { "en": "$V_{out}$" }, "tone": "ok" }
            ]
          }
        }"#;
        let svg = render_from_json(Path::new("rc-opamp.fig.json"), src, "en").unwrap();
        for want in [
            r#"data-carrel-engine="scene""#,
            r#"data-region="r1""#,
            r#"data-label-id="r1""#,
            "R_1 = 10 kΩ",
            r#"data-region="u1""#,
            r#"data-term="op-amp""#,
            r#"data-region="g1""#,
            r#"data-region="n-vout""#,
            "V_{out}",
            r#"paint-order="stroke""#,
        ] {
            assert!(svg.contains(want), "missing {want:?}");
        }

        let rel_src = r#"{
          "version": 1,
          "engine": "scene",
          "spec": {
            "mode": "circuit",
            "grid_size": 64,
            "components": [
              { "id": "u1", "type": "resistor", "x": 1, "y": 1 },
              { "id": "u2", "type": "capacitor", "at": { "relative_to": "u1", "side": "E" } },
              { "id": "u3", "type": "inductor", "at": { "relative_to": "u1", "side": "S" } },
              { "id": "u4", "type": "diode", "at": { "relative_to": "u1", "side": "W", "dx": -2 } },
              { "id": "u5", "type": "led", "at": { "relative_to": "u1", "side": "N", "dy": -1.5 } }
            ],
            "wires": [
              { "id": "wo", "points": [[0, 0], [2, 1]], "ortho": true }
            ]
          }
        }"#;
        let rel_svg = render_from_json(Path::new("rel.fig.json"), rel_src, "en").unwrap();
        for want in [
            r#"transform="translate(204.0 160.0) rotate(0)""#,
            r#"transform="translate(314.0 160.0) rotate(0)""#,
            r#"transform="translate(204.0 250.0) rotate(0)""#,
            r#"transform="translate(76.0 160.0) rotate(0)""#,
            r#"transform="translate(204.0 64.0) rotate(0)""#,
        ] {
            assert!(rel_svg.contains(want), "missing {want:?}");
        }

        let ortho_src = r#"{
          "version": 1,
          "engine": "scene",
          "spec": {
            "mode": "circuit",
            "components": [
              { "id": "r1", "type": "resistor", "x": 0, "y": 0 },
              { "id": "r2", "type": "resistor", "x": 2, "y": 1 }
            ],
            "wires": [
              { "id": "w1", "points": [[0, 0], [2, 1]], "ortho": true },
              { "id": "w2", "points": [[0, 1], [2, 0]], "routing": "ortho" }
            ]
          }
        }"#;
        let ortho_svg = render_from_json(Path::new("ortho.fig.json"), ortho_src, "en").unwrap();
        assert!(ortho_svg.contains(r#"points="76.0,64.0 204.0,64.0 204.0,128.0""#));
        assert!(ortho_svg.contains(r#"points="76.0,128.0 204.0,128.0 204.0,64.0""#));
    }

    #[test]
    fn validation_errors_match_contract() {
        let cases = [
            (
                r#"{"version":1,"engine":"scene","spec":{"mode":"chemistry","elements":[]}}"#,
                "unknown mode",
            ),
            (
                r#"{"version":1,"engine":"scene","spec":{"mode":"physics","elements":[]}}"#,
                "elements must not be empty",
            ),
            (
                r#"{"version":1,"engine":"scene","spec":{"mode":"physics","elements":[{"type":"blackhole"}]}}"#,
                "unknown element type",
            ),
            (
                r#"{"version":1,"engine":"scene","spec":{"mode":"physics","elements":[{"type":"block","anchor":"diagonal"}]}}"#,
                "invalid anchor",
            ),
            (
                r#"{"version":1,"engine":"scene","spec":{"mode":"circuit","components":[]}}"#,
                "components must not be empty",
            ),
            (
                r#"{"version":1,"engine":"scene","spec":{"mode":"circuit","components":[{"type":"flux-capacitor","x":0,"y":0}]}}"#,
                "unknown component type",
            ),
        ];
        for (src, want) in cases {
            let err = render_from_json(Path::new("bad.fig.json"), src, "en").unwrap_err();
            assert!(err.to_string().contains(want), "expected {want:?} in {err}");
        }
    }

    #[test]
    fn physics_image_embed_flip_raster_and_asset_fetcher() {
        let dir = tempfile::tempdir().unwrap();
        let svg_asset = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><defs><linearGradient id="g1"><stop offset="0" stop-color="#f00"/></linearGradient></defs><script>alert(1)</script><path onclick="bad()" fill="url(#g1)" xlink:href="#g1" d="M2 2h28v28H2z"/></svg>"##;
        std::fs::write(dir.path().join("car.svg"), svg_asset).unwrap();

        let mut png_bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(24, 16)
            .write_to(&mut png_bytes, ImageFormat::Png)
            .unwrap();
        std::fs::write(dir.path().join("photo.png"), png_bytes.into_inner()).unwrap();

        let fig_path = dir.path().join("img.fig.json");
        let spec = r#"{
          "version": 1,
          "engine": "scene",
          "spec": {
            "mode": "physics",
            "width": 400,
            "height": 220,
            "bounds": [0, 0, 8, 4],
            "elements": [
              { "id": "car", "type": "image", "x": 2, "y": 1, "w": 2, "h": 1.2, "anchor": "bottom", "src": "car.svg", "flip": "x" },
              { "id": "pic", "type": "image", "x": 4, "y": 2, "w": 1.5, "h": 1.0, "src": "photo.png" },
              { "id": "fetched", "type": "image", "x": 2, "y": 3, "w": 1.0, "h": 1.0, "asset": "illus:ball" },
              { "id": "missing", "type": "image", "x": 6, "y": 2, "w": 1.5, "h": 1.0, "src": "nope.svg" }
            ]
          }
        }"#;
        let fig = parse_fig(spec.as_bytes()).unwrap();
        let fetcher = |spec_str: &str| -> Result<Vec<u8>, String> {
            assert_eq!(spec_str, "illus:ball");
            Ok(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8"/></svg>"#.to_vec())
        };
        let out = String::from_utf8(
            render_scene_with(&fig_path, &fig, &Options::default(), Some(&fetcher)).unwrap(),
        )
        .unwrap();

        assert!(out.contains(r#"viewBox="0.00 0.00 32.00 32.00""#));
        assert!(out.contains(r#"id="scene-img-0-g1""#));
        assert!(out.contains(r#"url(#scene-img-0-g1)"#));
        assert!(out.contains(r##"href="#scene-img-0-g1""##));
        assert!(!out.contains("<script"));
        assert!(!out.contains("onclick="));
        assert!(out.contains("scale(-1 1)"));
        assert!(out.contains("data:image/png;base64,"));
        assert!(out.contains(r#"viewBox="0.00 0.00 24.00 24.00""#));
        assert!(out.contains(r#"data-scene-warning="image unavailable: missing""#));

        // Traversal path must be rejected.
        let escape_spec = r#"{
          "version": 1,
          "engine": "scene",
          "spec": {
            "mode": "physics",
            "elements": [
              { "id": "bad", "type": "image", "x": 1, "y": 1, "w": 1, "h": 1, "src": "../secret.svg" }
            ]
          }
        }"#;
        let escape_fig = parse_fig(escape_spec.as_bytes()).unwrap();
        assert!(render_scene(&fig_path, &escape_fig, &Options::default()).is_err());
    }
}
