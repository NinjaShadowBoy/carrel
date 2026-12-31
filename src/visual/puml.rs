//! Turns PlantUML source into Carrel's house style: the shared theme is added
//! when missing, logos are fetched, and colours always come with a legend.

use super::source::{self, FetchIcon};
use std::path::Path;

/// Style name, colour in `assets/carrel.iuml`, and its default meaning.
const STYLES: &[(&str, &str, &str, &str)] = &[
    ("focus", "#C2410C", "Main idea", "Idée principale"),
    ("primary", "#2563EB", "Important", "Important"),
    ("ok", "#15803D", "Works / accepted", "Valide / accepté"),
    ("warn", "#B45309", "Take care", "Attention"),
    ("danger", "#B91C1C", "Error / risk", "Erreur / risque"),
    ("muted", "#94A3B8", "Background", "Contexte"),
    (
        "external",
        "#94A3B8",
        "Outside the system",
        "Hors du système",
    ),
];

#[derive(Debug, Default)]
pub struct Prepared {
    pub text: String,
    /// Lines added right after `@start`, to correct error positions.
    pub added: usize,
    pub warnings: Vec<String>,
    /// Bytes of the pictures used, so a changed picture means a new drawing.
    pub icons: Vec<u8>,
}

fn uses_style(source: &str, name: &str) -> bool {
    source.match_indices("<<").any(|(at, _)| {
        source[at + 2..]
            .split_once(">>")
            .is_some_and(|(inside, _)| inside.trim().eq_ignore_ascii_case(name))
    })
}

fn is_c4(source: &str) -> bool {
    [
        "System_Boundary(",
        "Container(",
        "ContainerDb(",
        "Container_Boundary(",
        "Component(",
        "Person(",
        "System(",
        "System_Ext(",
    ]
    .iter()
    .any(|call| source.contains(call))
}

/// Legend rows for the C4 border colours this diagram uses, written with the
/// macros of `carrel-c4.iuml`.
fn c4_legend(source: &str, lang: &str) -> Vec<String> {
    let fr = lang == "fr";
    let calls = |names: &[&str]| {
        names.iter().any(|name| {
            source.match_indices(name).any(|(at, _)| {
                source[at + name.len()..].starts_with('(')
                    && !source[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')
            })
        })
    };
    let kinds: [(&[&str], &str, &str, &str); 5] = [
        (&["Person"], "$C_PERSON", "Person", "Personne"),
        (
            &["System", "SystemDb", "SystemQueue"],
            "$C_SYSTEM",
            "System",
            "Système",
        ),
        (
            &["Container", "ContainerDb", "ContainerQueue"],
            "$C_CONTAINER",
            "Container",
            "Conteneur",
        ),
        (
            &["Component", "ComponentDb", "ComponentQueue"],
            "$C_COMPONENT",
            "Component",
            "Composant",
        ),
        (
            &["Person_Ext", "System_Ext", "SystemDb_Ext", "Container_Ext"],
            "$C_EXTERNAL",
            "Outside our system",
            "Hors de notre système",
        ),
    ];
    let mut rows: Vec<String> = kinds
        .iter()
        .filter(|(names, ..)| calls(names))
        .map(|(_, colour, en, french)| {
            format!(
                "$key_colour({colour}, \"{}\")",
                if fr { french } else { en }
            )
        })
        .collect();
    if source.contains("\"focus\"") {
        let words = if fr { "Idée principale" } else { "Main idea" };
        rows.push(format!("$key_colour($C_FOCUS, \"{words}\")"));
    }
    if source.contains("\"optional\"") {
        let words = if fr { "Optionnel" } else { "Optional" };
        rows.push(format!("$key_line(\"- - -\", \"{words}\")"));
    }
    if !rows.is_empty() {
        rows.insert(
            0,
            format!("$key_title(\"{}\")", if fr { "Légende" } else { "Key" }),
        );
    }
    rows
}

/// Makes an icon safe for PlantUML and returns the size PlantUML gives it.
/// PlantUML scales a picture by adding a `transform` to its first `<g>`, which
/// breaks the file when that group already has one, so a plain group goes first.
fn ready_svg(path: &Path, bytes: &[u8]) -> f64 {
    let svg = String::from_utf8_lossy(bytes);
    let Some(open) = svg.find("<svg") else {
        return 32.0;
    };
    let Some(end) = svg[open..].find('>').map(|at| open + at + 1) else {
        return 32.0;
    };
    if !svg[end..].starts_with("<g><")
        && let Some(close) = svg.rfind("</svg>").filter(|close| *close >= end)
    {
        let wrapped = format!(
            "{}<g>{}</g></svg>",
            &svg[..end],
            svg[end..close].trim_start()
        );
        if let Err(error) = crate::fsutil::write_atomic(path, wrapped.as_bytes()) {
            tracing::warn!(file = %path.display(), %error, "icon could not be prepared");
        }
    }
    svg[open..end]
        .split_once("viewBox=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(numbers, _)| {
            numbers
                .split_whitespace()
                .skip(2)
                .filter_map(|n| n.parse().ok())
                .fold(0.0, f64::max)
        })
        .filter(|size| *size > 0.0)
        .unwrap_or(32.0)
}

