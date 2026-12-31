//! Unified multi-domain SVG asset registry.
//!
//! Port of Go's `internal/assets` package (`assets.go`, `elec_symbols.go`, `illus.go`):
//! - Offline electrical symbols (`elec:*`)
//! - Iconify open-licensed illustrations (`illus:*`) with allowlisted sets & aliases
//! - Remote packs (`tech`, `ui`, `bio`, `med`, `servier`, `infra`, `geo`, `wiki`) and `https://`
//! - 30-day cached indexes, SVG normalization/sanitization, tinting, resizing, and credits

use crate::fsutil;
use crate::icons::{self, HttpGet};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use ureq::Agent;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Credit {
    #[serde(default)]
    pub asset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Default edge size (in px) for fetched SVG assets.
pub const DEFAULT_SIZE: i32 = 48;

const MAX_BYTES: usize = 4 << 20;
const CACHE_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

const QUERY_ESCAPE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// One ranked search result across asset packs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetMatch {
    pub spec: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
}

/// Summary of a completed `fetch` call.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FetchResult {
    pub path: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<Credit>,
}

#[derive(Clone, Debug)]
struct Endpoints {
    lucide_index: String,
    lucide_base: String,
    bioicons_index: String,
    bioicons_base: String,
    servier_search: String,
    servier_base: String,
    wiki_api: String,
    infra_index: String,
    infra_base: String,
    healthicons_index: String,
    healthicons_base: String,
    weather_index: String,
    weather_base: String,
    maki_index: String,
    maki_base: String,
    illus_search: String,
    illus_svg: String,
    illus_collections: String,
    logos_index: String,
    wikidata_api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            lucide_index:
                "https://data.jsdelivr.com/v1/packages/npm/lucide-static@0.511.0?structure=flat"
                    .to_owned(),
            lucide_base: "https://cdn.jsdelivr.net/npm/lucide-static@0.511.0/icons".to_owned(),
            bioicons_index:
                "https://raw.githubusercontent.com/duerrsimon/bioicons/main/static/icons/icons.json"
                    .to_owned(),
            bioicons_base:
                "https://raw.githubusercontent.com/duerrsimon/bioicons/main/static/icons"
                    .to_owned(),
            servier_search: "https://smart.servier.com/?s=".to_owned(),
            servier_base: "https://smart.servier.com/".to_owned(),
            wiki_api: "https://commons.wikimedia.org/w/api.php".to_owned(),
            infra_index:
                "https://raw.githubusercontent.com/tf2d2/terrastruct-icons/main/output/icons.csv"
                    .to_owned(),
            infra_base: "https://icons.terrastruct.com/".to_owned(),
            healthicons_index:
                "https://raw.githubusercontent.com/resolvetosavelives/healthicons/main/public/icons/meta-data.json"
                    .to_owned(),
            healthicons_base:
                "https://raw.githubusercontent.com/resolvetosavelives/healthicons/main/public/icons/svg/outline"
                    .to_owned(),
            weather_index:
                "https://data.jsdelivr.net/v1/packages/npm/weather-icons@2.0.12?structure=flat"
                    .to_owned(),
            weather_base: "https://cdn.jsdelivr.net/npm/weather-icons@2.0.12/svg".to_owned(),
            maki_index:
                "https://data.jsdelivr.net/v1/packages/npm/@mapbox/maki@8.2.0?structure=flat"
                    .to_owned(),
            maki_base: "https://raw.githubusercontent.com/mapbox/maki/main/icons".to_owned(),
            illus_search: "https://api.iconify.design/search".to_owned(),
            illus_svg: "https://api.iconify.design".to_owned(),
            illus_collections: "https://api.iconify.design/collections".to_owned(),
            logos_index: "https://api.iconify.design/collection?prefix=logos".to_owned(),
            wikidata_api: "https://www.wikidata.org/w/api.php".to_owned(),
        }
    }
}

// ---------------------------------------------------------------------------
// Built-in electrical engineering symbols (CC0, IEC/IEEE)
// ---------------------------------------------------------------------------

struct ElecSymbol {
    slug: &'static str,
    title: &'static str,
    tags: &'static [&'static str],
    svg: &'static str,
}

