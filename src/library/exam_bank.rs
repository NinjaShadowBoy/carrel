//! Pure exam-bank validation, ported from Go `internal/exam/validate.go`.
//! Findings are returned without the `exam/bank.json: ` prefix added by the caller.

use super::validate::{CourseInfo, valid_timestamp};
use crate::fsutil;
use crate::visual::envelope;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

fn default_tol() -> f64 {
    1e-6
}

fn default_true() -> bool {
    true
}

/// Strictly objective deterministic answer matchers (no fuzzy keyword bags).
/// Re-exported by `exam::types` for grading callers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Matcher {
    NumericTol {
        expected: f64,
        #[serde(default = "default_tol")]
        tol: f64,
    },
    ExactOutput {
        expected: String,
        #[serde(default = "default_true")]
        trim: bool,
        #[serde(default)]
        ignore_case: bool,
    },
    CanonicalSet {
        expected: Vec<String>,
        #[serde(default = "default_true")]
        ignore_case: bool,
    },
}

const FORMATS: &[&str] = &[
    "mcq",
    "multi",
    "pick_false",
    "justify_options",
    "order",
    "label_diagram",
    "hotspot",
    "code_trace",
    "code_write",
    "parsons",
    "short",
    "open",
    "exercise",
    "spot_error",
];

const CLOSED: &[&str] = &[
    "mcq",
    "multi",
    "pick_false",
    "justify_options",
    "order",
    "label_diagram",
    "hotspot",
    "code_trace",
    "parsons",
];

