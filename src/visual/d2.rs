//! Carrel's D2 house style, around the `d2` program: sketch mode, semantic
//! classes, icons, theme colours that follow light and dark mode, and a legend.

use super::Text;
use super::source::{self, Directives, FetchIcon};
use super::theme::{
    ColorAccent, ColorAccentSoft, ColorBG, ColorBad, ColorBadSoft, ColorInk, ColorMuted, ColorOK,
    ColorOKSoft, ColorRule, ColorRuleStrong, ColorSurface, ColorSurface2, ColorWarn, ColorWarnSoft,
    esc, math_attr, plain_math_fallback,
};
use super::util::html_unescape;
use base64::Engine as _;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

/// Standard classes and neutral colours, put before every source.
pub const PRELUDE: &str = r##"vars: { d2-config: { theme-overrides: { N1: "#0F172A"; N2: "#1E293B"; N3: "#475569"; N4: "#94A3B8"; N5: "#CBD5E1"; N6: "#FFFFFF"; N7: "#FFFFFF"; B1: "#2563EB"; B2: "#2563EB"; B3: "#FFFFFF"; B4: "#FFFFFF"; B5: "#FFFFFF"; B6: "#FFFFFF" } } }
classes: {
  focus: { style: { fill: "#EFF6FF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 8 } }
  external: { style: { fill: "transparent"; stroke: "#94A3B8"; stroke-dash: 4; border-radius: 8 } }
  ok: { style: { fill: "#ECF8F0"; stroke: "#15803D"; stroke-width: 2; border-radius: 8 } }
  warn: { style: { fill: "#FDF6E3"; stroke: "#A15C07"; stroke-width: 2; border-radius: 8 } }
  danger: { style: { fill: "#FDF0F0"; stroke: "#B91C1C"; stroke-width: 2; border-radius: 8 } }
  muted: { style: { fill: "transparent"; stroke: "#CBD5E1"; stroke-dash: 3; border-radius: 8 } }
  c4_person: { shape: person; style: { fill: "#FFFFFF"; stroke: "#1D4ED8"; stroke-width: 2 } }
  c4_system: { style: { fill: "transparent"; stroke: "#1D4ED8"; stroke-width: 2; border-radius: 8 } }
  c4_container: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 8; double-border: true } }
  c4_component: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 6 } }
  c4_db: { shape: cylinder; style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2 } }
  c4_boundary: { style: { fill: "transparent"; stroke: "#94A3B8"; stroke-width: 2; stroke-dash: 5; border-radius: 10 } }
  c4_optional: { style: { fill: "transparent"; stroke: "#94A3B8"; stroke-width: 2; stroke-dash: 5; border-radius: 8 } }
  folder: { shape: package; style: { fill: "#FFFFFF"; stroke: "#64748B"; stroke-width: 2 } }
  cloud: { shape: cloud; style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2 } }
  container: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 8; double-border: true } }
  server: { style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2; border-radius: 6; multiple: true } }
  db: { shape: cylinder; style: { fill: "#FFFFFF"; stroke: "#2563EB"; stroke-width: 2 } }
  queue: { shape: queue; style: { fill: "#FFFFFF"; stroke: "#A15C07"; stroke-width: 2 } }
  doc: { shape: document; style: { fill: "#FFFFFF"; stroke: "#64748B"; stroke-width: 2 } }
  service: { shape: hexagon; style: { fill: "#FFFFFF"; stroke: "#15803D"; stroke-width: 2 } }
  actor: { shape: person; style: { fill: "#FFFFFF"; stroke: "#1D4ED8"; stroke-width: 2 } }
  decision: { shape: diamond; style: { fill: "#FFFFFF"; stroke: "#A15C07"; stroke-width: 2 } }
  storage: { shape: stored_data; style: { fill: "#FFFFFF"; stroke: "#64748B"; stroke-width: 2 } }
  card: { style: { fill: "#FFFFFF"; stroke: "#CBD5E1"; stroke-width: 2; border-radius: 8 } }
  flow: { style: { animated: true; stroke-width: 2 } }
}
"##;

