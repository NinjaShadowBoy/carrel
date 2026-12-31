//! Syntax guides for whoever writes diagrams, one Markdown file per topic in
//! `guides/`. `tests/diagram_tools.rs` draws their examples with the real tools.

use super::VisualError;

/// Topic and text, in the order they are listed.
const GUIDES: &[(&str, &str)] = &[
    ("puml", include_str!("guides/puml.md")),
    ("puml/class", include_str!("guides/puml-class.md")),
    ("puml/sequence", include_str!("guides/puml-sequence.md")),
    ("puml/usecase", include_str!("guides/puml-usecase.md")),
    ("puml/activity", include_str!("guides/puml-activity.md")),
    ("puml/state", include_str!("guides/puml-state.md")),
    ("puml/component", include_str!("guides/puml-component.md")),
    ("puml/deployment", include_str!("guides/puml-deployment.md")),
    ("puml/object", include_str!("guides/puml-object.md")),
    ("puml/timing", include_str!("guides/puml-timing.md")),
    ("puml/c4", include_str!("guides/puml-c4.md")),
    ("puml/er", include_str!("guides/puml-er.md")),
    ("puml/mindmap", include_str!("guides/puml-mindmap.md")),
    ("puml/wbs", include_str!("guides/puml-wbs.md")),
    ("puml/gantt", include_str!("guides/puml-gantt.md")),
    ("puml/nwdiag", include_str!("guides/puml-nwdiag.md")),
    ("puml/json", include_str!("guides/puml-json.md")),
    ("d2", include_str!("guides/d2.md")),
    ("d2/steps", include_str!("guides/d2-steps.md")),
    ("d2/grid", include_str!("guides/d2-grid.md")),
    ("plot", include_str!("guides/plot.md")),
    ("structure", include_str!("guides/structure.md")),
    ("crop", include_str!("guides/crop.md")),
    ("atlas", include_str!("guides/atlas.md")),
    ("chem", include_str!("guides/chem.md")),
    ("chart", include_str!("guides/chart.md")),
    ("scene", include_str!("guides/scene.md")),
    ("geo", include_str!("guides/geo.md")),
    ("wave", include_str!("guides/wave.md")),
    ("anatomy", include_str!("guides/anatomy.md")),
    ("assets", include_str!("guides/assets.md")),
];

const INDEX: &str = include_str!("guides/index.md");

pub fn guide_engines() -> Vec<&'static str> {
    GUIDES.iter().map(|(name, _)| *name).collect()
}

pub fn guide(engine: &str) -> Result<String, VisualError> {
    let name = engine.trim().to_ascii_lowercase();
    if name.is_empty() || name == "all" {
        return Ok(INDEX.to_owned());
    }
    let Some((_, text)) = GUIDES.iter().find(|(topic, _)| *topic == name) else {
        return Err(VisualError::Invalid(format!(
            "unknown visual guide {name:?} (valid: {}, all)",
            guide_engines().join(", ")
        )));
    };
    let mut text = (*text).to_owned();
    if name == "atlas" {
        text.push_str(&super::atlas::atlas_guide_catalog());
    }
    Ok(text)
}

/// The worked example that ends a guide, ready to draw.
pub fn example(engine: &str) -> Option<String> {
    let (_, text) = GUIDES.iter().find(|(topic, _)| *topic == engine)?;
    let mut lines = text.lines().skip_while(|l| !l.starts_with("Example"));
    lines.next()?;
    let body: Vec<&str> = lines
        .take_while(|l| l.is_empty() || l.starts_with("  "))
        .map(|l| l.strip_prefix("  ").unwrap_or(l))
        .collect();
    Some(body.join("\n").trim().to_owned() + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_teaches_its_syntax() {
        for name in guide_engines() {
            let text = guide(name).unwrap();
            assert!(text.len() > 600, "{name} is only a stub");
            assert!(INDEX.contains(name), "{name} is missing from the index");
        }
        assert!(guide("nope").is_err());
    }

    #[test]
    fn json_examples_are_valid_figures() {
        for name in [
            "plot",
            "structure",
            "crop",
            "atlas",
            "chem",
            "chart",
            "scene",
            "geo",
            "wave",
        ] {
            let text = example(name).unwrap_or_else(|| panic!("{name} has no example"));
            let fig =
                super::super::parse_fig(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(fig.engine, name);
        }
    }
}