/// Go leaves a JSON `null` at the zero value; serde needs a nudge for arrays.
fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Bank {
    created: String,
    updated: String,
    #[serde(deserialize_with = "null_default")]
    topics: Vec<Topic>,
    #[serde(deserialize_with = "null_default")]
    concepts: Vec<Concept>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Topic {
    id: String,
    title: envelope::Text,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Concept {
    id: String,
    topic: String,
    created: String,
    updated: String,
    title: envelope::Text,
    #[serde(deserialize_with = "null_default")]
    sources: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    lessons: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    variants: Vec<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Variant {
    id: String,
    format: String,
    created: String,
    updated: String,
    prompt: envelope::Text,
    model_answer: envelope::Text,
    #[serde(deserialize_with = "null_default")]
    options: Vec<envelope::Text>,
    #[serde(deserialize_with = "null_default")]
    targets: Vec<String>,
    key: Value,
    choice_points: f64,
    #[serde(deserialize_with = "null_default")]
    rubric: Vec<Rubric>,
    diagram: Option<DiagramRef>,
    solution_diagram: Option<DiagramRef>,
    code: String,
    language: String,
    filename: String,
    starter_code: String,
    env: String,
    sample_tests: Value,
    tests: Value,
    oracle: String,
    matcher: Option<Value>,
    #[serde(rename = "match")]
    match_mode: String,
    indent: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DiagramRef {
    src: String,
    #[serde(deserialize_with = "null_default")]
    mask: Vec<String>,
    caption: envelope::Text,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Rubric {
    id: String,
    pts: f64,
    point: envelope::Text,
}

fn timestamp_errors(errors: &mut Vec<String>, where_: &str, values: &[&str]) {
    if values.iter().any(|v| !v.is_empty() && !valid_timestamp(v)) {
        errors.push(format!("{where_}: timestamps must be RFC 3339"));
    }
}

fn has_lang_text(text: &envelope::Text, lang: &str, primary: &str) -> bool {
    let Ok(value) = serde_json::to_value(text) else {
        return false;
    };
    super::validate::has_lang(Some(&value), lang, primary)
}

fn index_in_range(key: &Value, len: usize) -> bool {
    key.as_f64()
        .is_some_and(|k| k == (k as i64) as f64 && k >= 0.0 && (k as i64) < len as i64)
}

/// Go's `validParsonsKey`: flat indices or `{line, indent}` objects, never mixed.
fn valid_parsons_key(key: &Value, n: usize, indent: bool) -> bool {
    let Some(list) = key.as_array() else {
        return false;
    };
    if list.is_empty() {
        return false;
    }
    let mut seen = HashSet::new();
    let mut flat = 0usize;
    let mut objs = 0usize;
    for item in list {
        if let Some(f) = item.as_f64() {
            let k = f as i64;
            if indent || f != k as f64 || k < 0 || k >= n as i64 || !seen.insert(k) {
                return false;
            }
            flat += 1;
            continue;
        }
        let Some(map) = item.as_object() else {
            return false;
        };
        let (Some(lf), Some(inf)) = (
            map.get("line").and_then(Value::as_f64),
            map.get("indent").and_then(Value::as_f64),
        ) else {
            return false;
        };
        let (line, ind) = (lf as i64, inf as i64);
        if lf != line as f64
            || inf != ind as f64
            || line < 0
            || line >= n as i64
            || !(0..=6).contains(&ind)
            || !seen.insert(line)
        {
            return false;
        }
        objs += 1;
    }
    (flat > 0) != (objs > 0)
}

/// Go's `parseDiagramSrc`: ("exam"|"lesson", lesson id, base name).
fn parse_diagram_src(src: &str) -> Result<(&'static str, String, String), String> {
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

const MAX_DIAGRAM_SOURCE_BYTES: usize = 8 * 1024;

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
struct FigSpecId {
    #[serde(default)]
    id: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct FigSpecIds {
    #[serde(deserialize_with = "null_default")]
    items: Vec<FigSpecId>,
    #[serde(deserialize_with = "null_default")]
    curves: Vec<FigSpecId>,
    #[serde(deserialize_with = "null_default")]
    callouts: Vec<FigSpecId>,
}

fn collect_fig_spec_ids(spec: &Value) -> HashSet<String> {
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

fn validate_diagram_ref(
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

/// Validate bank.json bytes with the course context. `modules` is empty when
/// the course has no syllabus modules, which skips the topic parity check.
pub(super) fn validate(
    data: &[u8],
    info: &CourseInfo,
    modules: &[String],
    course_dir: &Path,
) -> (Vec<String>, Vec<String>) {
    let data = crate::fsutil::strip_bom(data);
    let bank: Bank = match serde_json::from_slice(data) {
        Ok(bank) => bank,
        Err(error) => return (vec![format!("bank.json: {error}")], Vec::new()),
    };
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    timestamp_errors(&mut errors, "bank.json", &[&bank.created, &bank.updated]);

    let bilingual = info.languages.len() > 1;
    let topic_ids: HashSet<&str> = bank.topics.iter().map(|t| t.id.as_str()).collect();
    for topic in &bank.topics {
        if topic.id.is_empty() {
            errors.push("topic without id".to_owned());
        }
        if topic.title.is_empty() {
            errors.push(format!("topic {}: no title", topic.id));
        }
    }
    if !modules.is_empty() {
        let module_ids: HashSet<&str> = modules.iter().map(String::as_str).collect();
        let extra: Vec<&str> = bank
            .topics
            .iter()
            .map(|t| t.id.as_str())
            .filter(|t| !module_ids.contains(t))
            .collect();
        let missing: Vec<&str> = modules
            .iter()
            .map(String::as_str)
            .filter(|m| !topic_ids.contains(m))
            .collect();
        if !extra.is_empty() {
            errors.push(format!(
                "bank topics not in syllabus modules: {} (topics must equal the module ids)",
                extra.join(", ")
            ));
        }
        if !missing.is_empty() {
            errors.push(format!(
                "syllabus modules missing from bank topics: {}",
                missing.join(", ")
            ));
        }
    }

    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut id_order: Vec<String> = Vec::new();
    let mut count = |id: &str| {
        let entry = ids.entry(id.to_owned()).or_insert(0);
        if *entry == 0 {
            id_order.push(id.to_owned());
        }
        *entry += 1;
    };

    for (ci, concept) in bank.concepts.iter().enumerate() {
        if concept.id.is_empty() {
            errors.push(format!("concept #{}: no id", ci + 1));
            continue;
        }
        count(&concept.id);
        timestamp_errors(
            &mut errors,
            &format!("concept {}", concept.id),
            &[&concept.created, &concept.updated],
        );
        if !topic_ids.contains(concept.topic.as_str()) {
            errors.push(format!("{}: unknown topic {}", concept.id, concept.topic));
        }
        if concept.title.is_empty() {
            errors.push(format!("{}: no title", concept.id));
        }
        if concept.sources.is_empty() {
            errors.push(format!("{}: no sources", concept.id));
        }
        for lesson in &concept.lessons {
            if !info.lesson_ids.contains(lesson) {
                warnings.push(format!(
                    "{}: lesson {} is not in the syllabus",
                    concept.id, lesson
                ));
            }
        }

        let mut missing_lang: HashMap<&str, usize> = HashMap::new();
        let mut check_text = |text: &envelope::Text| {
            if !bilingual || matches!(text, envelope::Text::Empty) {
                return;
            }
            for lang in &info.languages {
                if !has_lang_text(text, lang, info.primary_language.as_str()) {
                    *missing_lang.entry(lang.as_str()).or_insert(0) += 1;
                }
            }
        };
        check_text(&concept.title);

        let mut variants = Vec::new();
        for (vi, raw) in concept.variants.iter().enumerate() {
            match serde_json::from_value::<Variant>(raw.clone()) {
                Ok(variant) => {
                    timestamp_errors(
                        &mut errors,
                        &format!("variant {}", variant.id),
                        &[&variant.created, &variant.updated],
                    );
                    variants.push(variant);
                }
                Err(error) => {
                    errors.push(format!("{}: variant #{}: {}", concept.id, vi + 1, error))
                }
            }
        }

        let formats: HashSet<&str> = variants.iter().map(|v| v.format.as_str()).collect();
        if concept.variants.len() < 2 {
            errors.push(format!("{}: fewer than 2 variants", concept.id));
        }
        if formats.len() < 2 {
            errors.push(format!("{}: all variants share one format", concept.id));
        }

        for variant in &variants {
            let (vid, counted) = if variant.id.is_empty() {
                errors.push(format!("{}: variant without id", concept.id));
                (format!("{}.?", concept.id), false)
            } else {
                (variant.id.clone(), true)
            };
            if counted {
                count(&vid);
            }
            let fmt = variant.format.as_str();
            if !FORMATS.contains(&fmt) {
                errors.push(format!("{vid}: bad format {fmt}"));
                continue;
            }
            if variant.prompt.is_empty() {
                errors.push(format!("{vid}: no prompt"));
            }
            if variant.model_answer.is_empty() {
                errors.push(format!("{vid}: no model_answer"));
            }
            check_text(&variant.prompt);
            check_text(&variant.model_answer);
            for option in &variant.options {
                check_text(option);
            }
            for point in &variant.rubric {
                check_text(&point.point);
            }
            for diagram in [&variant.diagram, &variant.solution_diagram]
                .into_iter()
                .flatten()
            {
                check_text(&diagram.caption);
            }

            if !variant.env.trim().is_empty() && !crate::sandbox::is_valid_preset(&variant.env) {
                errors.push(format!(
                    "{vid}: unknown sandbox env {:?} (expected one of: {})",
                    variant.env,
                    crate::sandbox::preset_ids().join(", ")
                ));
            }

            let has_matcher = match variant.matcher.as_ref().filter(|v| !v.is_null()) {
                Some(raw) => match serde_json::from_value::<Matcher>(raw.clone()) {
                    Ok(matcher) => {
                        if !matcher.is_valid() {
                            errors.push(format!("{vid}: invalid matcher parameters"));
                        }
                        if variant.rubric.is_empty() && variant.choice_points == 0.0 {
                            errors.push(format!(
                                "{vid}: matcher without rubric requires choice_points"
                            ));
                        }
                        true
                    }
                    Err(err) => {
                        errors.push(format!("{vid}: bad matcher: {err}"));
                        false
                    }
                },
                None => false,
            };

            if CLOSED.contains(&fmt) {
                if fmt != "hotspot" && fmt != "code_trace" && variant.options.is_empty() {
                    errors.push(format!("{vid}: closed format without options"));
                }
                if variant.choice_points == 0.0 {
                    errors.push(format!("{vid}: closed format without choice_points"));
                }
                let opts = variant.options.len();
                let key = &variant.key;
                match fmt {
                    "mcq" | "pick_false" => {
                        if !index_in_range(key, opts) {
                            errors.push(format!("{vid}: key out of range"));
                        }
                    }
                    "multi" => {
                        let good = key.as_array().is_some_and(|list| {
                            !list.is_empty()
                                && list.iter().all(|x| {
                                    x.as_f64()
                                        .is_some_and(|k| k >= 0.0 && (k as i64) < opts as i64)
                                })
                        });
                        if !good {
                            errors.push(format!("{vid}: bad multi key"));
                        }
                    }
                    "justify_options" => {
                        let good = key.as_array().is_some_and(|list| {
                            list.len() == opts && list.iter().all(|x| x.as_bool().is_some())
                        });
                        if !good {
                            errors.push(format!(
                                "{vid}: justify_options key must have one boolean per option"
                            ));
                        }
                    }
                    "order" => {
                        let mut indexes = Vec::new();
                        let mut good = true;
                        for x in key.as_array().into_iter().flatten() {
                            let Some(k) = x.as_f64() else {
                                good = false;
                                break;
                            };
                            indexes.push(k as i64);
                        }
                        indexes.sort_unstable();
                        if indexes.len() != opts {
                            good = false;
                        } else {
                            for (i, k) in indexes.iter().enumerate() {
                                if *k != i as i64 {
                                    good = false;
                                }
                            }
                        }
                        if !good {
                            errors.push(format!("{vid}: order key must be a permutation"));
                        }
                    }
                    "label_diagram" => match variant.diagram.as_ref() {
                        Some(diagram) if diagram.mask.len() >= 2 => {
                            let list = key.as_array();
                            let mut good = list.is_some_and(|l| l.len() == diagram.mask.len());
                            if good {
                                for x in list.into_iter().flatten() {
                                    let Some(k) = x.as_f64() else {
                                        good = false;
                                        break;
                                    };
                                    if k != (k as i64) as f64
                                        || k < 0.0
                                        || (k as i64) >= opts as i64
                                    {
                                        good = false;
                                        break;
                                    }
                                }
                            }
                            if !good {
                                errors.push(format!(
                                    "{vid}: label_diagram key must have one option index per masked label"
                                ));
                            }
                        }
                        _ => errors.push(format!(
                            "{vid}: label_diagram requires diagram with at least 2 mask ids"
                        )),
                    },
                    "hotspot" => {
                        if variant.diagram.is_none() {
                            errors.push(format!("{vid}: hotspot requires a diagram"));
                        }
                        if variant.targets.len() < 2 {
                            errors.push(format!("{vid}: hotspot requires at least 2 targets"));
                        } else {
                            let targets: HashSet<&str> =
                                variant.targets.iter().map(String::as_str).collect();
                            match key {
                                Value::String(s) if !targets.contains(s.as_str()) => errors
                                    .push(format!("{vid}: hotspot key {s:?} must be in targets")),
                                Value::Array(list) => {
                                    let good = !list.is_empty()
                                        && list.iter().all(|x| {
                                            x.as_str().is_some_and(|s| targets.contains(s))
                                        });
                                    if !good {
                                        errors.push(format!(
                                            "{vid}: hotspot key array must contain non-empty target ids"
                                        ));
                                    }
                                }
                                Value::String(_) => {}
                                _ => errors.push(format!(
                                    "{vid}: hotspot key must be a target id or array of target ids"
                                )),
                            }
                        }
                    }
                    "code_trace" => {
                        if variant.code.trim().is_empty() {
                            errors.push(format!("{vid}: code_trace requires code"));
                        }
                        if !matches!(
                            variant.match_mode.as_str(),
                            "" | "trimmed" | "exact" | "collapsed" | "case_insensitive"
                        ) {
                            errors.push(format!(
                                "{vid}: bad code_trace match {:?}",
                                variant.match_mode
                            ));
                        }
                        match key {
                            Value::String(s) if s.trim().is_empty() => {
                                errors.push(format!("{vid}: code_trace key must be non-empty"));
                            }
                            Value::Array(list) => {
                                let good = !list.is_empty()
                                    && list
                                        .iter()
                                        .all(|x| x.as_str().is_some_and(|s| !s.trim().is_empty()));
                                if !good {
                                    errors.push(format!(
                                        "{vid}: code_trace key must be a non-empty array of non-empty strings"
                                    ));
                                }
                            }
                            Value::String(_) => {}
                            _ => errors.push(format!(
                                "{vid}: code_trace key must be a string or an array of strings"
                            )),
                        }
                    }
                    "parsons" => {
                        if opts < 2 {
                            errors.push(format!("{vid}: parsons requires at least 2 options"));
                        }
                        if !valid_parsons_key(key, opts, variant.indent) {
                            errors.push(format!("{vid}: bad parsons key"));
                        }
                    }
                    _ => {}
                }
            } else if fmt == "code_write" {
                if variant.language.trim().is_empty() {
                    errors.push(format!("{vid}: code_write requires language"));
                }
                let has_sample_tests = value_has_tests(&variant.sample_tests);
                let has_tests = value_has_tests(&variant.tests);
                if variant.rubric.is_empty() && !has_matcher && !has_tests {
                    errors.push(format!(
                        "{vid}: code_write requires at least one of rubric, matcher, or tests"
                    ));
                }
                if !variant.env.trim().is_empty()
                    && (has_sample_tests || has_tests)
                    && variant.oracle.trim().is_empty()
                {
                    warnings.push(format!(
                        "{vid}: code_write with env and tests should provide oracle for solvability verification"
                    ));
                }
            } else if variant.rubric.is_empty() && !has_matcher {
                errors.push(format!("{vid}: open format without rubric"));
            }

            if let Some(diagram) = &variant.diagram {
                validate_diagram_ref(
                    diagram,
                    "diagram",
                    &vid,
                    fmt == "label_diagram",
                    course_dir,
                    &mut errors,
                    &mut warnings,
                );
            }
            if let Some(diagram) = &variant.solution_diagram {
                validate_diagram_ref(
                    diagram,
                    "solution_diagram",
                    &vid,
                    false,
                    course_dir,
                    &mut errors,
                    &mut warnings,
                );
            }

            if matches!(fmt, "pick_false" | "justify_options" | "spot_error")
                && variant.rubric.is_empty()
            {
                errors.push(format!("{vid}: {fmt} needs a justification rubric"));
            }

            if matches!(fmt, "mcq" | "pick_false") && !variant.options.is_empty() {
                let langs: &[String] = if info.languages.is_empty() {
                    std::slice::from_ref(&info.primary_language)
                } else {
                    &info.languages
                };
                for lang in langs {
                    let mut total = 0usize;
                    let mut longest = 0usize;
                    for option in &variant.options {
                        let n = option.resolve(lang, &info.primary_language).chars().count();
                        total += n;
                        longest = longest.max(n);
                    }
                    if (longest as f64) > 1.6 * (total as f64 / variant.options.len() as f64) + 10.0
                    {
                        errors.push(format!(
                            "{vid}: one option is much longer than the others (gives the answer away)"
                        ));
                        break;
                    }
                }
            }

            let mut rubric_ids = HashSet::new();
            let mut duplicate = false;
            for point in &variant.rubric {
                if !rubric_ids.insert(point.id.as_str()) {
                    duplicate = true;
                }
                if point.pts <= 0.0 {
                    errors.push(format!("{vid}: rubric point {} has no pts", point.id));
                }
            }
            if duplicate {
                errors.push(format!("{vid}: duplicate rubric ids"));
            }
        }

        if !missing_lang.is_empty() {
            let parts: Vec<String> = info
                .languages
                .iter()
                .filter_map(|lang| {
                    missing_lang
                        .get(lang.as_str())
                        .filter(|n| **n > 0)
                        .map(|n| format!("{n} without {lang}"))
                })
                .collect();
            if !parts.is_empty() {
                warnings.push(format!(
                    "{}: text fields missing a course language ({})",
                    concept.id,
                    parts.join(", ")
                ));
            }
        }
    }
    for id in &id_order {
        if ids[id] > 1 {
            errors.push(format!("duplicate id {id}"));
        }
    }
    (errors, warnings)
}

fn value_has_tests(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Array(list) => !list.is_empty(),
        Value::String(s) => !s.trim().is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    }
}

/// One failed oracle verification for a `code_write` variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OracleFailure {
    pub variant_id: String,
    pub scope: &'static str,
    pub reason: String,
}

/// Summary returned by [`verify_bank_oracles`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OracleReport {
    pub checked: usize,
    pub passed: usize,
    pub skipped: usize,
    pub failures: Vec<OracleFailure>,
}

/// Execute every `code_write` variant's `oracle` implementation against its
/// `sample_tests` and `tests` inside the hardened OCI sandbox.
///
/// Missing runtimes or uncached preset images are recorded in `skipped` so
/// offline machines without containers degrade cleanly.
pub fn verify_bank_oracles(
    bank_path: &Path,
    sandbox: &dyn crate::sandbox::SandboxRuntime,
) -> OracleReport {
    let mut report = OracleReport::default();
    let Ok(raw) = std::fs::read(bank_path) else {
        return report;
    };
    let Ok(bank) = serde_json::from_slice::<Bank>(&raw) else {
        return report;
    };

    for concept in bank.concepts {
        for (i, raw_variant) in concept.variants.iter().enumerate() {
            let Ok(variant) = serde_json::from_value::<Variant>(raw_variant.clone()) else {
                continue;
            };
            if variant.format != "code_write" {
                continue;
            }
            let env = variant.env.trim();
            let oracle = variant.oracle.trim();
            if env.is_empty() || oracle.is_empty() || !crate::sandbox::is_valid_preset(env) {
                continue;
            }
            let vid = if variant.id.trim().is_empty() {
                format!("{}/v{}", concept.id, i + 1)
            } else {
                variant.id.clone()
            };
            let suites: &[(&'static str, &Value)] = &[
                ("sample_tests", &variant.sample_tests),
                ("tests", &variant.tests),
            ];
            let mut ran_any = false;
            let mut failed = false;
            let mut unavailable = false;
            for &(scope, tests) in suites {
                if !value_has_tests(tests) {
                    continue;
                }
                ran_any = true;
                let req = crate::sandbox::ExecRequest {
                    preset: env.to_owned(),
                    code: variant.oracle.clone(),
                    tests: tests.clone(),
                };
                match sandbox.run(&req) {
                    Ok(res) if res.status == "unavailable" => {
                        unavailable = true;
                        break;
                    }
                    Ok(res) if res.status != "ok" => {
                        failed = true;
                        let detail = res
                            .compile_stderr
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| s.trim().chars().take(240).collect::<String>())
                            .unwrap_or_else(|| res.status.clone());
                        report.failures.push(OracleFailure {
                            variant_id: vid.clone(),
                            scope,
                            reason: format!("{}: {detail}", res.status),
                        });
                    }
                    Ok(res) => {
                        let bad: Vec<String> = res
                            .cases
                            .iter()
                            .filter(|c| !c.passed)
                            .map(|c| c.name.clone())
                            .collect();
                        if !bad.is_empty() {
                            failed = true;
                            report.failures.push(OracleFailure {
                                variant_id: vid.clone(),
                                scope,
                                reason: format!("failed cases: {}", bad.join(", ")),
                            });
                        } else if res.cases.is_empty() {
                            failed = true;
                            report.failures.push(OracleFailure {
                                variant_id: vid.clone(),
                                scope,
                                reason: "no test cases executed".to_owned(),
                            });
                        }
                    }
                    Err(crate::sandbox::SandboxError::Unavailable(_)) => {
                        unavailable = true;
                        break;
                    }
                    Err(err) => {
                        failed = true;
                        report.failures.push(OracleFailure {
                            variant_id: vid.clone(),
                            scope,
                            reason: err.to_string(),
                        });
                    }
                }
            }
            if !ran_any {
                continue;
            }
            if unavailable {
                report.skipped += 1;
            } else {
                report.checked += 1;
                if !failed {
                    report.passed += 1;
                }
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base_info() -> CourseInfo {
        CourseInfo {
            languages: vec!["en".to_owned()],
            primary_language: "en".to_owned(),
            ..CourseInfo::default()
        }
    }

    #[test]
    fn code_write_and_matcher_validation() {
        let dir = tempfile::tempdir().unwrap();
        let valid = json!({
            "topics": [{"id": "m1", "title": "M1"}],
            "concepts": [{
                "id": "c1",
                "topic": "m1",
                "title": "Add",
                "sources": ["notes.md"],
                "variants": [
                    {
                        "id": "c1.a",
                        "format": "code_write",
                        "language": "python",
                        "prompt": "Write add(a, b)",
                        "model_answer": "def add(a, b): return a + b",
                        "tests": ["assert add(1, 2) == 3"]
                    },
                    {
                        "id": "c1.b",
                        "format": "short",
                        "prompt": "Compute 2+2",
                        "model_answer": "4",
                        "choice_points": 1,
                        "matcher": {"kind": "numeric_tol", "expected": 4.0, "tol": 0.0}
                    }
                ]
            }]
        });
        let (errors, _) = validate(
            &serde_json::to_vec(&valid).unwrap(),
            &base_info(),
            &["m1".to_owned()],
            dir.path(),
        );
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");

        let invalid = json!({
            "topics": [{"id": "m1", "title": "M1"}],
            "concepts": [{
                "id": "c1",
                "topic": "m1",
                "title": "Bad",
                "sources": ["notes.md"],
                "variants": [
                    {
                        "id": "c1.bad_code",
                        "format": "code_write",
                        "prompt": "Missing language and grading",
                        "model_answer": "pass"
                    },
                    {
                        "id": "c1.bad_matcher",
                        "format": "short",
                        "prompt": "Bad matcher",
                        "model_answer": "x",
                        "matcher": {"kind": "canonical_set", "expected": []}
                    }
                ]
            }]
        });
        let (errors, _) = validate(
            &serde_json::to_vec(&invalid).unwrap(),
            &base_info(),
            &["m1".to_owned()],
            dir.path(),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("code_write requires language")),
            "expected language error in {errors:?}"
        );
        assert!(
            errors.iter().any(
                |e| e.contains("code_write requires at least one of rubric, matcher, or tests")
            ),
            "expected rubric/matcher/tests error in {errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("invalid matcher parameters")),
            "expected invalid matcher error in {errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("matcher without rubric requires choice_points")),
            "expected choice_points error in {errors:?}"
        );
    }

    #[test]
    fn verify_bank_oracles_passes_fails_and_skips_unavailable() {
        use crate::sandbox::{
            ExecRequest, ExecResult, PullResult, SandboxError, SandboxRuntime, SandboxStatus,
            TestCaseResult,
        };

        struct StubSandbox {
            unavailable: bool,
        }

        impl SandboxRuntime for StubSandbox {
            fn detect(&self, _force: bool) -> SandboxStatus {
                SandboxStatus::unavailable()
            }
            fn run(&self, req: &ExecRequest) -> Result<ExecResult, SandboxError> {
                if self.unavailable {
                    return Err(SandboxError::Unavailable("no docker".to_owned()));
                }
                let ok = req.code.contains("return a + b");
                Ok(ExecResult {
                    preset: req.preset.clone(),
                    status: "ok".to_owned(),
                    duration_ms: 5,
                    compile_stderr: None,
                    cases: vec![TestCaseResult {
                        name: "case_1".to_owned(),
                        passed: ok,
                        weight: 1.0,
                        ..TestCaseResult::default()
                    }],
                })
            }
            fn pull_preset(&self, _preset: &str) -> Result<PullResult, SandboxError> {
                Err(SandboxError::Unavailable("no docker".to_owned()))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let bank_path = dir.path().join("bank.json");
        let bank = json!({
            "topics": [{"id": "m1", "title": "M1"}],
            "concepts": [{
                "id": "c1",
                "topic": "m1",
                "title": "Add",
                "sources": ["notes.md"],
                "variants": [
                    {
                        "id": "c1.ok",
                        "format": "code_write",
                        "prompt": "Write add(a, b)",
                        "model_answer": "return a + b",
                        "oracle": "def add(a, b):\n    return a + b\n",
                        "language": "python",
                        "env": "python",
                        "sample_tests": ["assert add(1, 2) == 3"],
                        "tests": ["assert add(2, 3) == 5"]
                    },
                    {
                        "id": "c1.bad",
                        "format": "code_write",
                        "prompt": "Broken oracle",
                        "model_answer": "return a - b",
                        "oracle": "def add(a, b):\n    return a - b\n",
                        "language": "python",
                        "env": "python",
                        "tests": ["assert add(2, 3) == 5"]
                    },
                    {
                        "id": "c1.missing_oracle",
                        "format": "code_write",
                        "prompt": "Missing oracle",
                        "model_answer": "return 0",
                        "language": "python",
                        "env": "python",
                        "tests": ["assert add(2, 3) == 5"]
                    },
                    {
                        "id": "c1.short",
                        "format": "short",
                        "prompt": "Explain add",
                        "model_answer": "Adds two numbers",
                        "rubric": [{"id": "r1", "point": "Sums inputs", "pts": 1}]
                    }
                ]
            }]
        });
        let raw = serde_json::to_vec(&bank).unwrap();
        std::fs::write(&bank_path, &raw).unwrap();

        // Static validator warns on missing oracle without breaking existing banks.
        let (errors, warnings) = validate(&raw, &base_info(), &["m1".to_owned()], dir.path());
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("c1.missing_oracle") && w.contains("oracle")),
            "expected missing oracle warning in {warnings:?}"
        );

        let report = verify_bank_oracles(&bank_path, &StubSandbox { unavailable: false });
        assert_eq!(report.checked, 2);
        assert_eq!(report.passed, 1);
        assert_eq!(report.skipped, 0);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].variant_id, "c1.bad");
        assert_eq!(report.failures[0].scope, "tests");

        let skipped = verify_bank_oracles(&bank_path, &StubSandbox { unavailable: true });
        assert_eq!(skipped.checked, 0);
        assert_eq!(skipped.skipped, 2);
        assert!(skipped.failures.is_empty());
    }
}