#[derive(Debug, Default)]
pub struct Prepared {
    pub text: String,
    pub args: Vec<String>,
    pub legend: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

/// Deepest `{ ... }` nesting outside strings and comments.
fn depth(source: &str) -> usize {
    let (mut depth, mut deepest) = (0_usize, 0);
    for line in source.lines() {
        let mut quote = None;
        for c in line.chars() {
            match (quote, c) {
                (Some(q), _) if q == c => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '#') => break,
                (None, '{') => {
                    depth += 1;
                    deepest = deepest.max(depth);
                }
                (None, '}') => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    deepest
}

/// Values given to `key:` anywhere in the source, with their byte range.
fn values<'a>(source: &'a str, key: &str) -> Vec<(usize, usize, &'a str)> {
    let mut out = Vec::new();
    for (at, _) in source.match_indices(key) {
        let before = source[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        let rest = &source[at + key.len()..];
        let Some(value) = rest.trim_start_matches(' ').strip_prefix(':') else {
            continue;
        };
        let value = value.trim_start_matches(' ');
        let start = source.len() - value.len();
        let len = match value.chars().next() {
            Some(q @ ('"' | '\'')) => match value[1..].find(q) {
                Some(end) => end + 2,
                None => continue,
            },
            _ => value.find(['\n', ';', '}', '{']).unwrap_or(value.len()),
        };
        let text = value[..len].trim().trim_matches(['"', '\'']);
        out.push((start, start + value[..len].trim_end().len(), text));
    }
    out
}

/// A dashed frame (SVG as a data URI) where a picture is missing.
const NO_PICTURE: &str = "\"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCA0OCA0OCI+PHJlY3QgeD0iNCIgeT0iNCIgd2lkdGg9IjQwIiBoZWlnaHQ9IjQwIiByeD0iNiIgZmlsbD0ibm9uZSIgc3Ryb2tlPSIjOTRBM0I4IiBzdHJva2Utd2lkdGg9IjIiIHN0cm9rZS1kYXNoYXJyYXk9IjQgMyIvPjwvc3ZnPg==\"";

/// Inlines icons as data URIs, since the program never sees Carrel's folders.
fn place_icons(
    source: &str,
    dir: &Path,
    fetch: FetchIcon<'_>,
    d: &Directives,
    warnings: &mut Vec<String>,
) -> String {
    let icons: Vec<_> = values(source, "icon")
        .into_iter()
        .filter(|(_, _, v)| {
            source::is_icon_spec(v) || v.starts_with("assets/") || v.starts_with("icons/")
        })
        .collect();
    let mut wanted = d.assets.clone();
    wanted.extend(
        icons
            .iter()
            .filter(|(_, _, v)| source::is_icon_spec(v))
            .map(|(_, _, v)| (source::alias_for(v), (*v).to_owned())),
    );
    warnings.extend(source::fetch_icons(dir, &wanted, fetch));
    let image_shapes = values(source, "shape")
        .iter()
        .any(|(_, _, v)| *v == "image");
    let mut out = String::with_capacity(source.len());
    let mut last = 0;
    for (start, end, value) in icons {
        out.push_str(&source[last..start]);
        last = end;
        let file = if source::is_icon_spec(value) {
            source::icon_file(dir, &source::alias_for(value)).map(|f| format!("assets/{f}"))
        } else {
            let stem = value
                .strip_prefix("assets/")
                .and_then(|f| f.rsplit_once('.'));
            stem.and_then(|(s, _)| source::icon_file(dir, s))
                .map(|f| format!("assets/{f}"))
                .or_else(|| Some(value.to_owned()))
        };
        let bytes = file.as_ref().and_then(|f| {
            let path = crate::fsutil::safe_join(dir, f).ok()?;
            std::fs::read(path).ok()
        });
        match (file, bytes) {
            (Some(file), Some(bytes)) => {
                let kind = match file.rsplit('.').next() {
                    Some("png") => "png",
                    Some("jpg" | "jpeg") => "jpeg",
                    _ => "svg+xml",
                };
                out.push_str(&format!(
                    "\"data:image/{kind};base64,{}\"",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                ));
            }
            _ => {
                if !source::is_icon_spec(value) {
                    warnings.push(format!("icon file {value} does not exist"));
                }
                // An image shape cannot be drawn without a picture.
                out.push_str(if image_shapes { NO_PICTURE } else { "null" });
            }
        }
    }
    out.push_str(&source[last..]);
    out
}

/// The room between columns that the arrow labels of a grid need. D2 itself keeps
/// 40 px whatever they say, and prints longer ones over the boxes.
fn grid_gap(source: &str) -> Option<usize> {
    let (mut depth, mut grid, mut longest) = (0_usize, false, 0);
    for line in source.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if depth == 0 {
            if line.starts_with("horizontal-gap") || line.starts_with("grid-gap") {
                return None;
            }
            grid |= line.starts_with("grid-columns") || line.starts_with("grid-rows");
            let arrow = ["->", "<-", "--"].iter().filter_map(|a| line.find(a)).min();
            if let Some((_, label)) = arrow.and_then(|at| line[at..].split_once(':')) {
                let label = label.split(['{', ';']).next().unwrap_or(label);
                let rows = label.trim().trim_matches(['"', '\'']).split("\\n");
                longest = longest.max(rows.map(|r| r.trim().chars().count()).max().unwrap_or(0));
            }
        }
        depth = (depth + line.matches('{').count()).saturating_sub(line.matches('}').count());
    }
    (grid && longest > 0).then(|| (longest * 8 + 40).min(260))
}

pub fn prepare(raw: &str, dir: &Path, lang: &str, fetch: FetchIcon<'_>) -> Prepared {
    let raw = raw.replace("\r\n", "\n");
    let d = source::directives(&raw);
    let mut warnings = Vec::new();
    let mut body = place_icons(&raw, dir, fetch, &d, &mut warnings);
    let table = values(&raw, "shape")
        .iter()
        .any(|(_, _, v)| matches!(*v, "sql_table" | "class"));
    let boards = raw.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("steps:") || l.starts_with("scenarios:")
    });
    if let Some(gap) = grid_gap(&raw).filter(|_| !boards) {
        body.push_str(&format!("\nhorizontal-gap: {gap}\n"));
    }
    let mut args: Vec<String> = ["--theme=1", "--pad=14", "--no-xml-tag"]
        .map(str::to_owned)
        .into();
    let elk = match d.layout.as_str() {
        "elk" => true,
        "dagre" => false,
        _ => depth(&raw) >= 2 && !boards,
    };
    args.push(format!("--layout={}", if elk { "elk" } else { "dagre" }));
    // Hand-drawn by default; tables and class boxes need crisp text.
    if d.sketch.unwrap_or(!table) {
        args.push("--sketch".to_owned());
    }
    if boards {
        args.push(format!(
            "--animate-interval={}",
            d.animate_ms.unwrap_or(1600)
        ));
    }
    args.extend(["-".to_owned(), "-".to_owned()]);
    let legend = if d.no_legend {
        Vec::new()
    } else if d.legend.is_empty() {
        infer_legend(&raw, lang)
    } else {
        d.legend
    };
    Prepared {
        text: format!("{PRELUDE}{body}"),
        args,
        legend,
        warnings,
    }
}

