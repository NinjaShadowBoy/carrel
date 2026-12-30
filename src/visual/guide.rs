//! Static, offline syntax guides. No external engine is invoked.

use super::VisualError;

const ORDER: &[&str] = &[
    "puml",
    "puml/class",
    "puml/sequence",
    "puml/usecase",
    "puml/activity",
    "puml/state",
    "puml/component",
    "puml/deployment",
    "puml/object",
    "puml/timing",
    "puml/c4",
    "puml/er",
    "puml/mindmap",
    "puml/wbs",
    "puml/gantt",
    "puml/nwdiag",
    "puml/json",
    "d2",
    "d2/c4",
    "d2/sequence",
    "d2/er",
    "d2/uml",
    "d2/steps",
    "d2/grid",
    "plot",
    "structure",
    "crop",
    "atlas",
    "chem",
    "chart",
    "scene",
    "geo",
    "wave",
    "assets",
];

const PUML: &str = "puml: legacy PlantUML source. Use @startuml/@enduml; keep layout simple. The Rust port cannot execute PlantUML.";
const D2: &str = "d2: D2 source. Aim for aspect ratio 0.75-2.2; use `direction: right`, `grid-columns: 2`, ELK for depth >= 2, `# carrel: assets=...` and `legend=...` for C4. The Rust port cannot execute D2.";
const PLOT: &str = "plot: .fig.json spec with `expressions`, `x`, `y`, `marks`, `axes`. Use safe math functions only; keep data inline and label points with semantic ids.";
const STRUCTURE: &str = "structure: layouts timeline|pyramid|stack|strata; patterns and tones. Use data-label-id and data-region for exam masking.";
const CROP: &str = "crop: two steps. 1) `carrel crop <course-dir> <pdf-rel> <page> <out-base>` writes <name>.crop.png (normalized box x,y,w,h in [0,1] via --box, or --auto). 2) write <name>.fig.json with engine `crop`, spec.image pointing at the PNG, normalized target/anchor pairs, callouts with id/label/term/tone, optional source/page. 3) `carrel render <name>.fig.json`. The Rust port cannot render the PDF page.";
const ATLAS: &str = "atlas: 15 anchored templates (cycle, lifecycle, layers, flow, matrix, tree, grid, funnel, timeline, loop, hub, compare, stack, network, process) with fixed region ids; use bundled plates and credit assets.";
const CHEM: &str = "chem: molecule layout with `smiles`; reaction layout with `reactants`, `products`, `arrow` or `steps`. SMILES must be inline, whitespace-free and self-contained.";
const CHART: &str = "chart: Vega-Lite v5 spec (or `{\"vl\": ...}`) with inline `data.values` only; external URLs are rejected. Marks include bar, line, area, point, boxplot and errorbar; max 5000 rows.";
const SCENE: &str = "scene: physics, circuit and optics elements with points and relative placement; resistor, lens and wire elements use IEC labels. Emit id-bearing data-scene-warning attributes for layout problems.";
const GEO: &str = "geo: scope world|europe|africa|asia|north-america|south-america|oceania|middle-east|custom; projection naturalEarth1|mercator|orthographic|equirectangular; regions (ISO VALID codes), markers and routes with lon/lat. Only the listed projections pass validation.";
const WAVE: &str = "wave: `signal` timing waves and `reg` bitfields. VALID waveform characters are 0, 1, p, P, n, N, l, L, h, H, z, Z, x, =, ., |, digits and d/u. Keep periods positive.";
const ASSETS: &str = "assets: bundled image packs referenced with `# carrel: assets=...`; tint with semantic diag colors and credit author/license/url.";

fn static_doc(name: &str) -> Option<&'static str> {
    match name {
        "puml" => Some(PUML),
        "d2" => Some(D2),
        "plot" => Some(PLOT),
        "structure" => Some(STRUCTURE),
        "crop" => Some(CROP),
        "atlas" => Some(ATLAS),
        "chem" => Some(CHEM),
        "chart" => Some(CHART),
        "scene" => Some(SCENE),
        "geo" => Some(GEO),
        "wave" => Some(WAVE),
        "assets" => Some(ASSETS),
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
    out.push_str("\nRender: carrel render <file.d2 | file.fig.json | file.puml>  ->  SVG path + dimensions + WARN lines.\n");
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
    let mut doc = static_doc(&name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{name}: syntax and schema guide for the {name} engine. Keep specs self-contained and semantic."));
    if name == "atlas" {
        doc.push_str(&super::atlas::atlas_guide_catalog());
    }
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