/// Replaces `$logo("alias or pack:name")` or `$logo("name", 32)` by an image.
fn place_logos(
    source: &str,
    dir: &Path,
    fetch: FetchIcon<'_>,
    warnings: &mut Vec<String>,
    icons: &mut Vec<u8>,
) -> String {
    const CALL: &str = "$logo(";
    let mut wanted = source::directives(source).assets;
    let calls: Vec<(usize, usize, String, f64)> = source
        .match_indices(CALL)
        .filter_map(|(at, _)| {
            let len = source[at..].find(')')?;
            let inside = &source[at + CALL.len()..at + len];
            let (name, size) = inside.split_once(',').unwrap_or((inside, "40"));
            let name = name.trim().trim_matches('"').to_owned();
            Some((at, at + len + 1, name, size.trim().parse().unwrap_or(40.0)))
        })
        .collect();
    for (_, _, name, _) in &calls {
        if source::is_icon_spec(name) {
            wanted.push((source::alias_for(name), name.clone()));
        }
    }
    warnings.extend(source::fetch_icons(dir, &wanted, fetch));
    let mut out = String::with_capacity(source.len());
    let mut last = 0;
    for (start, end, name, size) in calls {
        out.push_str(&source[last..start]);
        last = end;
        let alias = if source::is_icon_spec(&name) {
            source::alias_for(&name)
        } else {
            name
        };
        let sprite = out.trim_end().ends_with("$sprite=");
        let Some(file) = source::icon_file(dir, &alias) else {
            if sprite {
                out.push_str("\"\"");
            }
            continue;
        };
        let path = dir.join("assets").join(&file);
        let bytes = std::fs::read(&path).unwrap_or_default();
        let natural = if file.ends_with(".svg") {
            ready_svg(&path, &bytes)
        } else {
            super::image_dimensions(&bytes).map_or(1200.0, |(w, h)| f64::from(w.max(h)))
        };
        icons.extend_from_slice(&bytes);
        let image = format!("img:assets/{file}{{scale={:.3}}}", size / natural.max(1.0));
        out.push_str(&if sprite {
            format!("\"{image}\"")
        } else {
            format!("<{image}>")
        });
    }
    out.push_str(&source[last..]);
    out
}

pub fn prepare(raw: &str, dir: &Path, lang: &str, fetch: FetchIcon<'_>) -> Prepared {
    let raw = raw.replace("\r\n", "\n");
    let mut out = Prepared::default();
    let directives = source::directives(&raw);
    let text = place_logos(&raw, dir, fetch, &mut out.warnings, &mut out.icons);
    let Some(start) = text
        .lines()
        .position(|l| l.trim_start().starts_with("@start"))
    else {
        out.text = text;
        return out;
    };
    let lines: Vec<&str> = text.lines().collect();
    let kind = lines[start].trim()["@start".len()..]
        .split_whitespace()
        .next()
        .unwrap_or("uml")
        .to_ascii_lowercase();
    let mut head: Vec<String> = Vec::new();
    let themed = lines.iter().any(|l| {
        let l = l.trim_start();
        l.starts_with("!theme") || (l.starts_with("!include") && l.contains("carrel"))
    });
    if !themed {
        head.push(
            if kind == "uml" && is_c4(&text) {
                "!include carrel-c4.iuml"
            } else {
                "!include carrel.iuml"
            }
            .to_owned(),
        );
    }
    let used: Vec<_> = STYLES
        .iter()
        .filter(|(name, ..)| uses_style(&text, name))
        .collect();
    // The legend explains the colours, so their names need not clutter the boxes.
    if kind == "uml" {
        head.extend(
            used.iter()
                .map(|(name, ..)| format!("hide <<{name}>> stereotype")),
        );
    }
    let has_legend = lines.iter().any(|l| l.trim_start().starts_with("legend"));
    let mut key: Vec<(String, String)> = Vec::new();
    if !has_legend && !directives.no_legend && !matches!(kind.as_str(), "json" | "yaml" | "ditaa") {
        for (name, colour, en, fr) in &used {
            let given = directives.legend.iter().find(|(class, _)| class == name);
            if given.is_none() {
                out.warnings.push(format!(
                    "the legend only says \"{en}\" for <<{name}>>: say what it means here with `' carrel: legend={name}:<meaning>`"
                ));
            }
            let words = given.map_or(if lang == "fr" { *fr } else { *en }, |(_, text)| text);
            key.push(((*colour).to_owned(), words.to_owned()));
        }
        // Colours written as #RRGGBB can be explained the same way.
        for (colour, words) in &directives.legend {
            if colour.starts_with('#') {
                key.push((colour.clone(), words.clone()));
            }
        }
    }
    let c4_key = if kind == "uml" && is_c4(&text) && !has_legend && !directives.no_legend {
        c4_legend(&text, lang)
    } else {
        Vec::new()
    };
    let last = lines
        .iter()
        .rposition(|l| l.trim_start().starts_with("@end"))
        .unwrap_or(lines.len());
    let include_at = lines
        .iter()
        .position(|l| l.trim_start().starts_with("!include") && l.contains("carrel"))
        .unwrap_or(start);
    // Styles must be hidden after the theme they belong to.
    for (at, line) in lines.iter().enumerate() {
        if at == last && !key.is_empty() {
            out.text
                .push_str("legend right\n<#transparent,#transparent>");
            for (colour, words) in &key {
                out.text.push_str(&format!(
                    "|<{colour}>      | {} |\n",
                    words.replace('|', "/")
                ));
            }
            out.text.push_str("endlegend\n");
        }
        if at == last && !c4_key.is_empty() {
            out.text.push_str("legend right\n");
            for row in &c4_key {
                out.text.push_str(row);
                out.text.push('\n');
            }
            out.text.push_str("endlegend\n");
        }
        out.text.push_str(line);
        out.text.push('\n');
        if at == include_at.max(start) {
            for extra in &head {
                out.text.push_str(extra);
                out.text.push('\n');
            }
        }
    }
    out.added = head.len();
    out
}

