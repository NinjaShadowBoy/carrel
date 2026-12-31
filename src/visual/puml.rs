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