const ELEC_SYMBOLS: &[ElecSymbol] = &[
    ElecSymbol {
        slug: "resistor",
        title: "Resistor (IEC)",
        tags: &["ohm", "impedance", "load", "r"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="24" x2="12" y2="24"/><rect x="12" y="17" width="24" height="14"/><line x1="36" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "capacitor",
        title: "Capacitor",
        tags: &["farad", "cap", "c", "filter"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><line x1="2" y1="24" x2="20" y2="24"/><line x1="20" y1="11" x2="20" y2="37"/><line x1="28" y1="11" x2="28" y2="37"/><line x1="28" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "inductor",
        title: "Inductor / Coil",
        tags: &["henry", "coil", "choke", "l"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><line x1="2" y1="26" x2="9" y2="26"/><path d="M9 26a5 5 0 0 1 10 0a5 5 0 0 1 10 0a5 5 0 0 1 10 0"/><line x1="39" y1="26" x2="46" y2="26"/></svg>"#,
    },
    ElecSymbol {
        slug: "diode",
        title: "Diode",
        tags: &["rectifier", "pn", "semiconductor"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="24" x2="15" y2="24"/><polygon points="15,13 15,35 33,24"/><line x1="33" y1="13" x2="33" y2="35"/><line x1="33" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "led",
        title: "Light-Emitting Diode (LED)",
        tags: &["diode", "light", "opto"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="28" x2="14" y2="28"/><polygon points="14,18 14,38 30,28"/><line x1="30" y1="18" x2="30" y2="38"/><line x1="30" y1="28" x2="46" y2="28"/><line x1="24" y1="14" x2="31" y2="7"/><polyline points="26,7 31,7 31,12"/><line x1="31" y1="17" x2="38" y2="10"/><polyline points="33,10 38,10 38,15"/></svg>"#,
    },
    ElecSymbol {
        slug: "ground",
        title: "Earth / Ground",
        tags: &["gnd", "earth", "reference", "0v"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><line x1="24" y1="6" x2="24" y2="24"/><line x1="10" y1="24" x2="38" y2="24"/><line x1="15" y1="31" x2="33" y2="31"/><line x1="20" y1="38" x2="28" y2="38"/></svg>"#,
    },
    ElecSymbol {
        slug: "voltage-source",
        title: "DC Voltage Source",
        tags: &["vcc", "vdd", "supply", "emf", "power"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><line x1="24" y1="2" x2="24" y2="10"/><circle cx="24" cy="24" r="14"/><line x1="24" y1="38" x2="24" y2="46"/><line x1="24" y1="15" x2="24" y2="21"/><line x1="21" y1="18" x2="27" y2="18"/><line x1="21" y1="30" x2="27" y2="30"/></svg>"#,
    },
    ElecSymbol {
        slug: "current-source",
        title: "Current Source",
        tags: &["ampere", "supply", "source"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="24" y1="2" x2="24" y2="10"/><circle cx="24" cy="24" r="14"/><line x1="24" y1="38" x2="24" y2="46"/><line x1="24" y1="32" x2="24" y2="16"/><polyline points="19,21 24,16 29,21"/></svg>"#,
    },
    ElecSymbol {
        slug: "opamp",
        title: "Operational Amplifier (Op-Amp)",
        tags: &["amplifier", "analog", "aop", "comparator"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polygon points="10,7 10,41 38,24"/><line x1="2" y1="16" x2="10" y2="16"/><line x1="2" y1="32" x2="10" y2="32"/><line x1="38" y1="24" x2="46" y2="24"/><line x1="14" y1="16" x2="20" y2="16"/><line x1="17" y1="13" x2="17" y2="19"/><line x1="14" y1="32" x2="20" y2="32"/></svg>"#,
    },
    ElecSymbol {
        slug: "switch",
        title: "SPST Switch",
        tags: &["breaker", "toggle", "contact", "relay"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><line x1="2" y1="28" x2="13" y2="28"/><circle cx="15" cy="28" r="2.5"/><line x1="17" y1="26" x2="32" y2="15"/><circle cx="33" cy="28" r="2.5"/><line x1="35" y1="28" x2="46" y2="28"/></svg>"#,
    },
    ElecSymbol {
        slug: "and-gate",
        title: "AND Logic Gate",
        tags: &["logic", "digital", "boolean", "gate"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="16" x2="12" y2="16"/><line x1="2" y1="32" x2="12" y2="32"/><path d="M12 10h12a14 14 0 0 1 0 28H12Z"/><line x1="38" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "or-gate",
        title: "OR Logic Gate",
        tags: &["logic", "digital", "boolean", "gate"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="16" x2="14" y2="16"/><line x1="2" y1="32" x2="14" y2="32"/><path d="M11 10q6 14 0 28h10c9 0 15-6 18-14-3-8-9-14-18-14Z"/><line x1="39" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "not-gate",
        title: "NOT Gate / Inverter",
        tags: &["inverter", "logic", "digital", "gate"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="24" x2="11" y2="24"/><polygon points="11,11 11,37 33,24"/><circle cx="36.5" cy="24" r="3.5"/><line x1="40" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "xor-gate",
        title: "XOR Logic Gate",
        tags: &["exclusive", "logic", "digital", "gate"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="2" y1="16" x2="11" y2="16"/><line x1="2" y1="32" x2="11" y2="32"/><path d="M9 10q6 14 0 28"/><path d="M14 10q6 14 0 28h8c8 0 14-6 17-14-3-8-9-14-17-14Z"/><line x1="39" y1="24" x2="46" y2="24"/></svg>"#,
    },
    ElecSymbol {
        slug: "transistor-npn",
        title: "NPN Bipolar Transistor (BJT)",
        tags: &["bjt", "npn", "semiconductor", "switch", "amp"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="26" cy="24" r="15"/><line x1="4" y1="24" x2="19" y2="24"/><line x1="19" y1="14" x2="19" y2="34"/><line x1="19" y1="19" x2="32" y2="11"/><line x1="32" y1="11" x2="32" y2="4"/><line x1="19" y1="29" x2="32" y2="37"/><line x1="32" y1="37" x2="32" y2="44"/><polyline points="26,37 32,37 30,31"/></svg>"#,
    },
    ElecSymbol {
        slug: "battery",
        title: "Battery / DC Cell",
        tags: &["cell", "power", "dc", "supply"],
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><line x1="2" y1="24" x2="17" y2="24"/><line x1="17" y1="11" x2="17" y2="37"/><line x1="23" y1="17" x2="23" y2="31"/><line x1="29" y1="11" x2="29" y2="37"/><line x1="35" y1="17" x2="35" y2="31"/><line x1="35" y1="24" x2="46" y2="24"/></svg>"#,
    },
];

// ---------------------------------------------------------------------------
// Illustration (Iconify) allowlists & aliases (port of internal/assets/illus.go)
// ---------------------------------------------------------------------------

const ILLUS_SETS: &[&str] = &[
    "fluent-emoji-flat",
    "noto",
    "twemoji",
    "openmoji",
    "fxemoji",
    "flat-color-icons",
];

const ILLUS_LICENSES: &[&str] = &["mit", "apache-2.0", "cc-by-4.0", "cc-by-sa-4.0"];

const ILLUS_ALIASES: &[(&str, &str)] = &[
    ("car", "automobile"),
    ("tennis ball", "tennis"),
    ("bike", "bicycle"),
    ("plane", "airplane"),
    ("earth", "globe-showing-europe-africa"),
    ("person", "person-standing"),
    ("runner", "person-running"),
    ("soccer", "soccer-ball"),
    ("clock", "alarm-clock"),
    ("apple", "red-apple"),
];

// ---------------------------------------------------------------------------
// Shared HTTP, caching, query normalization, and text helpers
// ---------------------------------------------------------------------------

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

fn http_get(url: &str) -> Result<(Vec<u8>, String), String> {
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", "Carrel/1.0 (https://github.com/carrel)")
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
        return Err(format!("{url} is larger than 4 MB"));
    }
    Ok((bytes, content_type))
}

fn cached_index_bytes(
    cache_dir: &Path,
    name: &str,
    url: &str,
    get: HttpGet<'_>,
) -> Result<Vec<u8>, String> {
    let has_cache_dir = !cache_dir.as_os_str().is_empty();
    let path = cache_dir.join(name);
    if has_cache_dir
        && let Ok(meta) = fs::metadata(&path)
        && let Ok(modified) = meta.modified()
        && let Ok(age) = SystemTime::now().duration_since(modified)
        && age < CACHE_TTL
        && let Ok(bytes) = fs::read(&path)
    {
        return Ok(bytes);
    }
    let (bytes, _) = match get(url) {
        Ok(res) => res,
        Err(err) => {
            if has_cache_dir && let Ok(old) = fs::read(&path) {
                return Ok(old);
            }
            return Err(err);
        }
    };
    if has_cache_dir {
        let _ = fsutil::write_atomic(&path, &bytes);
    }
    Ok(bytes)
}

fn cached_index<T: serde::de::DeserializeOwned>(
    cache_dir: &Path,
    name: &str,
    url: &str,
    get: HttpGet<'_>,
) -> Result<T, String> {
    let bytes = cached_index_bytes(cache_dir, name, url, get)?;
    serde_json::from_slice::<T>(fsutil::strip_bom(&bytes))
        .map_err(|error| format!("bad index {url}: {error}"))
}

fn query_escape(s: &str) -> String {
    utf8_percent_encode(s, QUERY_ESCAPE_SET)
        .to_string()
        .replace("%20", "+")
}

fn norm_query(s: &str) -> String {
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
        let nn = norm_query(name);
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

fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

fn split_spec_color(spec: &str) -> Result<(&str, &str), String> {
    if let Some(i) = spec.rfind('#') {
        let color = &spec[i..];
        if !is_hex_color(color) {
            return Err(format!("invalid tint {color:?}: use #RRGGBB"));
        }
        Ok((&spec[..i], color))
    } else {
        Ok((spec, ""))
    }
}

fn is_safe_slug(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|&b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'/' | b'-')
        })
}

fn slug_for_name(s: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in s.chars() {
        for lc in ch.to_lowercase() {
            if lc.is_ascii_lowercase() || lc.is_ascii_digit() {
                if pending_dash && !out.is_empty() {
                    out.push('-');
                }
                pending_dash = false;
                out.push(lc);
            } else {
                pending_dash = true;
            }
        }
    }
    out
}

fn file_name_for_spec(spec: &str) -> String {
    let base = split_spec_color(spec).map_or(spec, |(b, _)| b);
    let mut out = String::new();
    let mut pending_dash = false;
    for b in base.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-') {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(b as char);
        } else {
            pending_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "asset.svg".to_owned()
    } else {
        format!("{trimmed}.svg")
    }
}

fn opt_non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_owned())
}

// ---------------------------------------------------------------------------
// SVG normalization, tinting, and resizing
// ---------------------------------------------------------------------------

/// Validate and normalize an SVG into a canonical `32x32` viewBox using `icons::normalize`,
/// rejecting scripts, event handlers, entities, and external references.
pub fn normalize_svg(raw: &[u8]) -> Result<Vec<u8>, String> {
    icons::normalize(raw)
}

fn tint_svg(bytes: &[u8], color: &str) -> Vec<u8> {
    if color.is_empty() {
        return bytes.to_vec();
    }
    let mut s = String::from_utf8_lossy(bytes).replace("currentColor", color);
    for c in ["#000", "#000000", "black"] {
        s = s.replace(&format!(r#"fill="{c}""#), &format!(r#"fill="{color}""#));
        s = s.replace(&format!(r#"stroke="{c}""#), &format!(r#"stroke="{color}""#));
    }
    s.into_bytes()
}

fn tint_asset_file(path: &Path, color: &str) -> Result<(), String> {
    if color.is_empty() {
        return Ok(());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    fsutil::write_atomic(path, &tint_svg(&bytes, color)).map_err(|e| e.to_string())
}

fn replace_attr_value(tag: &str, name: &str, new_val: &str) -> String {
    let spans = icons::find_attr_spans(tag, name);
    if spans.is_empty() {
        return tag.to_owned();
    }
    let mut out = String::with_capacity(tag.len() + new_val.len() * spans.len());
    let mut last = 0;
    for (start, end, _, _) in spans {
        out.push_str(&tag[last..start]);
        out.push_str(&format!(r#" {name}="{new_val}""#));
        last = end;
    }
    out.push_str(&tag[last..]);
    out
}

fn resize_normalized_svg(bytes: &[u8], size: i32) -> Vec<u8> {
    if size <= 0 || size == icons::SIZE {
        return bytes.to_vec();
    }
    let s = String::from_utf8_lossy(bytes);
    let Some((open_start, open_end)) = icons::find_svg_open_tag(&s) else {
        return bytes.to_vec();
    };
    let size_str = size.to_string();
    let mut root = s[open_start..open_end].to_owned();
    root = replace_attr_value(&root, "width", &size_str);
    root = replace_attr_value(&root, "height", &size_str);
    let mut out = String::with_capacity(s.len() + 16);
    out.push_str(&s[..open_start]);
    out.push_str(&root);
    out.push_str(&s[open_end..]);
    out.into_bytes()
}

fn resize_svg_file(path: &Path, size: i32) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    fsutil::write_atomic(path, &resize_normalized_svg(&bytes, size)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Catalog structs and parsers
// ---------------------------------------------------------------------------

#[derive(Default, Deserialize)]
#[serde(default)]
struct JsDelivrFile {
    #[serde(deserialize_with = "deserialize_null_default")]
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct JsDelivrFlat {
    #[serde(deserialize_with = "deserialize_null_default")]
    files: Vec<JsDelivrFile>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BioiconEntry {
    #[serde(deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    category: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    license: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    author: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct HealthiconEntry {
    #[serde(deserialize_with = "deserialize_null_default")]
    id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    category: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    tags: Vec<String>,
}

struct InfraEntry {
    cloud: String,
    title: String,
    url: String,
    slug: String,
}

struct ScoredMatch {
    matched: AssetMatch,
    score: i32,
}

fn parse_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let text = String::from_utf8_lossy(fsutil::strip_bom(bytes));
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut field_started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' if !field_started => {
                    in_quotes = true;
                    field_started = true;
                }
                ',' => {
                    row.push(std::mem::take(&mut field));
                    field_started = false;
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    field_started = false;
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    field_started = false;
                }
                _ => {
                    field.push(c);
                    field_started = true;
                }
            }
        }
    }
    if in_quotes {
        return Err("unclosed quote in CSV".to_owned());
    }
    if field_started || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

fn load_infra_entries(
    cache_dir: &Path,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<Vec<InfraEntry>, String> {
    let bytes = cached_index_bytes(cache_dir, "infra-icons.csv", &endpoints.infra_index, get)?;
    let rows = parse_csv(&bytes).map_err(|e| format!("bad infra index: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        if row.len() < 3 || row[2].is_empty() || !row[2].starts_with(&endpoints.infra_base) {
            continue;
        }
        out.push(InfraEntry {
            cloud: row[0].clone(),
            title: row[1].clone(),
            url: row[2].clone(),
            slug: slug_for_name(&row[1]),
        });
    }
    if out.is_empty() {
        return Err("infra icon catalog is empty".to_owned());
    }
    Ok(out)
}

fn find_servier_png_paths(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = html.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = html[search_from..].find("wp-content") {
        let start = search_from + rel;
        let mut p = start + "wp-content".len();
        if bytes.get(p) == Some(&b'\\') {
            p += 1;
        }
        if bytes.get(p) != Some(&b'/') {
            search_from = start + 1;
            continue;
        }
        p += 1;
        if !html[p..].starts_with("uploads") {
            search_from = start + 1;
            continue;
        }
        p += "uploads".len();
        if bytes.get(p) == Some(&b'\\') {
            p += 1;
        }
        if bytes.get(p) != Some(&b'/') {
            search_from = start + 1;
            continue;
        }
        p += 1;
        if p + 4 > bytes.len() || !bytes[p..p + 4].iter().all(u8::is_ascii_digit) {
            search_from = start + 1;
            continue;
        }
        p += 4;
        if bytes.get(p) == Some(&b'\\') {
            p += 1;
        }
        if bytes.get(p) != Some(&b'/') {
            search_from = start + 1;
            continue;
        }
        p += 1;
        if p + 2 > bytes.len() || !bytes[p..p + 2].iter().all(u8::is_ascii_digit) {
            search_from = start + 1;
            continue;
        }
        p += 2;
        if bytes.get(p) == Some(&b'\\') {
            p += 1;
        }
        if bytes.get(p) != Some(&b'/') {
            search_from = start + 1;
            continue;
        }
        p += 1;
        let tail_start = p;
        while p < bytes.len()
            && !matches!(bytes[p], b'"' | b'\'' | b'<' | b'>')
            && !bytes[p].is_ascii_whitespace()
        {
            p += 1;
        }
        if p > tail_start && html[tail_start..p].ends_with(".png") {
            out.push(html[start..p].to_owned());
        }
        search_from = p.max(start + 1);
    }
    out
}

fn servier_fallback_url(
    name: &str,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<String, String> {
    let url = format!("{}{}", endpoints.servier_search, query_escape(name));
    let (bytes, _) = get(&url)?;
    let html = String::from_utf8_lossy(&bytes);
    let nq = norm_query(name);
    let mut best = String::new();
    let mut best_rank = 0;
    for raw_match in find_servier_png_paths(&html) {
        let cleaned = raw_match.replace('\\', "");
        let base = cleaned.rsplit('/').next().unwrap_or(&cleaned);
        let lower_base = base.to_ascii_lowercase();
        if lower_base.contains("logo") || lower_base.contains("favicon") {
            continue;
        }
        let stem = base.strip_suffix(".png").unwrap_or(base);
        let rank = rank_names(&nq, [stem]);
        if rank > best_rank {
            best = cleaned;
            best_rank = rank;
        } else if best.is_empty() {
            best = cleaned;
        }
    }
    if best.is_empty() {
        return Err(format!("no Servier PNG found for {name:?}"));
    }
    Ok(format!(
        "{}/{}",
        endpoints.servier_base.trim_end_matches('/'),
        best.trim_start_matches('/')
    ))
}

// ---------------------------------------------------------------------------
// Illustration (Iconify) implementation (port of internal/assets/illus.go)
// ---------------------------------------------------------------------------

#[derive(Default, Deserialize)]
#[serde(default)]
struct IllusAuthor {
    #[serde(deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct IllusLicense {
    #[serde(deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    spdx: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct IllusCollection {
    #[serde(deserialize_with = "deserialize_null_default")]
    author: IllusAuthor,
    #[serde(deserialize_with = "deserialize_null_default")]
    license: IllusLicense,
}

#[derive(Clone)]
struct IllusMeta {
    license: String,
    author: String,
    url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct IllusSearchResp {
    #[serde(deserialize_with = "deserialize_null_default")]
    icons: Vec<String>,
}

fn illus_license_allowed(title: &str, spdx: &str) -> bool {
    [spdx, title].into_iter().any(|s| {
        let key = s.trim().to_ascii_lowercase().replace(' ', "-");
        ILLUS_LICENSES.contains(&key.as_str())
    })
}

fn illus_set_index(set: &str) -> usize {
    ILLUS_SETS
        .iter()
        .position(|&s| s == set)
        .unwrap_or(ILLUS_SETS.len())
}

fn is_illus_name(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn load_illus_collections(
    cache_dir: &Path,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<HashMap<String, IllusMeta>, String> {
    let raw: HashMap<String, IllusCollection> = cached_index(
        cache_dir,
        "illus-collections.json",
        &endpoints.illus_collections,
        get,
    )?;
    let mut out = HashMap::with_capacity(ILLUS_SETS.len());
    for &set in ILLUS_SETS {
        let Some(c) = raw.get(set) else {
            continue;
        };
        if !illus_license_allowed(&c.license.title, &c.license.spdx) {
            continue;
        }
        let license = if c.license.spdx.is_empty() {
            c.license.title.clone()
        } else {
            c.license.spdx.clone()
        };
        let url = if c.author.url.is_empty() {
            c.license.url.clone()
        } else {
            c.author.url.clone()
        };
        out.insert(
            set.to_owned(),
            IllusMeta {
                license,
                author: c.author.name.clone(),
                url,
            },
        );
    }
    if out.is_empty() {
        return Err("no allowlisted Iconify illustration sets".to_owned());
    }
    Ok(out)
}

fn illus_name_rank(nq: &str, name: &str) -> i32 {
    if norm_query(name) == nq {
        return 5;
    }
    let mut best_tok = 0;
    for token in name.split('-') {
        let nt = norm_query(token);
        if nt.is_empty() {
            continue;
        }
        if nt == nq {
            return 4;
        }
        if nt.starts_with(nq) && nt.len() > nq.len() {
            best_tok = best_tok.max(3);
        }
    }
    if best_tok > 0 {
        return best_tok;
    }
    rank_names(nq, [name])
}

fn illus_search(
    cache_dir: &Path,
    query: &str,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<Vec<ScoredMatch>, String> {
    let q_trimmed = query.trim();
    let q_clean = q_trimmed.strip_prefix("illus:").unwrap_or(q_trimmed).trim();
    if q_clean.is_empty() {
        return Err("empty illus query".to_owned());
    }
    let colls = load_illus_collections(cache_dir, endpoints, get)?;
    let prefixes: Vec<&str> = ILLUS_SETS
        .iter()
        .copied()
        .filter(|set| colls.contains_key(*set))
        .collect();
    let prefixes_param = prefixes.join(",");

    let mut queries = vec![q_clean.to_owned()];
    let lower_q = q_clean.to_ascii_lowercase();
    if let Some((_, alias)) = ILLUS_ALIASES.iter().find(|(k, _)| *k == lower_q) {
        queries.insert(0, (*alias).to_owned());
    }

    struct Candidate {
        scored: ScoredMatch,
        name_key: String,
    }

    let mut cands: Vec<Candidate> = Vec::new();
    let mut seen_ref: HashSet<String> = HashSet::new();
    for (idx, q) in queries.iter().enumerate() {
        let url = format!(
            "{}?query={}&limit=64&prefixes={}",
            endpoints.illus_search,
            query_escape(q),
            query_escape(&prefixes_param)
        );
        let mut key = norm_query(q);
        key.truncate(80);
        let resp: IllusSearchResp =
            match cached_index(cache_dir, &format!("illus-search-{key}.json"), &url, get) {
                Ok(r) => r,
                Err(err) => {
                    if cands.is_empty() && idx + 1 == queries.len() {
                        return Err(err);
                    }
                    continue;
                }
            };
        let nq = norm_query(q);
        if nq.is_empty() {
            continue;
        }
        for icon_ref in &resp.icons {
            if seen_ref.contains(icon_ref) {
                continue;
            }
            let Some((set, name)) = icon_ref.split_once(':') else {
                continue;
            };
            if !is_illus_name(name) {
                continue;
            }
            let Some(meta) = colls.get(set) else {
                continue;
            };
            let r = illus_name_rank(&nq, name);
            if r == 0 {
                continue;
            }
            seen_ref.insert(icon_ref.clone());
            let score = r * 100 + (ILLUS_SETS.len() - illus_set_index(set)) as i32;
            cands.push(Candidate {
                name_key: norm_query(name),
                scored: ScoredMatch {
                    matched: AssetMatch {
                        spec: format!("illus:{set}/{name}"),
                        title: name.replace('-', " "),
                        license: meta.license.clone(),
                    },
                    score,
                },
            });
        }
    }

    cands.sort_by_key(|a| std::cmp::Reverse(a.scored.score));

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for c in cands {
        let count = counts.entry(c.name_key).or_insert(0);
        if *count >= 2 {
            continue;
        }
        *count += 1;
        out.push(c.scored);
    }
    Ok(out)
}

fn illus_resolve(
    cache_dir: &Path,
    ref_str: &str,
    colls: &HashMap<String, IllusMeta>,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<(String, String), String> {
    if let Some((set, name)) = ref_str.split_once('/') {
        if !colls.contains_key(set) {
            return Err(format!(
                "illus set {set:?} is not an allowlisted illustration set"
            ));
        }
        if !is_illus_name(name) {
            return Err(format!("bad illus name {name:?}"));
        }
        return Ok((set.to_owned(), name.to_owned()));
    }
    if !is_illus_name(ref_str) {
        return Err(format!("bad illus name {ref_str:?}"));
    }
    let matches = illus_search(cache_dir, ref_str, endpoints, get)?;
    let Some(first) = matches.first() else {
        return Err(format!("no illus illustration found for {ref_str:?}"));
    };
    let rest = first
        .matched
        .spec
        .strip_prefix("illus:")
        .unwrap_or(&first.matched.spec);
    let (set, name) = rest.split_once('/').unwrap_or(("", rest));
    Ok((set.to_owned(), name.to_owned()))
}

fn fetch_illus(
    cache_dir: &Path,
    spec: &str,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<(Vec<u8>, String, Option<Credit>), String> {
    let ref_str = spec.strip_prefix("illus:").unwrap_or(spec).trim();
    if ref_str.is_empty() {
        return Err("empty illus spec".to_owned());
    }
    let colls = load_illus_collections(cache_dir, endpoints, get)
        .map_err(|e| format!("illus collections: {e}"))?;
    let (set, name) = illus_resolve(cache_dir, ref_str, &colls, endpoints, get)?;
    let url = format!("{}/{set}/{name}.svg", endpoints.illus_svg);
    let bytes = cached_index_bytes(cache_dir, &format!("illus-{set}-{name}.svg"), &url, get)
        .map_err(|e| format!("illus {set}/{name}: {e}"))?;
    let meta = &colls[&set];
    let credit = Credit {
        asset: format!("illus:{set}/{name}"),
        author: opt_non_empty(&meta.author),
        license: opt_non_empty(&meta.license),
        url: opt_non_empty(&meta.url),
    };
    Ok((bytes, format!("Iconify {set}/{name}"), Some(credit)))
}

// ---------------------------------------------------------------------------
// Wikimedia Commons search & licensing
// ---------------------------------------------------------------------------

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiMetaValue {
    value: Option<serde_json::Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiImageInfo {
    #[serde(deserialize_with = "deserialize_null_default")]
    url: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    thumburl: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    descriptionurl: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    mime: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    size: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    extmetadata: BTreeMap<String, WikiMetaValue>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiPage {
    #[serde(deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    imageinfo: Vec<WikiImageInfo>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiQuery {
    #[serde(deserialize_with = "deserialize_null_default")]
    pages: BTreeMap<String, WikiPage>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiQueryResp {
    #[serde(deserialize_with = "deserialize_null_default")]
    query: WikiQuery,
    error: Option<WikiApiError>,
}

/// Commons reports failures, such as an overloaded search, with status 200.
#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiApiError {
    code: String,
    info: String,
}

/// Pauses before asking an overloaded search again.
const WIKI_BUSY_PAUSES: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_millis(1500),
    Duration::from_millis(3000),
];

fn wiki_query(url: &str, get: HttpGet<'_>, pauses: &[Duration]) -> Result<WikiQueryResp, String> {
    let mut pauses = pauses.iter();
    loop {
        let (bytes, _) = get(url)?;
        let resp: WikiQueryResp =
            serde_json::from_slice(fsutil::strip_bom(&bytes)).map_err(|e| e.to_string())?;
        let Some(error) = &resp.error else {
            return Ok(resp);
        };
        if !error.code.contains("too-busy") {
            return Err(format!("Wikimedia Commons: {}", error.info));
        }
        let Some(pause) = pauses.next() else {
            return Err(
                "Wikimedia Commons search is too busy right now. This does not mean that \
                 there is no picture: run the same search again in a few seconds."
                    .to_owned(),
            );
        };
        std::thread::sleep(*pause);
    }
}

fn wiki_meta_str(meta: &BTreeMap<String, WikiMetaValue>, key: &str) -> String {
    let Some(entry) = meta.get(key) else {
        return String::new();
    };
    match &entry.value {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn wiki_open_license(lic: &str) -> bool {
    let u = lic.trim().to_ascii_uppercase();
    if u.is_empty() {
        return false;
    }
    const DENY: &[&str] = &[
        "FAIR USE",
        "NON-FREE",
        "ALL RIGHTS RESERVED",
        "BY-NC",
        "-NC",
        "BY-ND",
        "-ND",
    ];
    if DENY.iter().any(|deny| u.contains(deny)) {
        return false;
    }
    const ALLOW: &[&str] = &[
        "CC0",
        "CC-0",
        "CC BY",
        "CC-BY",
        "CC-PD",
        "PUBLIC DOMAIN",
        "NO RESTRICTIONS",
        "UNLICENSE",
        "WTFPL",
        "COPYRIGHTED FREE USE",
        "ATTRIBUTION",
        "MIT",
        "BSD",
        "APACHE",
        "ISC",
        "MPL",
        "EPL",
        "ZLIB",
        "OFL",
        "ARTISTIC",
        "CECILL",
        "GFDL",
        "GPL",
        "LGPL",
        "AGPL",
        "GNU",
        "FREE ART",
        "FAL",
        "OGL",
        "OPEN GOVERNMENT",
        "ETALAB",
        "LICENCE OUVERTE",
    ];
    if ALLOW.iter().any(|allow| u.contains(allow)) {
        return true;
    }
    u == "PD" || u.starts_with("PD-") || u.starts_with("PD ")
}

fn clean_wiki_author(raw: &str) -> String {
    let mut stripped = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('<') {
        stripped.push_str(&rest[..open]);
        if let Some(close) = rest[open + 1..].find('>')
            && close > 0
        {
            stripped.push(' ');
            rest = &rest[open + 1 + close + 1..];
        } else {
            stripped.push('<');
            rest = &rest[open + 1..];
        }
    }
    stripped.push_str(rest);
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.len() <= 80 {
        collapsed
    } else {
        let mut end = 80;
        while !collapsed.is_char_boundary(end) {
            end -= 1;
        }
        collapsed[..end].to_owned()
    }
}

fn search_wiki_commons(
    query: &str,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<Vec<ScoredMatch>, String> {
    let run = |gsr: &str| -> Result<Vec<ScoredMatch>, String> {
        let url = format!(
            "{}?action=query&generator=search&gsrnamespace=6&gsrlimit=12&gsrsearch={}&prop=imageinfo&iiprop=url|mime|extmetadata&iiurlwidth=1200&format=json",
            endpoints.wiki_api,
            query_escape(gsr)
        );
        let resp = wiki_query(&url, get, &WIKI_BUSY_PAUSES)?;
        let nq = norm_query(query);
        let mut res = Vec::new();
        for p in resp.query.pages.values() {
            let Some(ii) = p.imageinfo.first() else {
                continue;
            };
            let lic = wiki_meta_str(&ii.extmetadata, "LicenseShortName");
            if !wiki_open_license(&lic) {
                continue;
            }
            let bonus = match ii.mime.to_ascii_lowercase().as_str() {
                "image/svg+xml" => 30,
                "image/png" => 18,
                "image/jpeg" => 8,
                _ => continue,
            };
            let file_title = p.title.strip_prefix("File:").unwrap_or(&p.title);
            let slug = file_title.replace(' ', "_");
            res.push(ScoredMatch {
                matched: AssetMatch {
                    spec: format!("wiki:{slug}"),
                    title: file_title.to_owned(),
                    license: lic,
                },
                score: bonus + rank_names(&nq, [file_title]) * 5,
            });
        }
        Ok(res)
    };

    // A busy search may still answer the plain question.
    let mut matches = match run(&format!("{query} filetype:drawing")) {
        Ok(found) => found,
        Err(_) => return run(query),
    };
    if matches.len() < 4
        && let Ok(more) = run(query)
    {
        let mut seen: HashSet<String> = matches.iter().map(|m| m.matched.spec.clone()).collect();
        for m in more {
            if seen.insert(m.matched.spec.clone()) {
                matches.push(m);
            }
        }
    }
    Ok(matches)
}

// ---------------------------------------------------------------------------
// Public API: search, fetch, resolve_batch
// ---------------------------------------------------------------------------

/// Every pack, in the order ties are listed.
const PACKS: &[&str] = &[
    "logo", "tech", "infra", "ui", "illus", "bio", "med", "servier", "elec", "geo", "wiki",
];

/// Search one pack (when `pack != ""`) or all packs at once for `query`,
/// returning up to 8 ranked matches.
pub fn search(cache_dir: &Path, pack: &str, query: &str) -> Result<Vec<AssetMatch>, String> {
    search_all(cache_dir, pack, query, &Endpoints::default(), &http_get)
}

/// One slow or unreachable source delays nobody else's answer by more than
/// its own request.
fn search_all(
    cache_dir: &Path,
    pack: &str,
    query: &str,
    endpoints: &Endpoints,
    get: SyncHttpGet<'_>,
) -> Result<Vec<AssetMatch>, String> {
    if !pack.trim().is_empty() {
        return search_with(cache_dir, pack, query, endpoints, get).map(best);
    }
    if norm_query(query).is_empty() {
        return Err("empty query".to_owned());
    }
    let mut out = Vec::new();
    std::thread::scope(|scope| {
        let running: Vec<_> = PACKS
            .iter()
            .map(|pack| scope.spawn(move || search_with(cache_dir, pack, query, endpoints, get)))
            .collect();
        for found in running {
            // A source that failed is left out: the others still answer.
            if let Ok(Ok(matches)) = found.join() {
                out.extend(matches);
            }
        }
    });
    // Curated drawings come before Commons files that merely share the word.
    for m in out
        .iter_mut()
        .filter(|m| m.matched.spec.starts_with("wiki:"))
    {
        m.score /= 3;
    }
    Ok(best(out))
}

fn best(mut found: Vec<ScoredMatch>) -> Vec<AssetMatch> {
    found.sort_by_key(|a| std::cmp::Reverse(a.score));
    found.truncate(8);
    found.into_iter().map(|s| s.matched).collect()
}

/// A phrase no curated pack knows ("message queue") is also looked up by its
/// last word, the thing it names.
fn find_one(cache_dir: &Path, query: &str) -> Result<Vec<AssetMatch>, String> {
    let mut found = search(cache_dir, "", query)?;
    if let Some((_, noun)) = query.trim().rsplit_once(' ')
        && found.iter().all(|m| m.spec.starts_with("wiki:"))
    {
        let curated = search(cache_dir, "", noun)?;
        found.splice(
            0..0,
            curated.into_iter().filter(|m| !m.spec.starts_with("wiki:")),
        );
    }
    Ok(found)
}

/// [`search`] for several things at once, answers in the order asked.
pub fn find_many(cache_dir: &Path, queries: &[String]) -> Vec<Result<Vec<AssetMatch>, String>> {
    let mut out = Vec::with_capacity(queries.len());
    for group in queries.chunks(4) {
        std::thread::scope(|scope| {
            let running: Vec<_> = group
                .iter()
                .map(|query| scope.spawn(move || find_one(cache_dir, query)))
                .collect();
            for found in running {
                out.push(
                    found
                        .join()
                        .unwrap_or_else(|_| Err("search failed".to_owned())),
                );
            }
        });
    }
    out
}

fn search_with(
    cache_dir: &Path,
    pack: &str,
    query: &str,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<Vec<ScoredMatch>, String> {
    let nq = norm_query(query);
    if nq.is_empty() {
        return Err("empty query".to_owned());
    }
    let trimmed_pack = pack.trim();
    let norm_pack = trimmed_pack
        .strip_suffix(':')
        .unwrap_or(trimmed_pack)
        .to_ascii_lowercase();
    let pack = match norm_pack.as_str() {
        "devicon" | "simple" => "tech",
        other => other,
    };

    let mut out: Vec<ScoredMatch> = Vec::new();
    let mut errs: Vec<String> = Vec::new();
    let want = |p: &str| pack.is_empty() || pack == p;

    if want("logo") {
        match load_logo_names(cache_dir, endpoints, get) {
            Ok(names) => {
                for name in names {
                    let r = rank_names(&nq, [name.as_str(), name.trim_end_matches("-icon")]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                title: format!("{} logo", name.replace('-', " ")),
                                spec: format!("logo:{name}"),
                                license: "CC0".to_owned(),
                            },
                            score: r * 10 + 6,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("logo: {err}")),
        }
        // Institutions and companies outside the brand set.
        if pack == "logo" && out.is_empty() {
            match official_logo_files(query, endpoints, get) {
                Ok(files) => out.extend(files.into_iter().map(|(owner, file)| ScoredMatch {
                    matched: AssetMatch {
                        spec: format!("wiki:{}", file.replace(' ', "_")),
                        title: format!("{owner}: official logo"),
                        license: String::new(),
                    },
                    score: 1,
                })),
                Err(err) => errs.push(format!("logo: {err}")),
            }
        }
    }

    if want("elec") {
        for sym in ELEC_SYMBOLS {
            let r = rank_names(
                &nq,
                [sym.slug, sym.title]
                    .into_iter()
                    .chain(sym.tags.iter().copied()),
            );
            if r > 0 {
                out.push(ScoredMatch {
                    matched: AssetMatch {
                        spec: format!("elec:{}", sym.slug),
                        title: sym.title.to_owned(),
                        license: "CC0".to_owned(),
                    },
                    score: r * 10 + 3,
                });
            }
        }
    }

    if want("tech") {
        match icons::search_with(cache_dir, query, get) {
            Ok(ms) => {
                for (i, m) in ms.into_iter().enumerate() {
                    let license = if m.spec.starts_with("simple:") {
                        "CC0".to_owned()
                    } else {
                        "MIT".to_owned()
                    };
                    out.push(ScoredMatch {
                        matched: AssetMatch {
                            spec: m.spec,
                            title: m.title,
                            license,
                        },
                        score: 25 - i as i32,
                    });
                }
            }
            Err(err) => errs.push(format!("tech: {err}")),
        }
    }

    if want("ui") {
        match cached_index::<JsDelivrFlat>(cache_dir, "lucide.json", &endpoints.lucide_index, get) {
            Ok(idx) => {
                for f in idx.files {
                    let Some(rest) = f.name.strip_prefix("/icons/") else {
                        continue;
                    };
                    let Some(slug) = rest.strip_suffix(".svg") else {
                        continue;
                    };
                    let r = rank_names(&nq, [slug]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("ui:{slug}"),
                                title: slug.to_owned(),
                                license: "ISC".to_owned(),
                            },
                            score: r * 10 + 2,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("ui: {err}")),
        }
    }

    if want("bio") {
        match cached_index::<Vec<BioiconEntry>>(
            cache_dir,
            "bioicons.json",
            &endpoints.bioicons_index,
            get,
        ) {
            Ok(entries) => {
                for e in entries {
                    let r = rank_names(&nq, [e.name.as_str(), e.category.as_str()]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("bio:{}", e.name),
                                title: e.name,
                                license: e.license,
                            },
                            score: r * 10 + 2,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("bio: {err}")),
        }
    }

    if want("med") {
        match cached_index::<Vec<HealthiconEntry>>(
            cache_dir,
            "healthicons.json",
            &endpoints.healthicons_index,
            get,
        ) {
            Ok(entries) => {
                for e in entries {
                    let r = rank_names(
                        &nq,
                        [e.id.as_str(), e.title.as_str(), e.category.as_str()]
                            .into_iter()
                            .chain(e.tags.iter().map(String::as_str)),
                    );
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("med:{}", e.id),
                                title: e.title,
                                license: "CC0".to_owned(),
                            },
                            score: r * 10 + 2,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("med: {err}")),
        }
    }

    if want("servier") {
        match cached_index::<Vec<BioiconEntry>>(
            cache_dir,
            "bioicons.json",
            &endpoints.bioicons_index,
            get,
        ) {
            Ok(entries) => {
                for e in entries {
                    if !e.author.trim().eq_ignore_ascii_case("Servier") {
                        continue;
                    }
                    let r = rank_names(&nq, [e.name.as_str(), e.category.as_str()]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("servier:{}", e.name),
                                title: e.name,
                                license: "CC BY 4.0".to_owned(),
                            },
                            score: r * 10 + 3,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("servier: {err}")),
        }
    }

    if want("infra") {
        match load_infra_entries(cache_dir, endpoints, get) {
            Ok(entries) => {
                for e in entries {
                    let r = rank_names(&nq, [e.title.as_str(), e.slug.as_str(), e.cloud.as_str()]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("infra:{}", e.slug),
                                title: e.title,
                                license: "Brand".to_owned(),
                            },
                            score: r * 10 + 2,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("infra: {err}")),
        }
    }

    if want("geo") {
        match cached_index::<JsDelivrFlat>(
            cache_dir,
            "weather-icons.json",
            &endpoints.weather_index,
            get,
        ) {
            Ok(widx) => {
                for f in widx.files {
                    let Some(rest) = f.name.strip_prefix("/svg/wi-") else {
                        continue;
                    };
                    let Some(slug) = rest.strip_suffix(".svg") else {
                        continue;
                    };
                    let r = rank_names(&nq, [slug]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("geo:wi-{slug}"),
                                title: format!("Weather: {slug}"),
                                license: "OFL-1.1 / MIT".to_owned(),
                            },
                            score: r * 10 + 1,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("geo/weather: {err}")),
        }
        match cached_index::<JsDelivrFlat>(cache_dir, "maki.json", &endpoints.maki_index, get) {
            Ok(midx) => {
                for f in midx.files {
                    let Some(rest) = f.name.strip_prefix("/icons/") else {
                        continue;
                    };
                    let Some(slug) = rest.strip_suffix(".svg") else {
                        continue;
                    };
                    let r = rank_names(&nq, [slug]);
                    if r > 0 {
                        out.push(ScoredMatch {
                            matched: AssetMatch {
                                spec: format!("geo:{slug}"),
                                title: format!("Maki: {slug}"),
                                license: "CC0".to_owned(),
                            },
                            score: r * 10 + 1,
                        });
                    }
                }
            }
            Err(err) => errs.push(format!("geo/maki: {err}")),
        }
    }

    if want("illus") {
        match illus_search(cache_dir, query, endpoints, get) {
            Ok(ms) => out.extend(ms),
            Err(err) => errs.push(format!("illus: {err}")),
        }
    }

    if want("wiki") {
        match search_wiki_commons(query, endpoints, get) {
            Ok(ms) => out.extend(ms),
            Err(err) => errs.push(format!("wiki: {err}")),
        }
    }

    if out.is_empty() && !errs.is_empty() {
        return Err(errs[0].clone());
    }

    out.sort_by_key(|a| std::cmp::Reverse(a.score));
    out.truncate(8);
    Ok(out)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LogoIndex {
    uncategorized: Vec<String>,
}

/// Names in Iconify's `logos` set: full-colour brand marks under CC0.
fn load_logo_names(
    cache_dir: &Path,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<Vec<String>, String> {
    cached_index::<LogoIndex>(cache_dir, "logos.json", &endpoints.logos_index, get)
        .map(|index| index.uncategorized)
}

/// `(owner, Commons file)` of the logos Wikidata records for `name`, the best
/// known owner first. Wikidata marks the current logo as preferred.
fn official_logo_files(
    name: &str,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<Vec<(String, String)>, String> {
    let ask = |query: String| -> Result<serde_json::Value, String> {
        let (bytes, _) = get(&format!("{}?format=json&{query}", endpoints.wikidata_api))?;
        serde_json::from_slice(fsutil::strip_bom(&bytes)).map_err(|e| e.to_string())
    };
    let found = ask(format!(
        "action=wbsearchentities&language=en&uselang=en&type=item&limit=10&search={}",
        query_escape(name)
    ))?;
    let owners: Vec<(String, String)> = found["search"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let id = e["id"].as_str()?;
            Some((id.to_owned(), e["label"].as_str().unwrap_or(id).to_owned()))
        })
        .collect();
    let ids: Vec<&str> = owners.iter().map(|(id, _)| id.as_str()).collect();
    let entities = if ids.is_empty() {
        serde_json::Value::Null
    } else {
        ask(format!(
            "action=wbgetentities&props=claims&ids={}",
            ids.join("%7C")
        ))?
    };
    let mut out = Vec::new();
    for (id, label) in &owners {
        let claims = &entities["entities"][id.as_str()]["claims"]["P154"];
        let mut files: Vec<(&str, &str)> = claims
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let file = c["mainsnak"]["datavalue"]["value"].as_str()?;
                Some((c["rank"].as_str().unwrap_or("normal"), file))
            })
            .filter(|(rank, _)| *rank != "deprecated")
            .collect();
        // Undated ranks list old logos first, so the last normal one is newest.
        files.reverse();
        files.sort_by_key(|(rank, _)| *rank != "preferred");
        out.extend(files.first().map(|(_, f)| (label.clone(), (*f).to_owned())));
    }
    if out.is_empty() {
        // Recorded on Commons, but not linked from Wikidata.
        let wanted = norm_query(name);
        let files = search_wiki_commons(&format!("{name} logo"), endpoints, get)?;
        out.extend(
            files
                .into_iter()
                .map(|m| m.matched.title)
                .filter(|title| {
                    let title = norm_query(title);
                    title.contains(&wanted) && title.contains("logo")
                })
                .map(|title| (name.to_owned(), title)),
        );
    }
    Ok(out)
}

/// The official logo of a product or organisation: brand sets first, because
/// they are clean vectors, then the logo Wikidata records.
fn fetch_logo(
    cache_dir: &Path,
    name: &str,
    out_path: &Path,
    size: i32,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<FetchResult, String> {
    let slug = slug_for_name(name);
    if slug.is_empty() {
        return Err("empty logo: name".to_owned());
    }
    let vector = out_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if vector {
        let names = load_logo_names(cache_dir, endpoints, get).unwrap_or_default();
        // The compact mark fits a small box better than the full wordmark.
        let known = [format!("{slug}-icon"), slug.clone()]
            .into_iter()
            .find(|n| names.contains(n));
        if let Some(known) = known {
            let url = format!("{}/logos/{known}.svg", endpoints.illus_svg);
            let file = format!("logos-{known}.svg");
            if let Ok(bytes) = cached_index_bytes(cache_dir, &file, &url, get) {
                let svg = resize_normalized_svg(&normalize_svg(&bytes)?, size);
                fsutil::write_atomic(out_path, &svg).map_err(|e| e.to_string())?;
                return Ok(FetchResult {
                    path: out_path.to_string_lossy().into_owned(),
                    description: format!("wrote {} (logo {known})", out_path.display()),
                    credit: None,
                });
            }
        }
        let tech = format!("tech:{slug}");
        if let Ok(found) = fetch_with(cache_dir, &tech, out_path, size, endpoints, get) {
            return Ok(found);
        }
    }
    let mut last = format!("no official logo found for {name:?}");
    for (_, file) in official_logo_files(name, endpoints, get)? {
        let spec = format!("wiki:{file}");
        match fetch_with(cache_dir, &spec, out_path, size, endpoints, get) {
            Ok(found) => return Ok(found),
            Err(error) if error.contains("write it to a") => return Err(error),
            Err(error) => last = error,
        }
    }
    Err(last)
}

fn requires_attribution(license: &str) -> bool {
    let upper = license.trim().to_ascii_uppercase();
    upper.contains("CC-BY") || upper.contains("CC_BY")
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xd8, 0xff])
}

fn contains_svg_start(bytes: &[u8]) -> bool {
    bytes.windows(4).any(|w| w.eq_ignore_ascii_case(b"<svg"))
}

/// Download (or extract) `spec`, normalize/sanitize SVGs, resize to `size` (defaults
/// to `DEFAULT_SIZE` when `size <= 0`), write atomically to `out_path`, and return
/// description plus optional attribution metadata.
pub fn fetch(
    cache_dir: &Path,
    spec: &str,
    out_path: &Path,
    size: i32,
) -> Result<FetchResult, String> {
    fetch_with(
        cache_dir,
        spec,
        out_path,
        size,
        &Endpoints::default(),
        &http_get,
    )
}

fn fetch_with(
    cache_dir: &Path,
    spec: &str,
    out_path: &Path,
    size: i32,
    endpoints: &Endpoints,
    get: HttpGet<'_>,
) -> Result<FetchResult, String> {
    let (base_spec, tint) = split_spec_color(spec)?;
    let spec = base_spec;
    let size = if size <= 0 { DEFAULT_SIZE } else { size };
    let ext = out_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    if !matches!(ext.as_str(), ".svg" | ".png" | ".jpg" | ".jpeg") {
        return Err("output file must end in .svg, .png, .jpg, or .jpeg".to_owned());
    }

    if let Some(name) = spec.strip_prefix("logo:") {
        return fetch_logo(cache_dir, name, out_path, size, endpoints, get);
    }

    if spec.starts_with("devicon:") || spec.starts_with("simple:") {
        let desc = icons::fetch_with(cache_dir, spec, out_path, get)?;
        if ext == ".svg" && size != icons::SIZE {
            resize_svg_file(out_path, size)?;
        }
        tint_asset_file(out_path, tint)?;
        return Ok(FetchResult {
            path: out_path.to_string_lossy().into_owned(),
            description: desc,
            credit: None,
        });
    }

    if let Some(slug) = spec.strip_prefix("tech:") {
        let desc = match icons::fetch_with(cache_dir, &format!("devicon:{slug}"), out_path, get) {
            Ok(d) => d,
            Err(_) => icons::fetch_with(cache_dir, &format!("simple:{slug}"), out_path, get)?,
        };
        if ext == ".svg" {
            if size != icons::SIZE {
                resize_svg_file(out_path, size)?;
            }
            tint_asset_file(out_path, tint)?;
        }
        return Ok(FetchResult {
            path: out_path.to_string_lossy().into_owned(),
            description: desc,
            credit: None,
        });
    }

    let data: Vec<u8>;
    let what: String;
    let mut credit: Option<Credit> = None;

    if let Some(rest) = spec.strip_prefix("elec:") {
        let slug = rest.to_ascii_lowercase();
        let Some(sym) = ELEC_SYMBOLS.iter().find(|s| s.slug == slug) else {
            return Err(format!(
                "unknown electrical symbol {slug:?} (try `carrel asset search --pack elec <query>`)"
            ));
        };
        data = sym.svg.as_bytes().to_vec();
        what = format!("Electrical symbol {}", sym.title);
    } else if let Some(rest) = spec.strip_prefix("ui:") {
        let slug = rest.to_ascii_lowercase();
        if !is_safe_slug(&slug) || slug.contains("..") {
            return Err(format!("bad ui icon name {spec:?}"));
        }
        let url = format!("{}/{slug}.svg", endpoints.lucide_base);
        let (bytes, _) = get(&url).map_err(|e| format!("ui icon {slug:?}: {e}"))?;
        data = bytes;
        what = format!("Lucide {slug}");
    } else if let Some(slug) = spec.strip_prefix("bio:") {
        let entries: Vec<BioiconEntry> =
            cached_index(cache_dir, "bioicons.json", &endpoints.bioicons_index, get)
                .map_err(|e| format!("bioicons index: {e}"))?;
        let Some(found) = entries
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(slug))
        else {
            return Err(format!("bioicon {slug:?} not found"));
        };
        let url = format!(
            "{}/{}/{}/{}.svg",
            endpoints.bioicons_base, found.license, found.category, found.name
        );
        let (bytes, _) = get(&url).map_err(|e| format!("bioicon {slug:?}: {e}"))?;
        data = bytes;
        what = format!("Bioicons {}", found.name);
        if requires_attribution(&found.license) || !found.author.is_empty() {
            credit = Some(Credit {
                asset: spec.to_owned(),
                author: opt_non_empty(&found.author),
                license: opt_non_empty(&found.license),
                url: opt_non_empty(&found.url),
            });
        }
    } else if let Some(slug) = spec.strip_prefix("servier:") {
        let entries: Vec<BioiconEntry> =
            cached_index(cache_dir, "bioicons.json", &endpoints.bioicons_index, get)
                .map_err(|e| format!("bioicons index: {e}"))?;
        let slug_norm = slug_for_name(slug);
        let Some(found) = entries.into_iter().find(|e| {
            e.author.trim().eq_ignore_ascii_case("Servier")
                && (e.name.eq_ignore_ascii_case(slug) || slug_for_name(&e.name) == slug_norm)
        }) else {
            return Err(format!("servier plate {slug:?} not found"));
        };
        let plate_url = if found.url.is_empty() {
            endpoints.servier_base.clone()
        } else {
            found.url.clone()
        };
        let servier_credit = Credit {
            asset: format!("servier:{}", found.name),
            author: Some("Servier Medical Art".to_owned()),
            license: Some("CC BY 4.0".to_owned()),
            url: opt_non_empty(&plate_url),
        };
        let svg_url = format!(
            "{}/{}/{}/{}/{}.svg",
            endpoints.bioicons_base, found.license, found.category, found.author, found.name
        );
        match get(&svg_url) {
            Ok((bytes, _)) => {
                data = bytes;
                what = format!("Servier {}", found.name);
                credit = Some(servier_credit);
            }
            Err(fetch_err) => {
                let fallback = servier_fallback_url(&found.name, endpoints, get)
                    .map_err(|e| format!("servier plate {slug:?}: {fetch_err}; fallback: {e}"))?;
                let (png, _) =
                    get(&fallback).map_err(|e| format!("servier plate {slug:?} fallback: {e}"))?;
                if !is_png(&png) {
                    return Err(format!("servier plate {slug:?} fallback is not a PNG"));
                }
                if ext != ".png" {
                    return Err("this Servier plate is a PNG: write it to a .png file".to_owned());
                }
                fsutil::write_atomic(out_path, &png).map_err(|e| e.to_string())?;
                return Ok(FetchResult {
                    path: out_path.to_string_lossy().into_owned(),
                    description: format!(
                        "wrote {} (Servier PNG {})",
                        out_path.display(),
                        found.name
                    ),
                    credit: Some(servier_credit),
                });
            }
        }
    } else if let Some(slug) = spec.strip_prefix("infra:") {
        let entries = load_infra_entries(cache_dir, endpoints, get)
            .map_err(|e| format!("infra icons: {e}"))?;
        let target = slug_for_name(slug);
        let Some(found) = entries.into_iter().find(|e| e.slug == target) else {
            return Err(format!("infra icon {slug:?} not found"));
        };
        if !found.url.starts_with(&endpoints.infra_base) {
            return Err(format!("infra icon {slug:?} has an untrusted URL"));
        }
        let (bytes, _) = get(&found.url).map_err(|e| format!("infra icon {slug:?}: {e}"))?;
        data = bytes;
        what = format!("Terrastruct {}", found.title);
    } else if let Some(rest) = spec.strip_prefix("med:") {
        let slug = rest.to_ascii_lowercase();
        let entries: Vec<HealthiconEntry> = cached_index(
            cache_dir,
            "healthicons.json",
            &endpoints.healthicons_index,
            get,
        )
        .map_err(|e| format!("healthicons index: {e}"))?;
        let Some(found) = entries
            .into_iter()
            .find(|e| e.id.eq_ignore_ascii_case(&slug))
        else {
            return Err(format!("healthicon {slug:?} not found"));
        };
        let url = format!(
            "{}/{}/{}.svg",
            endpoints.healthicons_base, found.category, found.id
        );
        let (bytes, _) = get(&url).map_err(|e| format!("healthicon {slug:?}: {e}"))?;
        data = bytes;
        what = format!("Health Icons {}", found.title);
    } else if let Some(rest) = spec.strip_prefix("geo:") {
        let slug = rest.to_ascii_lowercase();
        if !is_safe_slug(&slug) || slug.contains("..") {
            return Err(format!("bad geo icon name {spec:?}"));
        }
        let url = if slug.starts_with("wi-") {
            what = format!("Weather Icons {slug}");
            format!("{}/{slug}.svg", endpoints.weather_base)
        } else {
            what = format!("Mapbox Maki {slug}");
            format!("{}/{slug}.svg", endpoints.maki_base)
        };
        let (bytes, _) = get(&url).map_err(|e| format!("geo icon {slug:?}: {e}"))?;
        data = bytes;
    } else if spec.starts_with("illus:") {
        let (bytes, desc, c) = fetch_illus(cache_dir, spec, endpoints, get)?;
        data = bytes;
        what = desc;
        credit = c;
    } else if let Some(rest) = spec.strip_prefix("wiki:") {
        let file_title = rest.strip_prefix("File:").unwrap_or(rest);
        if file_title.is_empty() {
            return Err("empty wiki: filename".to_owned());
        }
        let want_title = format!("File:{}", file_title.replace('_', " "));
        let url = format!(
            "{}?action=query&titles={}&prop=imageinfo&iiprop=url|mime|size|extmetadata&iiurlwidth=1200&format=json",
            endpoints.wiki_api,
            query_escape(&want_title)
        );
        let (meta_bytes, _) = get(&url).map_err(|e| format!("wiki {file_title:?}: {e}"))?;
        let resp: WikiQueryResp = serde_json::from_slice(fsutil::strip_bom(&meta_bytes))
            .map_err(|e| format!("wiki {file_title:?} metadata: {e}"))?;

        let pick_page = |exact_only: bool| -> Option<(String, String, String, String, String)> {
            for p in resp.query.pages.values() {
                let Some(ii) = p.imageinfo.first() else {
                    continue;
                };
                if exact_only && !p.title.replace('_', " ").eq_ignore_ascii_case(&want_title) {
                    continue;
                }
                let mime = ii.mime.to_ascii_lowercase();
                let lic = wiki_meta_str(&ii.extmetadata, "LicenseShortName");
                let author = clean_wiki_author(&wiki_meta_str(&ii.extmetadata, "Artist"));
                let mut img_url = ii.url.clone();
                if !ii.thumburl.is_empty() && (mime != "image/svg+xml" || ii.size > (1 << 20)) {
                    img_url = ii.thumburl.clone();
                }
                return Some((img_url, mime, lic, author, ii.descriptionurl.clone()));
            }
            None
        };
        let Some((img_url, mime, lic, author, desc_url)) =
            pick_page(true).or_else(|| pick_page(false))
        else {
            return Err(format!(
                "wiki file {file_title:?} not found on Wikimedia Commons"
            ));
        };
        if img_url.is_empty() {
            return Err(format!(
                "wiki file {file_title:?} not found on Wikimedia Commons"
            ));
        }
        if !wiki_open_license(&lic) {
            return Err(format!(
                "wiki file {file_title:?} has non-open license {lic:?}"
            ));
        }
        let (bytes, _) = get(&img_url).map_err(|e| format!("wiki {file_title:?} download: {e}"))?;
        let wiki_credit = Credit {
            asset: format!("wiki:{file_title}"),
            author: opt_non_empty(&author),
            license: opt_non_empty(&lic),
            url: opt_non_empty(&desc_url),
        };
        // A picture under the wrong extension could not be embedded later.
        let (png, jpeg) = (is_png(&bytes), is_jpeg(&bytes));
        if png && ext != ".png" {
            return Err("this Wikimedia file is a PNG: write it to a .png file".to_owned());
        }
        if jpeg && !matches!(ext.as_str(), ".jpg" | ".jpeg") {
            return Err("this Wikimedia file is a JPEG: write it to a .jpg file".to_owned());
        }
        if mime == "image/png" || png {
            fsutil::write_atomic(out_path, &bytes).map_err(|e| e.to_string())?;
            return Ok(FetchResult {
                path: out_path.to_string_lossy().into_owned(),
                description: format!("wrote {} (Wikimedia PNG {file_title})", out_path.display()),
                credit: Some(wiki_credit),
            });
        }
        if mime == "image/jpeg" || jpeg {
            fsutil::write_atomic(out_path, &bytes).map_err(|e| e.to_string())?;
            return Ok(FetchResult {
                path: out_path.to_string_lossy().into_owned(),
                description: format!("wrote {} (Wikimedia JPEG {file_title})", out_path.display()),
                credit: Some(wiki_credit),
            });
        }
        data = bytes;
        what = format!("Wikimedia Commons {file_title}");
        credit = Some(wiki_credit);
    } else if spec.starts_with("https://") {
        let (bytes, ctype) = get(spec)?;
        if is_png(&bytes) {
            if ext != ".png" {
                return Err("this URL is a PNG: write it to a .png file".to_owned());
            }
            fsutil::write_atomic(out_path, &bytes).map_err(|e| e.to_string())?;
            return Ok(FetchResult {
                path: out_path.to_string_lossy().into_owned(),
                description: format!("wrote {} (PNG from {spec})", out_path.display()),
                credit: None,
            });
        }
        if is_jpeg(&bytes) {
            if ext != ".jpg" && ext != ".jpeg" {
                return Err("this URL is a JPEG: write it to a .jpg file".to_owned());
            }
            fsutil::write_atomic(out_path, &bytes).map_err(|e| e.to_string())?;
            return Ok(FetchResult {
                path: out_path.to_string_lossy().into_owned(),
                description: format!("wrote {} (JPEG from {spec})", out_path.display()),
                credit: None,
            });
        }
        let head = &bytes[..bytes.len().min(2048)];
        if !ctype.to_ascii_lowercase().contains("svg") && !contains_svg_start(head) {
            return Err(format!("{spec} is neither SVG, PNG, nor JPEG ({ctype})"));
        }
        data = bytes;
        what = spec.to_owned();
    } else {
        return Err(
            "spec must start with logo:, tech:, devicon:, simple:, ui:, bio:, med:, servier:, illus:, wiki:, infra:, elec:, geo:, or https://"
                .to_owned(),
        );
    }

    if ext != ".svg" {
        return Err("this asset is an SVG: write it to a .svg file".to_owned());
    }
    let norm = normalize_svg(&data)?;
    let tinted = tint_svg(&norm, tint);
    let resized = resize_normalized_svg(&tinted, size);
    fsutil::write_atomic(out_path, &resized).map_err(|e| e.to_string())?;
    Ok(FetchResult {
        path: out_path.to_string_lossy().into_owned(),
        description: format!("wrote {} ({what}, {size}x{size} px)", out_path.display()),
        credit,
    })
}

/// Fetch several `alias=spec` (or `spec`) entries into `out_dir` in parallel,
/// returning results in the input order.
pub fn resolve_batch(
    cache_dir: &Path,
    out_dir: &Path,
    specs: &[String],
    size: i32,
) -> Result<Vec<FetchResult>, String> {
    resolve_batch_with(
        cache_dir,
        out_dir,
        specs,
        size,
        &Endpoints::default(),
        &http_get,
    )
}

type SyncHttpGet<'a> = &'a (dyn Fn(&str) -> Result<(Vec<u8>, String), String> + Sync);

fn resolve_batch_with(
    cache_dir: &Path,
    out_dir: &Path,
    specs: &[String],
    size: i32,
    endpoints: &Endpoints,
    get: SyncHttpGet<'_>,
) -> Result<Vec<FetchResult>, String> {
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let next_idx = Mutex::new(0usize);
    let slots: Mutex<Vec<Option<Result<FetchResult, String>>>> =
        Mutex::new(vec![None; specs.len()]);
    let workers = specs.len().min(8);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = {
                        let mut guard = next_idx.lock().unwrap_or_else(|e| e.into_inner());
                        if *guard >= specs.len() {
                            break;
                        }
                        let cur = *guard;
                        *guard += 1;
                        cur
                    };
                    let spec = &specs[i];
                    let (name, fetch_spec) = match spec.split_once('=') {
                        Some((alias, rest)) if fsutil::valid_name(alias) => {
                            (format!("{alias}.svg"), rest)
                        }
                        _ => (file_name_for_spec(spec), spec.as_str()),
                    };
                    let outcome = if !fsutil::valid_name(&name) {
                        Err(format!("unsafe asset filename for {spec:?}"))
                    } else {
                        match fsutil::safe_join(out_dir, &name) {
                            Ok(path) => {
                                fetch_with(cache_dir, fetch_spec, &path, size, endpoints, get)
                                    .map_err(|e| format!("{spec}: {e}"))
                            }
                            Err(e) => Err(e.to_string()),
                        }
                    };
                    let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
                    guard[i] = Some(outcome);
                }
            });
        }
    });

    let filled = slots.into_inner().unwrap_or_else(|e| e.into_inner());
    let mut results = Vec::with_capacity(specs.len());
    let mut errs = Vec::new();
    for item in filled.into_iter().flatten() {
        match item {
            Ok(res) => results.push(res),
            Err(err) => errs.push(err),
        }
    }
    if errs.is_empty() {
        Ok(results)
    } else {
        Err(errs.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="none" stroke="currentColor"/></svg>"#;
    const UNSAFE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><script>alert(1)</script></svg>"#;

    const ILLUS_COLORED_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 32 32"><g fill="none"><path fill="#f8312f" d="M2 2h20v20H2z"/></g></svg>"##;
    const ILLUS_COLLECTIONS_JSON: &str = r#"{
        "fluent-emoji-flat":{"author":{"name":"Microsoft Corporation","url":"https://github.com/microsoft/fluentui-emoji"},"license":{"title":"MIT","spdx":"MIT"}},
        "noto":{"author":{"name":"Google Inc","url":"https://github.com/googlefonts/noto-emoji"},"license":{"title":"Apache 2.0","spdx":"Apache-2.0"}},
        "twemoji":{"author":{"name":"Twitter","url":"https://github.com/jdecked/twemoji"},"license":{"title":"CC BY 4.0","spdx":"CC-BY-4.0"}},
        "openmoji":{"author":{"name":"OpenMoji","url":"https://github.com/hfg-gmuend/openmoji"},"license":{"title":"CC BY-SA 4.0","spdx":"CC-BY-SA-4.0"}},
        "fxemoji":{"author":{"name":"Mozilla","url":"https://mozilla.github.io/fxemoji/"},"license":{"title":"Apache 2.0","spdx":"Apache-2.0"}},
        "flat-color-icons":{"author":{"name":"Icons8","url":"https://github.com/icons8/flat-color-icons"},"license":{"title":"MIT","spdx":"MIT"}},
        "logos":{"license":{"title":"Various","spdx":"CC0-1.0"}}
    }"#;
    const ILLUS_SEARCH_CAR_JSON: &str = r#"{"icons":[
        "logos:car",
        "openmoji:tram-car","twemoji:tram-car","noto:tram-car","fluent-emoji-flat:tram-car",
        "flat-color-icons:car","fxemoji:car","openmoji:car","twemoji:car","noto:car","fluent-emoji-flat:car",
        "fluent-emoji-flat:carrot","fluent-emoji-flat:card-index"
    ]}"#;

    #[test]
    fn official_logos_come_from_brand_sets_then_wikidata() {
        let tmp = tempfile::tempdir().unwrap();
        let ep = Endpoints::default();
        let get = |url: &str| -> Result<(Vec<u8>, String), String> {
            let body = if url.contains("collection?prefix=logos") {
                r#"{"uncategorized":["docker","docker-icon","kafka"]}"#.to_owned()
            } else if url.ends_with("/logos/docker-icon.svg") {
                SAMPLE_SVG.to_owned()
            } else if url.contains("wbsearchentities") && url.contains("search=CERN") {
                r#"{"search":[{"id":"Q1","label":"Cern"},{"id":"Q42944","label":"CERN"}]}"#
                    .to_owned()
            } else if url.contains("wbsearchentities") {
                r#"{"search":[]}"#.to_owned()
            } else if url.contains("wbgetentities") {
                r#"{"entities":{"Q1":{"claims":{}},"Q42944":{"claims":{"P154":[
                    {"rank":"normal","mainsnak":{"datavalue":{"value":"Old.svg"}}},
                    {"rank":"preferred","mainsnak":{"datavalue":{"value":"CERN logo.svg"}}}]}}}}"#
                    .to_owned()
            } else if url.contains("titles=File%3ACERN+logo.svg") {
                r#"{"query":{"pages":{"1":{"title":"File:CERN logo.svg","imageinfo":[{"url":"https://up.test/cern.svg","mime":"image/svg+xml","size":9,"extmetadata":{"LicenseShortName":{"value":"Public domain"}}}]}}}}"#
                    .to_owned()
            } else if url == "https://up.test/cern.svg" {
                SAMPLE_SVG.to_owned()
            } else {
                return Err(format!("not found: {url}"));
            };
            Ok((body.into_bytes(), "x".to_owned()))
        };
        let out = tmp.path().join("a.svg");
        let fetch = |spec: &str| fetch_with(tmp.path(), spec, &out, 48, &ep, &get);
        assert!(
            fetch("logo:Docker")
                .unwrap()
                .description
                .contains("docker-icon")
        );
        let cern = fetch("logo:CERN").unwrap();
        assert_eq!(cern.credit.unwrap().asset, "wiki:CERN logo.svg");
        assert!(fetch("logo:Nobody").is_err());
        let found = search_all(tmp.path(), "", "docker", &ep, &get).unwrap();
        assert!(found[0].spec.starts_with("logo:docker"));
        let owner = search_all(tmp.path(), "logo", "CERN", &ep, &get).unwrap();
        assert_eq!(owner[0].spec, "wiki:CERN_logo.svg");
    }

    #[test]
    fn elec_search_and_fetch_offline() {
        assert!(ELEC_SYMBOLS.len() >= 14);

        let cache = tempfile::tempdir().unwrap();
        let matches = search(cache.path(), "elec", "resistor").unwrap();
        assert!(!matches.is_empty());
        assert_eq!(matches[0].spec, "elec:resistor");
        assert_eq!(matches[0].license, "CC0");

        // Pack filtering: elec pack only returns elec:* specs, unknown pack returns empty.
        let all_elec = search(cache.path(), "elec", "gate").unwrap();
        assert!(!all_elec.is_empty());
        assert!(all_elec.iter().all(|m| m.spec.starts_with("elec:")));
        assert!(
            search(cache.path(), "nonexistent", "resistor")
                .unwrap()
                .is_empty()
        );
        assert!(search(cache.path(), "elec", "   ").is_err());

        let out_dir = tempfile::tempdir().unwrap();
        let out = out_dir.path().join("resistor.svg");
        let res = fetch(Path::new(""), "elec:resistor", &out, 64).unwrap();
        assert!(res.credit.is_none());
        let written = fs::read_to_string(&out).unwrap();
        assert!(written.contains(r#"width="64""#));
        assert!(written.contains(r#"height="64""#));
        assert!(written.contains(r#"viewBox="0 0 32 32""#));
        // Inner <rect> dimensions remain untouched while root <svg> resized.
        assert!(written.contains(r#"width="24" height="14""#));

        // Tinted electrical symbol.
        let tinted_out = out_dir.path().join("diode.svg");
        fetch(Path::new(""), "elec:diode#2563eb", &tinted_out, 48).unwrap();
        let tinted = fs::read_to_string(&tinted_out).unwrap();
        assert!(tinted.contains(r##"stroke="#2563eb""##));
        assert!(!tinted.contains("currentColor"));
    }

    #[test]
    fn illus_search_and_fetch_offline_via_cache() {
        let cache = tempfile::tempdir().unwrap();
        fsutil::write_atomic(
            &cache.path().join("illus-collections.json"),
            ILLUS_COLLECTIONS_JSON.as_bytes(),
        )
        .unwrap();
        fsutil::write_atomic(
            &cache.path().join("illus-search-automobile.json"),
            br#"{"icons":[]}"#,
        )
        .unwrap();
        fsutil::write_atomic(
            &cache.path().join("illus-search-car.json"),
            ILLUS_SEARCH_CAR_JSON.as_bytes(),
        )
        .unwrap();
        fsutil::write_atomic(
            &cache.path().join("illus-fluent-emoji-flat-car.svg"),
            ILLUS_COLORED_SVG.as_bytes(),
        )
        .unwrap();

        let ms = search(cache.path(), "illus", "car").unwrap();
        assert!(ms.len() >= 2);
        assert_eq!(ms[0].spec, "illus:fluent-emoji-flat/car");
        assert_eq!(ms[1].spec, "illus:noto/car");
        assert_eq!(ms[0].license, "MIT");
        assert!(ms.iter().all(|m| !m.spec.starts_with("illus:logos/")));

        let tram_count = ms.iter().filter(|m| m.spec.contains("/tram-car")).count();
        assert!(tram_count <= 2);

        let word_idx = ms
            .iter()
            .position(|m| m.spec.contains("/tram-car"))
            .unwrap();
        let prefix_idx = ms
            .iter()
            .position(|m| m.spec.contains("/card-index"))
            .unwrap();
        assert!(word_idx < prefix_idx);

        let out_dir = tempfile::tempdir().unwrap();
        let out = out_dir.path().join("car.svg");
        let res = fetch(cache.path(), "illus:fluent-emoji-flat/car", &out, 48).unwrap();
        let written = fs::read_to_string(&out).unwrap();
        assert!(written.contains(r##"fill="#f8312f""##));
        assert!(written.contains(r#"width="48""#));
        assert!(written.contains(r#"height="48""#));
        assert!(written.contains(r#"viewBox="0 0 32 32""#));
        let credit = res.credit.unwrap();
        assert_eq!(credit.asset, "illus:fluent-emoji-flat/car");
        assert_eq!(credit.license.as_deref(), Some("MIT"));
        assert_eq!(credit.author.as_deref(), Some("Microsoft Corporation"));

        // Shorthand illus:car resolves via cached search to fluent-emoji-flat/car.
        let short_out = out_dir.path().join("short.svg");
        let short = fetch(cache.path(), "illus:car", &short_out, 48).unwrap();
        assert_eq!(short.credit.unwrap().asset, "illus:fluent-emoji-flat/car");
        assert!(
            fetch(
                cache.path(),
                "illus:logos/car",
                &out_dir.path().join("bad.svg"),
                48
            )
            .unwrap_err()
            .contains("not an allowlisted")
        );
    }

    #[test]
    fn svg_normalization_and_sanitization() {
        let ok = normalize_svg(SAMPLE_SVG.as_bytes()).unwrap();
        let s = String::from_utf8(ok).unwrap();
        assert!(s.contains(r#"width="32" height="32" viewBox="0 0 32 32""#));

        for bad in [
            UNSAFE_SVG,
            r#"<svg viewBox="0 0 24 24" onload="evil()"><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><a href="javascript:alert(1)"><circle cx="12" cy="12" r="5"/></a></svg>"#,
            r#"<svg viewBox="0 0 24 24"><image href="https://evil.example/x.png"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><use xlink:href="http://evil.example/a.svg#id"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><path src="https://evil.example/x" d="M0 0"/></svg>"#,
            r#"<svg><circle cx="1" cy="1" r="1"/></svg>"#,
        ] {
            assert!(normalize_svg(bad.as_bytes()).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn invalid_spec_and_extension_rejection() {
        let tmp = tempfile::tempdir().unwrap();
        let out_svg = tmp.path().join("out.svg");
        let out_txt = tmp.path().join("out.txt");

        assert!(fetch(tmp.path(), "bogus:thing", &out_svg, 48).is_err());
        assert!(fetch(tmp.path(), "elec:does-not-exist", &out_svg, 48).is_err());
        assert!(
            fetch(tmp.path(), "elec:resistor#fff", &out_svg, 48)
                .unwrap_err()
                .contains("invalid tint")
        );
        assert!(fetch(tmp.path(), "elec:resistor", &out_txt, 48).is_err());
        assert!(fetch(tmp.path(), "ui:../escape", &out_svg, 48).is_err());
        assert!(fetch(tmp.path(), "geo:../escape", &out_svg, 48).is_err());
        assert!(fetch(tmp.path(), "wiki:", &out_svg, 48).is_err());
        assert!(fetch(tmp.path(), "illus:", &out_svg, 48).is_err());
    }

    #[test]
    fn remote_packs_mocked_http_and_credits() {
        let ep = Endpoints {
            lucide_index: "https://mock.test/ui/index.json".to_owned(),
            lucide_base: "https://mock.test/ui/icons".to_owned(),
            bioicons_index: "https://mock.test/bio/icons.json".to_owned(),
            bioicons_base: "https://mock.test/bio/icons".to_owned(),
            servier_search: "https://mock.test/servier/search?q=".to_owned(),
            servier_base: "https://mock.test/".to_owned(),
            wiki_api: "https://mock.test/w/api.php".to_owned(),
            infra_index: "https://mock.test/infra/icons.csv".to_owned(),
            infra_base: "https://mock.test/infra/".to_owned(),
            healthicons_index: "https://mock.test/med/meta-data.json".to_owned(),
            healthicons_base: "https://mock.test/med/svg".to_owned(),
            ..Endpoints::default()
        };
        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-data".to_vec();
        let fetcher = |url: &str| -> Result<(Vec<u8>, String), String> {
            match url {
                "https://mock.test/bio/icons.json" => Ok((
                    br#"[{"name":"mitochondria","category":"Cell_lines","license":"cc-by-3.0","author":"Servier","url":"https://smart.servier.com"},{"name":"fallback-plate","category":"Human","license":"cc-by-4.0","author":"Servier","url":""}]"#.to_vec(),
                    "application/json".to_owned(),
                )),
                "https://mock.test/bio/icons/cc-by-3.0/Cell_lines/mitochondria.svg" => Ok((
                    SAMPLE_SVG.as_bytes().to_vec(),
                    "image/svg+xml".to_owned(),
                )),
                "https://mock.test/med/meta-data.json" => Ok((
                    br#"[{"id":"heart","category":"body","title":"Heart","tags":["cardiac"]}]"#.to_vec(),
                    "application/json".to_owned(),
                )),
                "https://mock.test/med/svg/body/heart.svg" => Ok((
                    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 2h20v20H2z" fill="black"/></svg>"#.to_vec(),
                    "image/svg+xml".to_owned(),
                )),
                "https://mock.test/ui/index.json" => Ok((
                    br#"{"files":[{"name":"/icons/server.svg"},{"name":"/icons/bad.svg"}]}"#.to_vec(),
                    "application/json".to_owned(),
                )),
                "https://mock.test/ui/icons/server.svg" => Ok((
                    SAMPLE_SVG.as_bytes().to_vec(),
                    "image/svg+xml".to_owned(),
                )),
                "https://mock.test/ui/icons/bad.svg" => Ok((
                    UNSAFE_SVG.as_bytes().to_vec(),
                    "image/svg+xml".to_owned(),
                )),
                "https://mock.test/infra/icons.csv" => Ok((
                    b"Cloud,Title,URL\nContainer,Kubernetes,https://mock.test/infra/icons/k8s.svg\n".to_vec(),
                    "text/csv".to_owned(),
                )),
                "https://mock.test/infra/icons/k8s.svg" => Ok((
                    SAMPLE_SVG.as_bytes().to_vec(),
                    "image/svg+xml".to_owned(),
                )),
                "https://mock.test/servier/search?q=fallback-plate" => Ok((
                    br#"<img src="https:\/\/smart.servier.com\/wp-content\/uploads\/2020\/01\/fallback_plate.png">"#.to_vec(),
                    "text/html".to_owned(),
                )),
                "https://mock.test/wp-content/uploads/2020/01/fallback_plate.png" => {
                    Ok((png_bytes.clone(), "image/png".to_owned()))
                }
                u if u.starts_with("https://mock.test/w/api.php") => Ok((
                    br##"{"query":{"pages":{"101":{"title":"File:Body cavities.svg","imageinfo":[{"url":"https://mock.test/files/body.svg","descriptionurl":"https://commons.wikimedia.org/wiki/File:Body_cavities.svg","mime":"image/svg+xml","extmetadata":{"LicenseShortName":{"value":"CC BY-SA 3.0"},"Artist":{"value":"<a href=\"#\">OpenStax</a>"}}}]}}}}"##.to_vec(),
                    "application/json".to_owned(),
                )),
                "https://mock.test/files/body.svg" => Ok((
                    SAMPLE_SVG.as_bytes().to_vec(),
                    "image/svg+xml".to_owned(),
                )),
                _ => Err(format!("not found: {url}")),
            }
        };

        let cache = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();

        let bio_ms = search_with(cache.path(), "bio", "mito", &ep, &fetcher).unwrap();
        assert_eq!(bio_ms[0].matched.spec, "bio:mitochondria");
        let bio_res = fetch_with(
            cache.path(),
            "bio:mitochondria",
            &dir.path().join("mito.svg"),
            48,
            &ep,
            &fetcher,
        )
        .unwrap();
        let credit = bio_res.credit.unwrap();
        assert_eq!(credit.author.as_deref(), Some("Servier"));
        assert_eq!(credit.license.as_deref(), Some("cc-by-3.0"));

        let med_res = fetch_with(
            cache.path(),
            "med:heart#ff0000",
            &dir.path().join("heart.svg"),
            64,
            &ep,
            &fetcher,
        )
        .unwrap();
        assert!(med_res.credit.is_none());
        let med_svg = fs::read_to_string(dir.path().join("heart.svg")).unwrap();
        assert!(med_svg.contains(r##"fill="#ff0000""##));

        assert!(
            fetch_with(
                cache.path(),
                "ui:bad",
                &dir.path().join("bad.svg"),
                48,
                &ep,
                &fetcher
            )
            .is_err()
        );

        let fb_res = fetch_with(
            cache.path(),
            "servier:fallback-plate",
            &dir.path().join("fb.png"),
            48,
            &ep,
            &fetcher,
        )
        .unwrap();
        assert_eq!(fb_res.credit.unwrap().license.as_deref(), Some("CC BY 4.0"));
        assert_eq!(fs::read(dir.path().join("fb.png")).unwrap(), png_bytes);

        let batch_dir = tempfile::tempdir().unwrap();
        let specs = vec![
            "server=ui:server#2563eb".to_owned(),
            "k8s=infra:kubernetes".to_owned(),
        ];
        let batch =
            resolve_batch_with(cache.path(), batch_dir.path(), &specs, 64, &ep, &fetcher).unwrap();
        assert_eq!(batch.len(), 2);
        assert!(batch_dir.path().join("server.svg").is_file());
        assert!(batch_dir.path().join("k8s.svg").is_file());

        let wiki_ms = search_with(cache.path(), "wiki", "body", &ep, &fetcher).unwrap();
        assert_eq!(wiki_ms[0].matched.spec, "wiki:Body_cavities.svg");
        let wiki_res = fetch_with(
            cache.path(),
            &wiki_ms[0].matched.spec,
            &dir.path().join("wiki.svg"),
            48,
            &ep,
            &fetcher,
        )
        .unwrap();
        assert_eq!(wiki_res.credit.unwrap().author.as_deref(), Some("OpenStax"));
    }

    #[test]
    fn a_busy_commons_search_is_asked_again_and_never_reads_as_no_result() {
        let busy = br#"{"error":{"code":"cirrussearch-too-busy-error","info":"busy"}}"#;
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let once = |_: &str| {
            let first = asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
            let body: &[u8] = if first {
                busy
            } else {
                br#"{"query":{"pages":{}}}"#
            };
            Ok((body.to_vec(), "application/json".to_owned()))
        };
        assert!(wiki_query("x", &once, &[Duration::ZERO]).is_ok());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);

        let always = |_: &str| Ok((busy.to_vec(), "application/json".to_owned()));
        let error = wiki_query("x", &always, &[Duration::ZERO]).err().unwrap();
        assert!(error.contains("too busy"), "{error}");
    }

    #[test]
    fn wiki_open_license_policy() {
        for lic in [
            "CC0",
            "Public domain",
            "PD-USGov",
            "CC BY 4.0",
            "CC BY-SA 3.0",
            "MIT",
            "BSD-3-Clause",
            "Apache-2.0",
            "ISC",
            "MPL-2.0",
            "GPLv3",
            "LGPL",
            "GFDL",
            "Free Art License",
            "FAL",
            "OGL v3.0",
            "Licence Ouverte",
            "Unlicense",
            "Zlib",
            "Copyrighted free use",
            "No restrictions",
        ] {
            assert!(wiki_open_license(lic), "expected {lic:?} to be allowed");
        }
        for lic in [
            "",
            "Fair use",
            "Non-free logo",
            "All rights reserved",
            "CC BY-NC 4.0",
            "CC BY-ND 4.0",
            "Proprietary",
        ] {
            assert!(!wiki_open_license(lic), "expected {lic:?} to be denied");
        }
    }
}
