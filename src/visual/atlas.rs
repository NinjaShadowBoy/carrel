//! Multi-crop atlas bundles plus embedded SVG/illustrated atlas renderer.

use super::VisualError;
use super::envelope::{Fig, Text, resolve_label, term_for};
use super::png::{CropBox, crop_with_box, parse_crop_box};
use super::theme::{
    ColorInk, ColorMuted, esc, math_attr, plain_math_fallback, semantic_attrs, svg_open, tone,
};
use super::util::base64_encode;
use super::{Options, atlas};
use crate::fsutil;
use image::GenericImageView;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::OnceLock;

#[derive(RustEmbed)]
#[folder = "atlases"]
struct EmbeddedAtlases;

const ATLAS_PLATE_W: f64 = 600.0;
const ATLAS_PLATE_H: f64 = 420.0;
const ATLAS_MIN_SIDE: f64 = 180.0;
const ATLAS_PAD: f64 = 28.0;
const ATLAS_GAP: f64 = 22.0;
const ATLAS_MAX_CHARS: usize = 26;
const ATLAS_MAX_LINES: usize = 3;

const FALLBACK_CATALOG: &[(&str, &str, &str)] = &[
    ("animal-cell", "Animal Cell", "Cell Biology"),
    (
        "cell-membrane",
        "Cell Membrane (Fluid Mosaic)",
        "Cell Biology",
    ),
    ("chloroplast", "Chloroplast", "Plant Biology"),
    (
        "digestive-system",
        "Human Digestive System",
        "Human Anatomy",
    ),
    (
        "dna-structure",
        "DNA Double Helix Structure",
        "Molecular Biology",
    ),
    (
        "human-brain",
        "Human Brain (Sagittal & Lobes)",
        "Neuroanatomy",
    ),
    (
        "human-heart",
        "Human Heart (Four Chambers)",
        "Cardiovascular Anatomy",
    ),
    ("mitochondrion", "Mitochondrion", "Cell Biology"),
    ("nephron", "Renal Nephron", "Renal Physiology"),
    ("neuron", "Multipolar Neuron", "Neurobiology"),
    ("plant-cell", "Plant Cell", "Plant Biology"),
    ("prokaryote-cell", "Prokaryotic Cell", "Microbiology"),
    (
        "respiratory-system",
        "Human Respiratory System",
        "Human Anatomy",
    ),
    ("sarcomere", "Muscle Sarcomere", "Muscle Physiology"),
    ("synapse", "Chemical Synapse", "Neurobiology"),
];

/// One named crop in an atlas bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasRegion {
    pub name: String,
    pub box_: CropBox,
}

impl AtlasRegion {
    pub fn new(name: impl Into<String>, box_arg: &str) -> Result<Self, VisualError> {
        Ok(Self {
            name: name.into(),
            box_: parse_crop_box(box_arg)?,
        })
    }
}

/// The cropped PNGs plus a small manifest Wave E can persist next to them.
#[derive(Clone, Debug)]
pub struct AtlasBundle {
    pub crops: Vec<(String, Vec<u8>, u32, u32)>,
}

impl AtlasBundle {
    pub fn manifest(&self) -> String {
        let rows: Vec<serde_json::Value> = self
            .crops
            .iter()
            .map(|(name, _, w, h)| {
                serde_json::json!({"name": name, "width": w, "height": h, "file": format!("{name}.png")})
            })
            .collect();
        serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_owned())
    }
}

/// Crop one source image into every requested region, keeping source order.
pub fn crop_atlas(bytes: &[u8], regions: &[AtlasRegion]) -> Result<AtlasBundle, VisualError> {
    let mut crops = Vec::with_capacity(regions.len());
    for region in regions {
        let (png, w, h, _) = crop_with_box(bytes, region.box_)?;
        crops.push((region.name.clone(), png, w, h));
    }
    Ok(AtlasBundle { crops })
}

