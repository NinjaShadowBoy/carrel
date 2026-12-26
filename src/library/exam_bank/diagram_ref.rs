//! Resolves and validates the diagrams that exam variants point to.

use super::DiagramRef;
use crate::fsutil::{self, null_default};
use crate::visual::envelope;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

/// Go's `parseDiagramSrc`: ("exam"|"lesson", lesson id, base name).
pub(super) fn parse_diagram_src(src: &str) -> Result<(&'static str, String, String), String> {
    let s = src.trim().replace('\\', "/");
    if s.is_empty() {
        return Err("empty src".to_owned());
    }
    if let Some(rest) = s.strip_prefix("lesson:") {
        let Some((lid, raw_name)) = rest.split_once('/') else {
            return Err(format!("invalid lesson diagram reference {src:?}"));
        };
        if !fsutil::valid_name(lid) || lid.starts_with('.') {
            return Err(format!("invalid lesson diagram reference {src:?}"));
        }
        let name = envelope::strip_ext(raw_name);
        if name.is_empty() || fsutil::check_rel(&name).is_err() {
            return Err(format!("invalid diagram name in {src:?}"));
        }
        return Ok(("lesson", lid.to_owned(), name));
    }
    let raw_name = s.strip_prefix("exam/diagrams/").unwrap_or(&s);
    let name = envelope::strip_ext(raw_name);
    if name.is_empty() || fsutil::check_rel(&name).is_err() {
        return Err(format!("invalid diagram src {src:?}"));
    }
    Ok(("exam", String::new(), name))
}

pub(super) const MAX_DIAGRAM_SOURCE_BYTES: usize = 8 * 1024;

/// Go's `Store.ResolveDiagramSource`: read up to 8 KB of a diagram's declarative
/// source from the course root, fail-soft to an empty string.
pub(crate) fn resolve_diagram_source(course_dir: &Path, src: &str) -> String {
    if src.trim().is_empty() {
        return String::new();
    }
    let Ok((kind, lid, name)) = parse_diagram_src(src) else {
        return String::new();
    };
    let diag_dir = if kind == "lesson" {
        course_dir
            .join("study")
            .join("lessons")
            .join(lid)
            .join("diagrams")
    } else {
        course_dir.join("study").join("exam").join("diagrams")
    };
    let Ok(Some((path, _ext))) = envelope::find_source(&diag_dir, &name) else {
        return String::new();
    };
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let end = bytes.len().min(MAX_DIAGRAM_SOURCE_BYTES);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[derive(Deserialize)]
pub(super) struct FigSpecId {
    #[serde(default)]
    id: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct FigSpecIds {
    #[serde(deserialize_with = "null_default")]
    items: Vec<FigSpecId>,
    #[serde(deserialize_with = "null_default")]
    curves: Vec<FigSpecId>,
    #[serde(deserialize_with = "null_default")]
    callouts: Vec<FigSpecId>,
}

pub(super) fn collect_fig_spec_ids(spec: &Value) -> HashSet<String> {
    let Ok(spec) = serde_json::from_value::<FigSpecIds>(spec.clone()) else {
        return HashSet::new();
    };
    [spec.items, spec.curves, spec.callouts]
        .into_iter()
        .flatten()
        .map(|entry| entry.id)
        .filter(|id| !id.is_empty())
        .collect()
}

pub(super) fn validate_diagram_ref(
    diagram: &DiagramRef,
    field: &str,
    vid: &str,
    check_mask: bool,
    course_dir: &Path,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let (kind, lid, name) = match parse_diagram_src(&diagram.src) {
        Ok(parsed) => parsed,
        Err(error) => {
            errors.push(format!("{vid}: {field}: {error}"));
            return;
        }
    };
    let diag_dir = if kind == "lesson" {
        course_dir
            .join("study")
            .join("lessons")
            .join(lid)
            .join("diagrams")
    } else {
        course_dir.join("study").join("exam").join("diagrams")
    };
    let Some((path, ext)) = envelope::find_source(&diag_dir, &name).ok().flatten() else {
        errors.push(format!(
            "{vid}: {field} {:?}: source not found (.d2, .fig.json, or .puml)",
            diagram.src
        ));
        return;
    };
    let fig = if ext == ".fig.json" {
        std::fs::read(path)
            .ok()
            .and_then(|data| envelope::parse_fig(&data).ok())
    } else {
        None
    };
    let has_svg = diag_dir.join(format!("{name}.svg")).exists();
    if let Some(fig) = fig.as_ref()
        && !crate::visual::is_supported_fig_engine(&fig.engine)
    {
        let msg = format!(
            "{vid}: {field} {:?}: {}",
            diagram.src,
            crate::visual::unsupported_fig_engine_message(&fig.engine, &name)
        );
        if has_svg {
            warnings.push(msg);
        } else {
            errors.push(msg);
        }
    } else if !has_svg {
        warnings.push(format!(
            "{vid}: {field} {:?}: {name}.svg not rendered yet",
            diagram.src
        ));
    }
    let Some(fig) = fig else { return };
    if !check_mask || diagram.mask.is_empty() {
        return;
    }
    if !fig.labels.is_empty() {
        for mask in &diagram.mask {
            if !fig.labels.contains_key(mask) {
                errors.push(format!(
                    "{vid}: label_diagram mask id {mask:?} not found in {} labels",
                    diagram.src
                ));
            }
        }
        return;
    }
    let spec_ids = collect_fig_spec_ids(&fig.spec);
    let missing: Vec<&str> = diagram
        .mask
        .iter()
        .map(String::as_str)
        .filter(|mask| !spec_ids.contains(*mask))
        .collect();
    if missing.is_empty() {
        warnings.push(format!(
            "{vid}: label_diagram {} has empty labels map",
            diagram.src
        ));
    } else {
        warnings.push(format!(
            "{vid}: label_diagram {} has empty labels map and spec is missing mask ids: {}",
            diagram.src,
            missing.join(", ")
        ));
    }
}