/// Value of `name="..."` in one SVG tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split('"').next()
}

/// Points along a PlantUML line (`M` then absolute `C` or `L` commands).
fn line_points(d: &str) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (at, _) in d.match_indices(['M', 'C', 'L']) {
        let end = d[at + 1..]
            .find(['M', 'C', 'L'])
            .map_or(d.len(), |next| at + 1 + next);
        let numbers: Vec<f64> = d[at + 1..end]
            .split([' ', ','])
            .filter_map(|n| n.parse().ok())
            .collect();
        let points: Vec<(f64, f64)> = numbers
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| (p[0], p[1]))
            .collect();
        let curve = d.as_bytes()[at] == b'C';
        for step in points.chunks_exact(if curve { 3 } else { 1 }) {
            let from = out.last().copied().unwrap_or(step[0]);
            let to = step[step.len() - 1];
            let (a, b) = if curve {
                (step[0], step[1])
            } else {
                (from, to)
            };
            let mix = |t: f64, p: [f64; 4]| {
                let u = 1.0 - t;
                u * u * u * p[0]
                    + 3.0 * u * u * t * p[1]
                    + 3.0 * u * t * t * p[2]
                    + t * t * t * p[3]
            };
            out.extend((1..=40).map(|i| {
                let t = f64::from(i) / 40.0;
                (
                    mix(t, [from.0, a.0, b.0, to.0]),
                    mix(t, [from.1, a.1, b.1, to.1]),
                )
            }));
        }
    }
    out
}