#[derive(Clone, Debug, Serialize)]
pub struct AtlasCatalogEntry {
    pub id: String,
    pub title: String,
    pub category: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AtlasInfo {
    pub id: String,
    pub title: String,
    pub domain: String,
    pub regions: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct AtlasManifestEntry {
    id: String,
    #[allow(dead_code)]
    file: String,
    title: String,
    category: String,
    author: String,
    license: String,
    url: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct AtlasSpec {
    template: String,
    plate: String,
    source: String,
    highlights: Vec<AtlasHighlight>,
    callouts: Vec<AtlasCallout>,
    pins: Vec<AtlasPin>,
    dim_others: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct AtlasHighlight {
    region: String,
    tone: String,
    label: Text,
    detail: Text,
    term: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct AtlasCallout {
    region: String,
    id: String,
    label: Text,
    detail: Text,
    side: String,
    tone: String,
    term: String,
    x: Option<f64>,
    y: Option<f64>,
    target: Vec<f64>,
    anchor: Vec<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct AtlasPin {
    id: String,
    at: Vec<f64>,
    x: f64,
    y: f64,
    label: Text,
    detail: Text,
    tone: String,
    term: String,
    side: String,
}

#[derive(Clone, Copy, Debug)]
struct AtlasAnchor {
    x: f64,
    y: f64,
}

struct ParsedAtlas {
    inner: String,
    regions: Vec<String>,
    anchors: HashMap<String, AtlasAnchor>,
    fit_x: f64,
    fit_y: f64,
    fit_w: f64,
    fit_h: f64,
}

fn manifest() -> &'static (Vec<AtlasManifestEntry>, HashMap<String, AtlasManifestEntry>) {
    static CACHE: OnceLock<(Vec<AtlasManifestEntry>, HashMap<String, AtlasManifestEntry>)> =
        OnceLock::new();
    CACHE.get_or_init(|| {
        let mut list: Vec<AtlasManifestEntry> = EmbeddedAtlases::get("manifest.json")
            .and_then(|file| serde_json::from_slice(&file.data).ok())
            .unwrap_or_default();
        if list.is_empty() {
            for (id, title, domain) in FALLBACK_CATALOG {
                list.push(AtlasManifestEntry {
                    id: (*id).to_owned(),
                    title: (*title).to_owned(),
                    category: (*domain).to_owned(),
                    ..Default::default()
                });
            }
        }
        let mut index = HashMap::with_capacity(list.len());
        for entry in &list {
            index.insert(entry.id.clone(), entry.clone());
        }
        (list, index)
    })
}

fn manifest_entry(id: &str) -> Option<&'static AtlasManifestEntry> {
    manifest().1.get(id)
}

pub fn atlas_catalog() -> Vec<AtlasCatalogEntry> {
    let mut out = Vec::new();
    for e in &manifest().0 {
        let regions = load_atlas_template(&e.id)
            .map(|parsed| parsed.regions)
            .unwrap_or_default();
        out.push(AtlasCatalogEntry {
            id: e.id.clone(),
            title: e.title.clone(),
            category: e.category.clone(),
            author: e.author.clone(),
            license: e.license.clone(),
            url: e.url.clone(),
            regions,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn valid_atlas_ids() -> Vec<String> {
    let mut ids: Vec<String> = manifest().0.iter().map(|e| e.id.clone()).collect();
    ids.sort();
    ids
}

#[allow(dead_code)]
pub fn list_atlases() -> Vec<AtlasInfo> {
    let mut out = Vec::new();
    for &(id, title, domain) in FALLBACK_CATALOG {
        let regions = load_atlas_template(id)
            .map(|parsed| parsed.regions)
            .unwrap_or_default();
        out.push(AtlasInfo {
            id: id.to_owned(),
            title: title.to_owned(),
            domain: domain.to_owned(),
            regions,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn svg_inner(raw: &str) -> String {
    let text = crate::fsutil::strip_bom(raw.as_bytes());
    let s = String::from_utf8_lossy(text);
    let lower = s.to_ascii_lowercase();
    let start = if let Some(svg_idx) = lower.find("<svg") {
        s[svg_idx..].find('>').map_or(0, |gt| svg_idx + gt + 1)
    } else {
        0
    };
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
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(start) = lower.find(&needle) else {
            break;
        };
        let after = lower.as_bytes().get(start + needle.len()).copied();
        if !after.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            break;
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
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(start) = lower.find(&needle) else {
            break;
        };
        let name_end = lower[start + 1..]
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .map_or(out.len(), |i| start + 1 + i);
        let tag_name = out[start + 1..name_end].to_owned();
        out = strip_tag_block_ci(&out, &tag_name);
    }
    out
}

fn strip_prefixed_attrs_ci(input: &str, attr_prefix: &str) -> String {
    let mut out = input.to_owned();
    let needle = format!("{}:", attr_prefix.to_ascii_lowercase());
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(pos) = lower.find(&needle) else {
            break;
        };
        let ws_start = out[..pos]
            .rfind(|c: char| c.is_ascii_whitespace())
            .filter(|&ws| {
                out[ws + 1..pos]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
        let Some(ws_start) = ws_start else {
            break;
        };
        let Some(eq_rel) = out[pos..].find('=') else {
            break;
        };
        let mut cursor = pos + eq_rel + 1;
        while out
            .as_bytes()
            .get(cursor)
            .is_some_and(u8::is_ascii_whitespace)
        {
            cursor += 1;
        }
        let end = match out.as_bytes().get(cursor).copied() {
            Some(q @ (b'"' | b'\'')) => out[cursor + 1..]
                .find(q as char)
                .map_or(out.len(), |rel| cursor + 1 + rel + 1),
            _ => out[cursor..]
                .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
                .map_or(out.len(), |rel| cursor + rel),
        };
        out.replace_range(ws_start..end, "");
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

fn sanitize_atlas_svg(s: &str) -> String {
    let mut out = strip_delimited_ci(s, "<?", "?>");
    out = strip_tag_block_ci(&out, "metadata");
    out = strip_prefixed_elements_ci(&out, "sodipodi");
    out = strip_prefixed_elements_ci(&out, "inkscape");
    out = strip_prefixed_attrs_ci(&out, "sodipodi");
    out = strip_prefixed_attrs_ci(&out, "inkscape");
    out = replace_ci(&out, "xlink:href=", "href=");
    out = strip_tag_block_ci(&out, "script");
    out = strip_event_attrs_ci(&out);
    replace_ci(&out, "javascript:", "")
}

fn view_box_box(raw: &str) -> (f64, f64, f64, f64) {
    let Some(idx) = raw.find("viewBox") else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let rest = raw[idx + "viewBox".len()..].trim_start();
    let Some(rest) = rest.strip_prefix('=') else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix('"') else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let Some(end) = rest.find('"') else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let parts: Vec<&str> = rest[..end]
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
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

fn compute_fit_rect(src_w: f64, src_h: f64) -> (f64, f64, f64, f64, f64) {
    if src_w <= 0.0 || src_h <= 0.0 {
        return (0.0, 0.0, ATLAS_PLATE_W, ATLAS_PLATE_H, 1.0);
    }
    let s = (ATLAS_PLATE_W / src_w).min(ATLAS_PLATE_H / src_h);
    let fw = src_w * s;
    let fh = src_h * s;
    (
        (ATLAS_PLATE_W - fw) / 2.0,
        (ATLAS_PLATE_H - fh) / 2.0,
        fw,
        fh,
        s,
    )
}

fn fit_atlas_art(
    inner: &str,
    min_x: f64,
    min_y: f64,
    vb_w: f64,
    vb_h: f64,
) -> (String, f64, f64, f64, f64) {
    if inner.is_empty() {
        return (String::new(), 0.0, 0.0, ATLAS_PLATE_W, ATLAS_PLATE_H);
    }
    let (fx, fy, fw, fh, s) = compute_fit_rect(vb_w, vb_h);
    let tx = fx - min_x * s;
    let ty = fy - min_y * s;
    (
        format!(
            r#"<g class="atlas-art-fit" transform="translate({tx:.2} {ty:.2}) scale({s:.5})">{inner}</g>"#
        ),
        fx,
        fy,
        fw,
        fh,
    )
}

fn parse_tag_attrs(tag: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len()
            && !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b':')
        {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':' | b'.'))
        {
            i += 1;
        }
        if i == key_start || i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        let key = &tag[key_start..i];
        i += 1;
        if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            map.insert(key.to_owned(), tag[val_start..i].to_owned());
            if i < bytes.len() {
                i += 1;
            }
        }
    }
    map
}

fn visit_g_open_tags(inner: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut pos = 0;
    let bytes = inner.as_bytes();
    while let Some(rel) = inner[pos..].find("<g") {
        let start = pos + rel;
        let next = bytes.get(start + 2).copied();
        if !next.is_some_and(|b| b.is_ascii_whitespace() || b == b'>') {
            out.push_str(&inner[pos..start + 2]);
            pos = start + 2;
            continue;
        }
        let mut i = start + 2;
        let mut quote: Option<u8> = None;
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
            out.push_str(&inner[pos..]);
            return out;
        }
        let tag = &inner[start..=i];
        out.push_str(&inner[pos..start]);
        if let Some(replaced) = f(tag) {
            out.push_str(&replaced);
        } else {
            out.push_str(tag);
        }
        pos = i + 1;
    }
    out.push_str(&inner[pos..]);
    out
}

fn parse_atlas_anchors(inner: &str) -> (Vec<String>, HashMap<String, AtlasAnchor>) {
    let mut anchors = HashMap::new();
    let mut regions = Vec::new();
    let _ = visit_g_open_tags(inner, |tag| {
        let attrs = parse_tag_attrs(tag);
        let rid = attrs.get("id").filter(|s| !s.is_empty())?;
        let anch = attrs.get("data-anchor").filter(|s| !s.is_empty())?;
        let mut parts = anch.split(',');
        let (Some(xs), Some(ys), None) = (parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        let (Ok(x), Ok(y)) = (xs.trim().parse::<f64>(), ys.trim().parse::<f64>()) else {
            return None;
        };
        if !anchors.contains_key(rid.as_str()) {
            regions.push(rid.clone());
        }
        anchors.insert(rid.clone(), AtlasAnchor { x, y });
        None
    });
    (regions, anchors)
}

fn load_atlas_template(id: &str) -> Result<ParsedAtlas, VisualError> {
    let file = EmbeddedAtlases::get(&format!("{id}.svg")).ok_or_else(|| {
        VisualError::Invalid(format!(
            "unknown atlas template {id:?} (valid templates: {})",
            valid_atlas_ids().join(", ")
        ))
    })?;
    let raw = String::from_utf8_lossy(&file.data);
    let inner = svg_inner(&raw);
    let (regions, anchors) = parse_atlas_anchors(&inner);
    Ok(ParsedAtlas {
        inner,
        regions,
        anchors,
        fit_x: 0.0,
        fit_y: 0.0,
        fit_w: ATLAS_PLATE_W,
        fit_h: ATLAS_PLATE_H,
    })
}

fn load_custom_atlas(file_path: &Path, source: &str) -> Result<ParsedAtlas, VisualError> {
    let src = source.trim();
    let base = file_path.parent().unwrap_or_else(|| Path::new("."));
    let p = fsutil::safe_join(base, src)
        .map_err(|e| VisualError::Invalid(format!("atlas source {src:?}: {e}")))?;
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| format!(".{}", s.to_ascii_lowercase()))
        .unwrap_or_default();
    if !matches!(ext.as_str(), ".svg" | ".png" | ".jpg" | ".jpeg") {
        return Err(VisualError::Invalid(format!(
            "atlas source must be a .svg, .png, or .jpg file, got {ext:?}"
        )));
    }
    let bytes = std::fs::read(&p)
        .map_err(|e| VisualError::Invalid(format!("atlas source {src:?}: {e}")))?;
    let mut plate = ParsedAtlas {
        inner: String::new(),
        regions: Vec::new(),
        anchors: HashMap::new(),
        fit_x: 0.0,
        fit_y: 0.0,
        fit_w: ATLAS_PLATE_W,
        fit_h: ATLAS_PLATE_H,
    };
    let is_png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let is_jpg = bytes.starts_with(&[0xff, 0xd8, 0xff]);
    if ext == ".png" || is_png {
        if !is_png {
            return Err(VisualError::Invalid(format!(
                "atlas source {src:?} is not a PNG"
            )));
        }
        if let Ok(img) = image::load_from_memory(&bytes) {
            let (w, h) = img.dimensions();
            if w > 0 && h > 0 {
                let (fx, fy, fw, fh, _) = compute_fit_rect(f64::from(w), f64::from(h));
                plate.fit_x = fx;
                plate.fit_y = fy;
                plate.fit_w = fw;
                plate.fit_h = fh;
            }
        }
        plate.inner = format!(
            r#"<image href="data:image/png;base64,{}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" preserveAspectRatio="xMidYMid meet"/>"#,
            base64_encode(&bytes),
            plate.fit_x,
            plate.fit_y,
            plate.fit_w,
            plate.fit_h
        );
        return Ok(plate);
    }
    if ext == ".jpg" || ext == ".jpeg" || is_jpg {
        if let Ok(img) = image::load_from_memory(&bytes) {
            let (w, h) = img.dimensions();
            if w > 0 && h > 0 {
                let (fx, fy, fw, fh, _) = compute_fit_rect(f64::from(w), f64::from(h));
                plate.fit_x = fx;
                plate.fit_y = fy;
                plate.fit_w = fw;
                plate.fit_h = fh;
            }
        }
        plate.inner = format!(
            r#"<image href="data:image/jpeg;base64,{}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" preserveAspectRatio="xMidYMid meet"/>"#,
            base64_encode(&bytes),
            plate.fit_x,
            plate.fit_y,
            plate.fit_w,
            plate.fit_h
        );
        return Ok(plate);
    }
    let raw = String::from_utf8_lossy(&bytes);
    let (vx0, vy0, vw, vh) = view_box_box(&raw);
    let (inner, fx, fy, fw, fh) =
        fit_atlas_art(&sanitize_atlas_svg(&svg_inner(&raw)), vx0, vy0, vw, vh);
    plate.inner = inner;
    plate.fit_x = fx;
    plate.fit_y = fy;
    plate.fit_w = fw;
    plate.fit_h = fh;
    Ok(plate)
}

fn atlas_line_width(lines: &[String], font: f64) -> f64 {
    lines
        .iter()
        .map(|l| (l.chars().count() as f64) * font * 0.56)
        .fold(0.0, f64::max)
}

fn wrap_atlas_text(s: &str, max: usize, max_lines: usize) -> Vec<String> {
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let finish = |mut lines: Vec<String>| -> Vec<String> {
        if let Some(last) = lines.last_mut() {
            let mut chars: Vec<char> = last.chars().collect();
            if !chars.is_empty() {
                chars.pop();
                chars.push('…');
                *last = chars.into_iter().collect();
            }
        }
        lines
    };
    let mut lines = Vec::new();
    let mut cur = String::new();
    for mut word in words {
        while word.chars().count() > max {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= max_lines {
                    return finish(lines);
                }
            }
            let head: String = word.chars().take(max).collect();
            let byte_len = head.len();
            lines.push(head);
            if lines.len() >= max_lines {
                return finish(lines);
            }
            word = &word[byte_len..];
        }
        if word.is_empty() {
            continue;
        }
        if cur.is_empty() {
            cur = word.to_owned();
        } else if cur.chars().count() + 1 + word.chars().count() <= max {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            if lines.len() >= max_lines {
                return finish(lines);
            }
            cur = word.to_owned();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.truncate(max_lines);
    lines
}

fn slug_for_atlas(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in s.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

fn normalized_xy(v: &[f64]) -> Option<(f64, f64)> {
    (v.len() >= 2).then(|| (v[0], v[1]))
}

fn clamp_unit(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

fn is_remote_atlas_source(src: &str) -> bool {
    let lower = src.trim().to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || [
            "wiki:", "servier:", "bio:", "med:", "illus:", "tech:", "ui:", "infra:", "geo:",
            "elec:",
        ]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

/// "right-atrium" reads "Right atrium" when nobody named the part.
fn part_name(region: &str) -> String {
    let plain = region.replace('-', " ");
    let mut chars = plain.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

/// The site a picture comes from; the full address stays in `credits`.
fn credit_site(url: &str) -> &str {
    let site = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or_default();
    if url.contains("bioicons") {
        "bioicons.com"
    } else {
        site.trim_start_matches("www.")
    }
}

fn format_credit_entry(c: &super::envelope::Credit) -> String {
    let author = c
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&c.asset);
    let mut line = format!("Illustration: {author}");
    if let Some(license) = c.license.as_deref().filter(|s| !s.is_empty()) {
        line.push_str(" · ");
        line.push_str(license);
    }
    if let Some(url) = c.url.as_deref().filter(|s| !s.is_empty()) {
        line.push_str(" · ");
        line.push_str(credit_site(url));
    }
    line
}

fn atlas_credits(fig: &Fig, template_id: &str) -> String {
    let mut parts = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |raw: String| {
        let trimmed = raw.trim().to_owned();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            parts.push(trimmed);
        }
    };
    for c in &fig.credits {
        add(format_credit_entry(c));
    }
    let mut add_attr = |author: &str, license: &str, url: &str| {
        let author = author.trim();
        let license = license.trim();
        if author.is_empty() || license.is_empty() || license.eq_ignore_ascii_case("CC0") {
            return;
        }
        let mut line = format!("Illustration: {author} · {license}");
        if !url.is_empty() {
            line.push_str(" · ");
            line.push_str(credit_site(url));
        }
        add(line);
    };
    if let Some(entry) = manifest_entry(template_id) {
        add_attr(&entry.author, &entry.license, &entry.url);
    }
    parts.join("; ")
}

/// Compiles a `.fig.json` with `engine: "atlas"` into a semantic SVG.
pub fn render_atlas(file_path: &Path, fig: &Fig, opts: &Options) -> Result<Vec<u8>, VisualError> {
    let mut spec: AtlasSpec = serde_json::from_value(fig.spec.clone())
        .map_err(|e| VisualError::Invalid(format!("atlas spec: {e}")))?;
    spec.template = spec.template.trim().to_ascii_lowercase();
    let plate = spec.plate.trim().to_owned();
    if spec.template.is_empty() && !plate.is_empty() {
        let lp = plate.to_ascii_lowercase();
        if lp.ends_with(".svg")
            || lp.ends_with(".png")
            || lp.ends_with(".jpg")
            || lp.ends_with(".jpeg")
            || lp.contains(':')
        {
            spec.source = plate;
        } else {
            spec.template = plate;
        }
    }
    let mut fetched_credit: Option<super::envelope::Credit> = None;
    let src = spec.source.trim().to_owned();
    if !src.is_empty() {
        let lower_src = src.to_ascii_lowercase();
        for prefix in ["bio:", "servier:", "med:"] {
            if let Some(rest) = lower_src.strip_prefix(prefix) {
                let id = format!("bio-{}", slug_for_atlas(rest));
                if manifest_entry(&id).is_some() {
                    spec.template = id;
                    spec.source.clear();
                }
                break;
            }
        }
        if !spec.source.is_empty() && is_remote_atlas_source(&src) {
            let ext = Path::new(&src)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| format!(".{}", s.to_ascii_lowercase()))
                .filter(|e| matches!(e.as_str(), ".svg" | ".png" | ".jpg" | ".jpeg"))
                .unwrap_or_else(|| ".svg".to_owned());
            let mut rel = format!("assets/atlas-{}{}", slug_for_atlas(&src), ext);
            let base = file_path.parent().unwrap_or_else(|| Path::new("."));
            let cache = crate::config::config_dir().join("tools").join("icons");
            if let Ok(abs_out) = fsutil::safe_join(base, &rel) {
                if !abs_out.exists() {
                    let res = match crate::assets::fetch(&cache, &src, &abs_out, 0) {
                        Ok(res) => Ok(res),
                        Err(err) if err.contains(".png") => {
                            rel = format!("assets/atlas-{}.png", slug_for_atlas(&src));
                            let png_out = fsutil::safe_join(base, &rel).map_err(|e| {
                                VisualError::Invalid(format!("atlas source {src:?}: {e}"))
                            })?;
                            if png_out.exists() {
                                Ok(crate::assets::FetchResult {
                                    path: png_out.to_string_lossy().into_owned(),
                                    description: String::new(),
                                    credit: None,
                                })
                            } else {
                                crate::assets::fetch(&cache, &src, &png_out, 0)
                            }
                        }
                        Err(err) => Err(err),
                    }
                    .map_err(|e| VisualError::Invalid(format!("atlas source {src:?}: {e}")))?;
                    fetched_credit = res.credit;
                }
                fetched_credit = super::source::picture_credit(
                    &base.join("assets"),
                    &format!("atlas-{}", slug_for_atlas(&src)),
                    &src,
                    fetched_credit,
                );
                spec.source = rel;
            }
        }
    }
    if spec.template.is_empty() {
        if spec.source.trim().is_empty() {
            return Err(VisualError::Invalid(format!(
                "atlas spec: template is required (valid templates: {})",
                valid_atlas_ids().join(", ")
            )));
        }
        spec.template = "custom".to_owned();
    }
    for p in &spec.pins {
        let (x, y) = normalized_xy(&p.at).unwrap_or((p.x, p.y));
        spec.callouts.push(AtlasCallout {
            region: p.id.clone(),
            id: p.id.clone(),
            label: p.label.clone(),
            detail: p.detail.clone(),
            tone: p.tone.clone(),
            term: p.term.clone(),
            side: p.side.clone(),
            x: Some(x),
            y: Some(y),
            target: Vec::new(),
            anchor: Vec::new(),
        });
    }
    for c in &mut spec.callouts {
        if (c.x.is_none() || c.y.is_none())
            && let Some((x, y)) = normalized_xy(&c.target).or_else(|| normalized_xy(&c.anchor))
        {
            c.x = Some(x);
            c.y = Some(y);
        }
    }

    let tpl = if !spec.source.trim().is_empty() {
        load_custom_atlas(file_path, &spec.source)?
    } else {
        load_atlas_template(&spec.template)?
    };

    let mut highlight_map: HashMap<&str, &AtlasHighlight> =
        HashMap::with_capacity(spec.highlights.len());
    for h in &spec.highlights {
        if !tpl.anchors.contains_key(h.region.as_str()) {
            return Err(VisualError::Invalid(format!(
                "atlas {:?}: unknown highlight region {:?} (valid regions: {})",
                spec.template,
                h.region,
                tpl.regions.join(", ")
            )));
        }
        highlight_map.insert(&h.region, h);
    }
    for c in &spec.callouts {
        if c.x.is_some() && c.y.is_some() {
            continue;
        }
        if !tpl.anchors.contains_key(c.region.as_str()) {
            return Err(VisualError::Invalid(format!(
                "atlas {:?}: unknown callout region {:?} (valid regions: {})",
                spec.template,
                c.region,
                tpl.regions.join(", ")
            )));
        }
    }

    let effective_callouts: Vec<AtlasCallout> = if !spec.callouts.is_empty() {
        spec.callouts.clone()
    } else if !spec.highlights.is_empty() {
        spec.highlights
            .iter()
            .map(|h| AtlasCallout {
                region: h.region.clone(),
                id: h.region.clone(),
                label: h.label.clone(),
                detail: h.detail.clone(),
                tone: h.tone.clone(),
                term: h.term.clone(),
                ..Default::default()
            })
            .collect()
    } else if !fig.labels.is_empty() {
        tpl.regions
            .iter()
            .filter(|rid| fig.labels.contains_key(rid.as_str()))
            .map(|rid| AtlasCallout {
                region: rid.clone(),
                id: rid.clone(),
                ..Default::default()
            })
            .collect()
    } else {
        // A plate without a single label explains nothing: name every part.
        tpl.regions
            .iter()
            .map(|rid| AtlasCallout {
                region: rid.clone(),
                id: rid.clone(),
                ..Default::default()
            })
            .collect()
    };
    let mut warnings = Vec::new();
    if spec.callouts.is_empty() && spec.highlights.is_empty() && fig.labels.is_empty() {
        if !tpl.regions.is_empty() {
            warnings.push(
                "no callouts: every part got its plain English name; add callouts for the parts the lesson explains, in the lesson's words"
                    .to_owned(),
            );
        } else if !tpl.inner.contains("<text") && !tpl.inner.contains("<image") {
            warnings.push(
                "no pins: if the picture has no readable labels of its own, pin the parts the lesson names"
                    .to_owned(),
            );
        }
    }

    struct PlacedCallout {
        label_lines: Vec<String>,
        detail_lines: Vec<String>,
        attrs: String,
        tone_fill: String,
        tone_stroke: String,
        anchor_x: f64,
        anchor_y: f64,
        label_y: f64,
        max_w: f64,
        block_h: f64,
    }

    let (fit_x, _fit_y, fit_w, fit_h) = if tpl.fit_w > 0.0 && tpl.fit_h > 0.0 {
        (tpl.fit_x, tpl.fit_y, tpl.fit_w, tpl.fit_h)
    } else {
        (0.0, 0.0, ATLAS_PLATE_W, ATLAS_PLATE_H)
    };
    const ATLAS_TOP_Y: f64 = 42.0;
    let lang = if opts.lang.is_empty() {
        "en"
    } else {
        opts.lang.as_str()
    };

    let mut left_items = Vec::new();
    let mut right_items = Vec::new();
    for c in &effective_callouts {
        let anch = match (c.x, c.y) {
            (Some(x), Some(y)) => AtlasAnchor {
                x: fit_x + clamp_unit(x) * fit_w,
                y: tpl.fit_y + clamp_unit(y) * fit_h,
            },
            _ => tpl.anchors[&c.region],
        };
        let id = if c.id.is_empty() { &c.region } else { &c.id };
        let mut label_text = resolve_label(fig, id, &c.label, lang);
        if label_text == c.region {
            label_text = part_name(&c.region);
        }
        let detail_text = if !c.detail.is_empty() {
            c.detail.resolve(lang, "en")
        } else {
            String::new()
        };
        let term_owned = {
            let t = term_for(fig, id, &c.term);
            if t.is_empty() {
                term_for(fig, &c.region, "")
            } else {
                t
            }
        };
        let tone_name = if !c.tone.is_empty() {
            c.tone.as_str()
        } else if let Some(h) = highlight_map.get(c.region.as_str())
            && !h.tone.is_empty()
        {
            h.tone.as_str()
        } else {
            "focus"
        };
        let ts = tone(tone_name);
        let label_lines = wrap_atlas_text(
            &plain_math_fallback(&label_text),
            ATLAS_MAX_CHARS,
            ATLAS_MAX_LINES,
        );
        let detail_lines = wrap_atlas_text(&detail_text, ATLAS_MAX_CHARS, ATLAS_MAX_LINES);
        let max_w = atlas_line_width(&label_lines, 12.0).max(atlas_line_width(&detail_lines, 10.5));
        let block_h = (label_lines.len() as f64) * 14.4 + (detail_lines.len() as f64) * 12.6 + 4.0;
        let pc = PlacedCallout {
            label_lines,
            detail_lines,
            attrs: semantic_attrs(id, "", &term_owned, &label_text),
            tone_fill: ts.fill,
            tone_stroke: ts.stroke,
            anchor_x: anch.x,
            anchor_y: anch.y,
            label_y: 0.0,
            max_w,
            block_h,
        };
        let side = c.side.trim().to_ascii_lowercase();
        if side == "left" || (side.is_empty() && anch.x < fit_x + fit_w / 2.0) {
            left_items.push(pc);
        } else {
            right_items.push(pc);
        }
    }

    left_items.sort_by(|a, b| a.anchor_y.total_cmp(&b.anchor_y));
    right_items.sort_by(|a, b| a.anchor_y.total_cmp(&b.anchor_y));

    let distribute_y = |items: &mut [PlacedCallout]| -> f64 {
        if items.is_empty() {
            return 0.0;
        }
        let mut prev_y = 64.0 - 36.0;
        for i in 0..items.len() {
            let mut y = (ATLAS_TOP_Y + items[i].anchor_y).max(64.0);
            if i > 0 {
                let spacing = (items[i - 1].block_h + 8.0).max(36.0);
                if y < prev_y + spacing {
                    y = prev_y + spacing;
                }
            }
            items[i].label_y = y;
            prev_y = y;
        }
        prev_y
    };
    let max_left_y = distribute_y(&mut left_items);
    let max_right_y = distribute_y(&mut right_items);

    let side_margin = |items: &[PlacedCallout]| -> f64 {
        if items.is_empty() {
            24.0
        } else {
            items
                .iter()
                .map(|it| it.max_w + ATLAS_PAD + ATLAS_GAP)
                .fold(ATLAS_MIN_SIDE, f64::max)
        }
    };
    let left_margin = side_margin(&left_items);
    let right_margin = side_margin(&right_items);
    let (plate_offset_x, effective_plate_w) =
        if left_items.is_empty() && right_items.is_empty() && fit_w < ATLAS_PLATE_W - 40.0 {
            (-fit_x, fit_w)
        } else {
            (0.0, ATLAS_PLATE_W)
        };
    let canvas_w = left_margin + effective_plate_w + right_margin;
    let atlas_x = left_margin + plate_offset_x;
    let label_x_left = left_margin - ATLAS_GAP;
    let label_x_right = canvas_w - right_margin + ATLAS_GAP;

    let mut credit_line = atlas_credits(fig, &spec.template);
    if let Some(credit) = &fetched_credit {
        let extra = format_credit_entry(credit);
        if credit_line.is_empty() {
            credit_line = extra;
        } else if !credit_line.contains(&extra) {
            credit_line.push_str("  |  ");
            credit_line.push_str(&extra);
        }
    }
    let credit_max = (((canvas_w - 20.0) / (10.0 * 0.56)) as usize).max(40);
    let credit_lines = wrap_atlas_text(&credit_line, credit_max, 8);
    let mut canvas_h = 480.0_f64.max(max_left_y.max(max_right_y) + 32.0);
    if !credit_lines.is_empty() {
        canvas_h += 12.0 + (credit_lines.len() as f64) * 12.0;
    }

    let transformed = visit_g_open_tags(&tpl.inner, |tag| {
        let attrs = parse_tag_attrs(tag);
        let rid = attrs.get("id")?.as_str();
        let anch = attrs.get("data-anchor")?;
        if rid.is_empty() || anch.is_empty() {
            return None;
        }
        let mut extra = format!(r#" data-region="{}""#, esc(rid));
        let mut term = term_for(fig, rid, "");
        if let Some(h) = highlight_map.get(rid)
            && !h.term.is_empty()
        {
            term = h.term.clone();
        }
        if !term.is_empty() {
            let _ = write!(extra, r#" data-term="{}""#, esc(&term));
        }
        if highlight_map.contains_key(rid) {
            extra.push_str(r#" filter="url(#atlas-hl-glow)""#);
        } else if spec.dim_others && !spec.highlights.is_empty() {
            extra.push_str(r#" opacity="0.32""#);
        }
        Some(format!("{}{}>", &tag[..tag.len() - 1], extra))
    });

    let mut out = svg_open(canvas_w, canvas_h, "atlas", true);
    out.push_str("\n<defs>\n");
    out.push_str(r#"  <filter id="atlas-hl-glow" x="-12%" y="-12%" width="124%" height="124%"><feDropShadow dx="0" dy="0" stdDeviation="3" flood-color="var(--diag-accent, #2563eb)" flood-opacity="0.45"/></filter>"#);
    out.push_str("\n</defs>\n");
    if !spec.highlights.is_empty() {
        out.push_str("<style>\n");
        for h in &spec.highlights {
            let ts = tone(if h.tone.is_empty() { "focus" } else { &h.tone });
            let r = esc(&h.region);
            let _ = writeln!(
                out,
                "  g[data-region=\"{r}\"] path, g[data-region=\"{r}\"] ellipse, g[data-region=\"{r}\"] circle, g[data-region=\"{r}\"] rect, g[data-region=\"{r}\"] polygon {{ stroke: {}; stroke-width: 3.2px; }}",
                ts.stroke
            );
        }
        out.push_str("</style>\n");
    }
    if !fig.title.is_empty() {
        let title = fig.title.resolve(lang, "en");
        let _ = writeln!(
            out,
            r#"<text x="{:.1}" y="26" text-anchor="middle" font-size="15" font-weight="650" fill="{}"{}>{}</text>"#,
            canvas_w / 2.0,
            ColorInk,
            math_attr(&title),
            esc(&plain_math_fallback(&title))
        );
    }
    let _ = writeln!(
        out,
        r#"<g class="atlas-canvas" transform="translate({atlas_x:.1}, {ATLAS_TOP_Y:.0})">"#
    );
    out.push_str(&transformed);
    out.push_str("\n</g>\n<g class=\"atlas-callouts\">\n");
    let mut render_side = |items: &[PlacedCallout], is_left: bool| {
        let label_x = if is_left { label_x_left } else { label_x_right };
        for it in items {
            let ax = atlas_x + it.anchor_x;
            let ay = ATLAS_TOP_Y + it.anchor_y;
            let (knee_x, text_anchor, poly_start) = if is_left {
                (label_x + 10.0, "end", label_x + 4.0)
            } else {
                (label_x - 10.0, "start", label_x - 4.0)
            };
            let _ = writeln!(
                out,
                r#"  <polyline points="{poly_start:.1},{:.1} {knee_x:.1},{:.1} {ax:.1},{ay:.1}" fill="none" stroke="{}" stroke-width="1.5" stroke-linejoin="round"/>"#,
                it.label_y - 4.0,
                it.label_y - 4.0,
                it.tone_stroke
            );
            let _ = writeln!(
                out,
                r#"  <circle cx="{ax:.1}" cy="{ay:.1}" r="3.8" fill="{}" stroke="{}" stroke-width="1.8"/>"#,
                it.tone_fill, it.tone_stroke
            );
            let _ = write!(
                out,
                r#"  <text x="{label_x:.1}" y="{:.1}" text-anchor="{text_anchor}" font-size="12" font-weight="600" fill="{}"{}>"#,
                it.label_y, ColorInk, it.attrs
            );
            for (i, line) in it.label_lines.iter().enumerate() {
                if i == 0 {
                    out.push_str(&esc(line));
                } else {
                    let _ = write!(
                        out,
                        r#"<tspan x="{label_x:.1}" dy="1.2em">{}</tspan>"#,
                        esc(line)
                    );
                }
            }
            out.push_str("</text>\n");
            if !it.detail_lines.is_empty() {
                let _ = write!(
                    out,
                    r#"  <text x="{label_x:.1}" y="{:.1}" text-anchor="{text_anchor}" font-size="10.5" fill="{}">"#,
                    it.label_y + 14.0,
                    ColorMuted
                );
                for (i, line) in it.detail_lines.iter().enumerate() {
                    if i == 0 {
                        out.push_str(&esc(line));
                    } else {
                        let _ = write!(
                            out,
                            r#"<tspan x="{label_x:.1}" dy="1.2em">{}</tspan>"#,
                            esc(line)
                        );
                    }
                }
                out.push_str("</text>\n");
            }
        }
    };
    render_side(&left_items, true);
    render_side(&right_items, false);
    out.push_str("</g>\n");
    if !credit_lines.is_empty() {
        let y = canvas_h - 8.0 - ((credit_lines.len() - 1) as f64) * 12.0;
        let _ = write!(
            out,
            r#"<text class="credit" x="8" y="{y:.1}" text-anchor="start" font-size="10" fill="{ColorMuted}">"#
        );
        for (i, line) in credit_lines.iter().enumerate() {
            if i == 0 {
                out.push_str(&esc(line));
            } else {
                let _ = write!(out, r#"<tspan x="8" dy="1.2em">{}</tspan>"#, esc(line));
            }
        }
        out.push_str("</text>\n");
    }
    out.push_str("</svg>\n");
    Ok(super::source::with_warnings(out, &warnings).into_bytes())
}

pub fn atlas_guide_catalog() -> String {
    let mut out = String::from("\nBundled atlas plates (use spec.template = \"<id>\"):\n");
    for entry in atlas::atlas_catalog() {
        if entry.regions.is_empty() {
            let _ = writeln!(out, "- {} — {} ({})", entry.id, entry.title, entry.category);
        } else {
            let _ = writeln!(
                out,
                "- {} — {} ({}) regions: {}",
                entry.id,
                entry.title,
                entry.category,
                entry.regions.join(", ")
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat};
    use std::io::Cursor;

    #[test]
    fn atlas_crops_each_region() {
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(100, 80)
            .write_to(&mut buf, ImageFormat::Png)
            .unwrap();
        let regions = vec![
            AtlasRegion::new("left", "0,0,0.5,1").unwrap(),
            AtlasRegion::new("right", "0.5,0,0.5,1").unwrap(),
        ];
        let bundle = crop_atlas(&buf.into_inner(), &regions).unwrap();
        assert_eq!(bundle.crops.len(), 2);
        assert_eq!((bundle.crops[0].2, bundle.crops[0].3), (50, 80));
        assert_eq!((bundle.crops[1].2, bundle.crops[1].3), (50, 80));
        assert!(bundle.manifest().contains("\"name\": \"left\""));
    }

    #[test]
    fn embedded_atlases_load_and_render_semantic_svg() {
        let ids = valid_atlas_ids();
        assert!(ids.len() >= 15);
        assert!(ids.iter().any(|id| id == "animal-cell"));
        assert!(ids.iter().any(|id| id == "human-heart"));

        let catalog = atlas_catalog();
        assert!(catalog.len() >= 15);
        let heart = catalog.iter().find(|e| e.id == "human-heart").unwrap();
        assert!(!heart.regions.is_empty());
        let first_region = &heart.regions[0];

        let fig = super::super::envelope::parse_fig(
            format!(
                r#"{{
                    "version": 1,
                    "engine": "atlas",
                    "title": {{"en": "Heart"}},
                    "labels": {{"{first_region}": {{"en": "Selected chamber"}}}},
                    "spec": {{
                        "template": "human-heart",
                        "dim_others": true,
                        "highlights": [{{"region": "{first_region}", "tone": "focus"}}],
                        "callouts": [{{"region": "{first_region}", "detail": {{"en": "Pump"}}}}]
                    }}
                }}"#
            )
            .as_bytes(),
        )
        .unwrap();

        let svg = String::from_utf8(
            render_atlas(Path::new("heart.fig.json"), &fig, &Options::default()).unwrap(),
        )
        .unwrap();
        assert!(svg.contains(r#"data-carrel-engine="atlas""#));
        assert!(svg.contains("data-region="));
        assert!(svg.contains("atlas-hl-glow"));
        assert!(svg.contains("Selected chamber"));
    }

    #[test]
    fn a_plate_is_never_drawn_without_labels() {
        let draw = |json: &str| {
            let fig = super::super::envelope::parse_fig(json.as_bytes()).unwrap();
            String::from_utf8(
                render_atlas(Path::new("x.fig.json"), &fig, &Options::default()).unwrap(),
            )
            .unwrap()
        };
        let bare = draw(r#"{"version":1,"engine":"atlas","spec":{"template":"human-heart"}}"#);
        assert!(bare.contains(">Right atrium</text>"));
        assert!(bare.contains("data-scene-warning=\"no callouts"));
        let named = draw(
            r#"{"version":1,"engine":"atlas","spec":{"template":"human-heart","callouts":[{"region":"aorta","label":{"en":"To the body"}}]}}"#,
        );
        assert!(named.contains("To the body"));
        assert!(!named.contains("Right atrium") && !named.contains("data-scene-warning"));
        let picture = draw(r#"{"version":1,"engine":"atlas","spec":{"template":"bio-heart"}}"#);
        assert!(picture.contains("data-scene-warning=\"no pins"));
        assert!(!picture.contains("githubusercontent"));
    }

    #[test]
    fn render_atlas_rejects_unknown_template_and_region() {
        let bad_tpl = super::super::envelope::parse_fig(
            br#"{"version":1,"engine":"atlas","spec":{"template":"no-such-atlas"}}"#,
        )
        .unwrap();
        assert!(render_atlas(Path::new("x.fig.json"), &bad_tpl, &Options::default()).is_err());

        let bad_region = super::super::envelope::parse_fig(
            br#"{"version":1,"engine":"atlas","spec":{"template":"human-heart","highlights":[{"region":"no-such-region"}]}}"#,
        )
        .unwrap();
        assert!(render_atlas(Path::new("x.fig.json"), &bad_region, &Options::default()).is_err());
    }
}