/// `err: ... -:12:5: message` with the prelude's lines taken off.
pub fn error_text(file: &str, stderr: &str) -> String {
    let skip = PRELUDE.lines().count();
    let mut out: Vec<String> = Vec::new();
    for line in stderr.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let found = line.match_indices("-:").find_map(|(at, _)| {
            let mut parts = line[at + 2..].splitn(3, ':');
            let row: usize = parts.next()?.parse().ok()?;
            let column: usize = parts.next()?.parse().ok()?;
            Some((row, column, parts.next()?.trim()))
        });
        let text = match found {
            Some((row, column, message)) => {
                format!(
                    "{file}:{}:{column}: {message}",
                    row.saturating_sub(skip).max(1)
                )
            }
            None => format!("{file}: {line}"),
        };
        if !out.contains(&text) {
            out.push(text);
        }
    }
    if out.is_empty() {
        out.push(format!("{file}: D2 failed"));
    }
    out.join("\n")
}

const MEANINGS: &[(&str, &str, &str)] = &[
    ("focus", "Key element", "Élément clé"),
    ("external", "External", "Externe"),
    ("ok", "Works / accepted", "Valide / accepté"),
    ("warn", "Take care", "Attention"),
    ("danger", "Error / risk", "Erreur / risque"),
    ("muted", "Background", "Contexte"),
    ("c4_person", "Person", "Acteur"),
    ("c4_system", "System", "Système"),
    ("c4_container", "Container", "Conteneur"),
    ("c4_component", "Component", "Composant"),
    ("c4_db", "Database", "Base de données"),
    ("c4_boundary", "Boundary", "Frontière"),
    ("c4_optional", "Optional", "Optionnel"),
    ("folder", "Folder / package", "Dossier / paquet"),
    ("cloud", "Cloud / network", "Cloud / réseau"),
    ("container", "Container", "Conteneur"),
    ("server", "Server / cluster", "Serveur / cluster"),
    ("db", "Database", "Base de données"),
    ("queue", "Queue / stream", "File / flux"),
    ("doc", "Document", "Document"),
    ("service", "Service", "Service"),
    ("actor", "Actor", "Acteur"),
    ("decision", "Decision", "Décision"),
    ("storage", "Storage", "Stockage"),
];

