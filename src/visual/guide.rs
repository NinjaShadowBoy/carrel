//! Static, offline syntax guides for supported visual engines (`d2`, `structure`, `crop`).

use super::VisualError;

const ORDER: &[&str] = &[
    "d2",
    "d2/c4",
    "d2/sequence",
    "d2/er",
    "d2/uml",
    "d2/steps",
    "d2/grid",
    "structure",
    "crop",
];

const D2: &str = "d2: D2 source (.d2). Aim for aspect ratio 0.75-2.2; use `direction: right`, `grid-columns: 2`, ELK for depth >= 2, semantic classes (`focus`, `ok`, `warn`, `danger`, `external`, `c4_*`), and `# carrel: legend=...` for C4.";
const STRUCTURE: &str = "structure: .fig.json with layouts timeline|pyramid|stack|strata, patterns and semantic tones. Emits data-label-id and data-region for exam masking and drills.";
const CROP: &str = "crop: two steps. 1) `carrel crop <course-dir> <pdf-rel> <page> <out-base>` writes <name>.crop.png (normalized box x,y,w,h in [0,1] via --box, or --auto). 2) write <name>.fig.json with engine `crop`, spec.image pointing at the PNG, normalized target/anchor pairs, callouts with id/label/term/tone, optional source/page. 3) `carrel render <name>.fig.json`.";

fn static_doc(name: &str) -> Option<&'static str> {
    match name {
        "d2" => Some(D2),
        "structure" => Some(STRUCTURE),
        "crop" => Some(CROP),
        _ => None,
    }
}

pub fn guide_engines() -> &'static [&'static str] {
    ORDER
}

fn guide_all() -> String {
    let mut out = String::from("Visual engine guides (offline, static)\n\n");
    for name in ORDER {
        out.push_str(name);
        out.push('\n');
        if let Some(doc) = static_doc(name) {
            out.push_str("  ");
            out.push_str(doc);
            out.push('\n');
        }
    }
    out.push_str("\nRender: carrel render <file.d2 | file.fig.json>  ->  SVG path + dimensions + WARN lines.\n");
    out.push_str("NEVER read the raw .svg: act on those diagnostics instead.\n");
    out
}

pub fn guide(engine: &str) -> Result<String, VisualError> {
    let name = engine.trim().to_ascii_lowercase();
    if name.is_empty() || name == "all" {
        return Ok(guide_all());
    }
    if !ORDER.contains(&name.as_str()) {
        return Err(VisualError::Invalid(format!(
            "unknown visual guide {name:?} (valid: {}, all)",
            ORDER.join(", ")
        )));
    }
    let doc = static_doc(&name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{name}: syntax and schema guide for the {name} engine. Keep specs self-contained and semantic."));
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_topics_resolve() {
        let all = guide("all").unwrap();
        for name in ORDER {
            assert!(!guide(name).unwrap().is_empty());
            assert!(all.contains(name));
        }
        assert!(guide("nope").is_err());
    }
}