/// PlantUML centres a label on a short vertical arrow, so the line strikes
/// through the words. Such a label gets a plain background; others stay as is.
pub fn clear_labels(svg: &str) -> String {
    const OPEN: &str = "<g class=\"link\"";
    let mut out = String::with_capacity(svg.len() + 256);
    let mut rest = svg;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find("</g>").unwrap_or(rest.len());
        out.push_str(&clear_link(&rest[..end]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn clear_link(link: &str) -> String {
    let tags = |name: &str| -> Vec<(usize, &str)> {
        link.match_indices(name)
            .map(|(at, _)| (at, link[at..].split('>').next().unwrap_or_default()))
            .collect()
    };
    let line: Vec<(f64, f64)> = tags("<path ")
        .iter()
        .filter_map(|(_, tag)| attr(tag, "d"))
        .flat_map(line_points)
        .collect();
    // One box per line of text: position in the markup, left, right, baseline, size.
    let mut rows: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    for (at, tag) in tags("<text ") {
        let number = |name| attr(tag, name).and_then(|v| v.parse::<f64>().ok());
        let (Some(x), Some(y), Some(size)) = (number("x"), number("y"), number("font-size")) else {
            continue;
        };
        let right = x + number("textLength").unwrap_or(0.0);
        match rows.iter_mut().find(|row| (row.3 - y).abs() < 0.5) {
            Some(row) => {
                row.1 = row.1.min(x);
                row.2 = row.2.max(right);
            }
            None => rows.push((at, x, right, y, size)),
        }
    }
    let Some(first) = rows.first().map(|row| row.0) else {
        return link.to_owned();
    };
    let mut boxes = String::new();
    for (_, left, right, y, size) in rows {
        let (top, bottom) = (y - size * 0.85, y + size * 0.25);
        let struck = line
            .iter()
            .any(|(px, py)| *px > left && *px < right && *py > top && *py < bottom);
        if struck {
            boxes.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{top:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#FFFFFF\"/>",
                left - 2.0,
                right - left + 4.0,
                bottom - top,
            ));
        }
    }
    format!("{}{boxes}{}", &link[..first], &link[first..])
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
    fn a_label_struck_by_its_arrow_gets_a_background() {
        let link = |x: u32| {
            format!(
                r##"<svg><g class="link" id="l"><path d="M297.5,225.9 C297.5,213.2 297.5,208 297.5,196" fill="none"/><text x="{x}" y="211.8" font-size="12" textLength="60">Consumes</text><text x="{}" y="211.8" font-size="12" textLength="34">event</text></g><text x="1" y="2">é</text></svg>"##,
                x + 63
            )
        };
        let struck = clear_labels(&link(235));
        assert_eq!(struck.matches("<rect").count(), 1);
        assert!(struck.contains(r#"<rect x="233.0" y="201.6" width="101.0""#));
        assert!(struck.find("<path") < struck.find("<rect"));
        assert!(struck.find("<rect") < struck.find("<text"));
        assert_eq!(
            clear_labels(&link(310)),
            link(310),
            "a label beside its arrow"
        );
    }

    #[test]
    fn style_and_legend_are_added_when_missing() {
        let p = ready("@startuml\nclass A <<focus>>\nA --> B : <<use>>\n@enduml\n");
        assert_eq!(p.added, 2);
        assert!(
            p.text
                .starts_with("@startuml\n!include carrel.iuml\nhide <<focus>> stereotype\nclass A")
        );
        assert!(
            p.text
                .contains("legend right\n<#transparent,#transparent>|<#C2410C>      | Main idea |\nendlegend\n@enduml")
        );
        assert!(p.warnings[0].contains("legend=focus"));
    }

    #[test]
    fn the_authors_legend_and_style_win() {
        let own = "@startuml\n!include carrel.iuml\nclass A <<focus>>\nlegend right\nx\nendlegend\n@enduml\n";
        let p = ready(own);
        assert_eq!(p.text.matches("legend right").count(), 1);
        assert_eq!(p.text.matches("!include").count(), 1);
        let named =
            ready("@startuml\n' carrel: legend=focus:Elected leader\nclass A <<focus>>\n@enduml\n");
        assert!(named.text.contains("| Elected leader |"));
        assert!(named.warnings.is_empty());
    }

    #[test]
    fn c4_calls_get_the_c4_style() {
        let p = ready("@startuml\nPerson(u, \"User\")\n@enduml\n");
        assert!(p.text.contains("!include carrel-c4.iuml"));
        assert!(p.text.contains("$key_colour($C_PERSON, \"Person\")"));
        assert!(!p.text.contains("$C_CONTAINER"));
    }

    #[test]
    fn logos_become_images_or_disappear() {
        let dir = tempfile::tempdir().unwrap();
        let fetch = |spec: &str, out: &Path| {
            if spec.ends_with("gone") {
                return Err("not found".to_owned());
            }
            std::fs::write(
                out,
                r#"<svg viewBox="0 0 32 32"><g transform="scale(2)"/></svg>"#,
            )
            .map_err(|e| e.to_string())?;
            Ok(None)
        };
        let source = "@startuml\ncomponent \"$logo(\"tech:rust\")\\nCarrel\" as c\nContainer(x, \"X\", $sprite=$logo(\"tech:rust\", 24))\ncomponent \"$logo(\"logo:gone\")Y\" as y\n@enduml\n";
        let p = prepare(source, dir.path(), "en", &fetch);
        assert!(
            p.text
                .contains("\"<img:assets/tech-rust.svg{scale=1.250}>\\nCarrel\""),
            "{}",
            p.text
        );
        assert!(
            p.text
                .contains("$sprite=\"img:assets/tech-rust.svg{scale=0.750}\"")
        );
        assert!(p.text.contains("component \"Y\" as y"));
        assert_eq!(p.warnings.len(), 1);
        let icon = std::fs::read_to_string(dir.path().join("assets/tech-rust.svg")).unwrap();
        assert!(icon.contains("><g><g transform=\"scale(2)\"/></g></svg>"));
    }
}