fn infer_legend(raw: &str, lang: &str) -> Vec<(String, String)> {
    let mut names: Vec<&str> = Vec::new();
    let classes = values(raw, "class").into_iter().map(|(_, _, v)| v);
    let shapes = values(raw, "shape")
        .into_iter()
        .filter_map(|(_, _, v)| match v {
            "cylinder" => Some("db"),
            "cloud" => Some("cloud"),
            "package" => Some("folder"),
            "queue" => Some("queue"),
            "person" => Some("actor"),
            "diamond" => Some("decision"),
            "hexagon" => Some("service"),
            "document" => Some("doc"),
            "stored_data" => Some("storage"),
            _ => None,
        });
    let used: Vec<&str> = classes.chain(shapes).collect();
    for (name, ..) in MEANINGS {
        if used.contains(name) {
            names.push(name);
        }
    }
    let coloured = names.iter().any(|n| {
        matches!(*n, "focus" | "external" | "ok" | "warn" | "danger") || n.starts_with("c4_")
    });
    if names.len() < 2 && !coloured {
        return Vec::new();
    }
    MEANINGS
        .iter()
        .filter(|(name, ..)| names.contains(name))
        .map(|(name, en, fr)| {
            (
                (*name).to_owned(),
                (if lang == "fr" { *fr } else { *en }).to_owned(),
            )
        })
        .collect()
}

/// Fixed colours to theme colours, so figures follow light and dark mode.
fn theme_colour(hex: &str) -> Option<&'static str> {
    Some(match hex.to_ascii_lowercase().as_str() {
        "#eff6ff" | "#dbeafe" => ColorAccentSoft,
        "#2563eb" | "#1d4ed8" => ColorAccent,
        "#ecf8f0" => ColorOKSoft,
        "#15803d" => ColorOK,
        "#fdf6e3" => ColorWarnSoft,
        "#a15c07" => ColorWarn,
        "#fdf0f0" => ColorBadSoft,
        "#b91c1c" => ColorBad,
        "#ffffff" => ColorBG,
        "#fafafa" | "#f8fafc" | "#eef1f8" => ColorSurface,
        "#f4f4f5" | "#f1f5f9" | "#dee1eb" => ColorSurface2,
        "#e2e8f0" => ColorRule,
        "#d4d4d8" | "#cbd5e1" | "#cfd2dd" | "#94a3b8" | "#9499ab" => ColorRuleStrong,
        "#64748b" | "#676c7e" | "#475569" => ColorMuted,
        "#0f172a" | "#0a0f25" | "#1e293b" | "#18181b" | "#000000" => ColorInk,
        _ => return None,
    })
}

fn recolour(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + svg.len() / 8);
    let mut rest = svg;
    while let Some(at) = rest.find('#') {
        out.push_str(&rest[..at]);
        let token = &rest[at..];
        let hex = token
            .get(..7)
            .filter(|h| h[1..].bytes().all(|b| b.is_ascii_hexdigit()))
            .filter(|_| !token[7..].starts_with(|c: char| c.is_ascii_hexdigit()));
        match hex.and_then(theme_colour) {
            Some(var) => {
                out.push_str(var);
                rest = &token[7..];
            }
            None => {
                out.push('#');
                rest = &token[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

const CSS: &str = "
.d2-svg > rect.fill-N7 { fill: transparent !important; }
.d2-svg text.fill-N1, .d2-svg text.fill-N2, .d2-svg text.fill-N3, .d2-svg text.fill-AA2, .d2-svg text.fill-B2 { fill: var(--diag-ink, #18181b) !important; }
.d2-svg text.fill-N7 { fill: var(--diag-bg, #ffffff) !important; }
.d2-svg text.text-italic { font-style: normal !important; font-weight: 600; }
.d2-svg [class*=\"sketch-overlay-\"] { opacity: .08; mix-blend-mode: normal; }
";

/// `<g class="<base64 id>"><g class="shape"` marks a shape: name it for exams.
fn name_regions(svg: &str, terms: &HashMap<String, String>) -> String {
    const OPEN: &str = "<g class=\"";
    let mut out = String::with_capacity(svg.len() + 1024);
    let mut last = 0;
    for (at, _) in svg.match_indices(OPEN) {
        let rest = &svg[at + OPEN.len()..];
        let Some(quote) = rest.find('"') else { break };
        let Some(close) = rest.find('>') else { break };
        if !rest[close + 1..].starts_with("<g class=\"shape\"") {
            continue;
        }
        let token = rest[..quote].split(' ').next().unwrap_or("");
        let Some(id) = base64::engine::general_purpose::URL_SAFE
            .decode(token)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
        else {
            continue;
        };
        let id = html_unescape(&id);
        let end = at + OPEN.len() + close;
        out.push_str(&svg[last..end]);
        out.push_str(&format!(" data-region=\"{}\"", esc(&id)));
        if let Some(term) = terms.get(&id) {
            out.push_str(&format!(" data-term=\"{}\"", esc(term)));
        }
        last = end;
    }
    out.push_str(&svg[last..]);
    out
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Labels {
    labels: HashMap<String, Text>,
    terms: HashMap<String, String>,
}

/// Swaps in translated labels and marks math for the reader page.
fn translate(svg: &str, sidecar: &Labels, lang: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find("<text") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (Some(open), Some(end)) = (rest.find('>'), rest.find("</text>")) else {
            break;
        };
        let inner = &rest[open + 1..end.max(open + 1)];
        if inner.contains('<') {
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let plain = html_unescape(inner);
        let known = sidecar.labels.iter().find(|(id, text)| {
            id.as_str() == plain.trim()
                || ["en", "fr"]
                    .iter()
                    .any(|l| text.resolve(l, "en") == plain.trim())
        });
        let mut attrs = String::new();
        let mut words = plain.clone();
        if let Some((id, text)) = known {
            attrs.push_str(&format!(" data-label-id=\"{}\"", esc(id)));
            if let Some(term) = sidecar.terms.get(id) {
                attrs.push_str(&format!(" data-term=\"{}\"", esc(term)));
            }
            words = text.resolve(lang, "en");
        }
        let math = math_attr(&words);
        if !math.is_empty() {
            attrs.push_str(&math);
            words = plain_math_fallback(&words);
        }
        out.push_str(&rest[..open]);
        out.push_str(&attrs);
        out.push('>');
        out.push_str(&esc(&words));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn swatch(class: &str) -> (&'static str, &'static str, &'static str) {
    const DASHED: &str = " stroke-dasharray=\"4 3\"";
    match class {
        "focus" | "c4_system" | "c4_person" | "cloud" | "actor" => {
            (ColorAccentSoft, ColorAccent, "")
        }
        "c4_container" | "c4_component" | "c4_db" | "container" | "server" | "db" => {
            (ColorBG, ColorAccent, "")
        }
        "c4_boundary" | "c4_optional" | "external" | "muted" => {
            (ColorSurface, ColorRuleStrong, DASHED)
        }
        "ok" | "service" => (ColorOKSoft, ColorOK, ""),
        "warn" | "queue" | "decision" => (ColorWarnSoft, ColorWarn, ""),
        "danger" => (ColorBadSoft, ColorBad, ""),
        "folder" | "doc" | "storage" => (ColorSurface, ColorMuted, ""),
        _ => (ColorSurface2, ColorRuleStrong, ""),
    }
}

/// A key under the drawing, sized to stay readable when the figure is scaled.
fn add_legend(svg: String, entries: &[(String, String)]) -> String {
    let Some((from, to, w, h)) = view_box(&svg) else {
        return svg;
    };
    let scale = (w / 820.0).clamp(0.85, 2.2);
    let (size, row_h, pad) = (13.0 * scale, 24.0 * scale, 12.0 * scale);
    let width = |text: &str| text.chars().count() as f64 * 7.4 * scale + size + 30.0 * scale;
    let full = entries
        .iter()
        .map(|(_, t)| width(t))
        .fold(w, |a, b| a.max(b + 2.0 * pad));
    let (mut x, mut y) = (pad, h + pad);
    let mut marks = format!(
        "<g class=\"carrel-legend\"><path d=\"M0 {h:.1}H{full:.1}\" stroke=\"{ColorRule}\" stroke-width=\"{:.1}\"/>",
        1.2 * scale
    );
    for (class, text) in entries {
        if x > pad && x + width(text) > full - pad {
            x = pad;
            y += row_h;
        }
        let (fill, stroke, dash) = swatch(class);
        marks.push_str(&format!(
            "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{size:.1}\" height=\"{size:.1}\" rx=\"3\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{:.1}\"{dash}/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{size:.1}\" font-family=\"var(--diag-font-sans, system-ui, sans-serif)\" fill=\"{ColorInk}\">{}</text>",
            1.6 * scale,
            x + size + 7.0 * scale,
            y + size * 0.85,
            esc(text)
        ));
        x += width(text);
    }
    marks.push_str("</g>");
    let mut out = format!(
        "{}viewBox=\"0 0 {full:.0} {:.0}\"{}",
        &svg[..from],
        y + row_h,
        &svg[to..]
    );
    if let Some(at) = out.rfind("</svg>") {
        out.insert_str(at, &marks);
    }
    out
}

/// The outer `viewBox` attribute: its byte range, width and height.
fn view_box(svg: &str) -> Option<(usize, usize, f64, f64)> {
    let from = svg.find("viewBox=\"")?;
    let to = from + 9 + svg[from + 9..].find('"')? + 1;
    let n: Vec<f64> = svg[from + 9..to - 1]
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    (n.len() == 4 && n[2] > 0.0 && n[3] > 0.0).then(|| (from, to, n[2], n[3]))
}

pub fn finish(svg: &str, file: &Path, lang: &str, prepared: &Prepared) -> String {
    let sidecar: Labels = std::fs::read(file.with_extension("labels.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut out = recolour(svg);
    if let Some(at) = out.rfind("]]></style>").or_else(|| out.rfind("</style>")) {
        out.insert_str(at, CSS);
    }
    out = name_regions(&out, &sidecar.terms);
    out = translate(&out, &sidecar, lang);
    if !prepared.legend.is_empty() {
        out = add_legend(out, &prepared.legend);
    }
    source::with_warnings(out, &prepared.warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline(_: &str, _: &Path) -> Result<Option<super::super::Credit>, String> {
        Err("offline".to_owned())
    }

    fn ready(source: &str) -> Prepared {
        prepare(source, tempfile::tempdir().unwrap().path(), "en", &offline)
    }

    #[test]
    fn sketch_is_the_default_except_for_tables() {
        assert!(ready("a -> b").args.contains(&"--sketch".to_owned()));
        assert!(
            !ready("t: { shape: sql_table }")
                .args
                .contains(&"--sketch".to_owned())
        );
        assert!(
            !ready("# carrel: sketch=false\na -> b")
                .args
                .contains(&"--sketch".to_owned())
        );
        assert!(
            ready("a: { b: { c } }")
                .args
                .contains(&"--layout=elk".to_owned())
        );
        assert!(
            ready("a\nsteps: { 1: { a -> b } }")
                .args
                .contains(&"--animate-interval=1600".to_owned())
        );
    }

    #[test]
    fn a_grid_leaves_room_for_its_arrow_labels() {
        let grid = "grid-columns: 2\na: { class: ok }\na -> b: mostly down { class: ok }";
        assert!(ready(grid).text.ends_with("\nhorizontal-gap: 128\n"));
        for own in [
            "a -> b: x",
            "grid-columns: 2\na -> b",
            "grid-gap: 9\ngrid-rows: 1\na -> b: x",
        ] {
            assert!(!ready(own).text.contains("horizontal-gap"), "{own}");
        }
    }

    #[test]
    fn legend_is_inferred_from_classes_and_shapes() {
        let p = ready("a: { class: focus }\nb: { shape: cylinder }\na -> b");
        let names: Vec<_> = p.legend.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(names, ["focus", "db"]);
        assert!(ready("a -> b").legend.is_empty());
        assert!(
            ready("# carrel: legend=none\na: { class: focus }")
                .legend
                .is_empty()
        );
    }

    #[test]
    fn missing_icons_never_block_the_drawing() {
        let p = ready("a: A { icon: tech:rust }\nb: { icon: \"assets/no.svg\" }");
        assert!(
            p.text.ends_with("a: A { icon: null }\nb: { icon: null }"),
            "{}",
            p.text
        );
        assert_eq!(p.warnings.len(), 2, "{:?}", p.warnings);
        let picture = ready("s: { icon: illus:sun; shape: image }");
        assert!(picture.text.contains("icon: \"data:image/svg+xml;base64,"));
    }

    #[test]
    fn output_follows_the_theme_and_names_shapes() {
        let svg = "<svg viewBox=\"0 0 400 100\"><svg class=\"d2-svg\"><style>.x{fill:#0F172A}</style><g class=\"Y29vcmQ= focus\"><g class=\"shape\" ><rect fill=\"#EFF6FF\"/></g></g><g class=\"KGEp\"><path/></g></svg></svg>";
        let p = Prepared {
            legend: vec![("focus".into(), "Leader".into())],
            ..Default::default()
        };
        let out = finish(svg, Path::new("/nonexistent/a.d2"), "en", &p);
        assert!(out.contains("data-region=\"coord\""), "{out}");
        assert_eq!(out.matches("data-region").count(), 1);
        assert!(out.contains("fill=\"var(--diag-accent-soft, #eff6ff)\""));
        assert!(out.contains(">Leader</text>"));
        assert!(!out.contains("0 0 400 100"));
    }

    #[test]
    fn error_lines_point_into_the_authors_file() {
        let row = PRELUDE.lines().count() + 2;
        let text = error_text(
            "a.d2",
            &format!("err: failed to compile -: -:{row}:9: unknown shape \"nope\""),
        );
        assert_eq!(text, "a.d2:2:9: unknown shape \"nope\"");
    }
}
