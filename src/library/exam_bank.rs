//! Pure exam-bank validation, ported from Go `internal/exam/validate.go`.
//! Findings are returned without the `exam/bank.json: ` prefix added by the caller.

use super::{CourseInfo, envelope, valid_timestamp};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

// shortcut: diagram source/label checks (Go validate.go:332-339, 441-465,
// 467-521) and the option-length giveaway heuristic (:343-360) are not ported.

const FORMATS: &[&str] = &[
    "mcq",
    "multi",
    "pick_false",
    "justify_options",
    "order",
    "label_diagram",
    "hotspot",
    "code_trace",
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
    code: String,
    #[serde(rename = "match")]
    match_mode: String,
    indent: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DiagramRef {
    // Parsed only to preserve Go's type errors on malformed diagram references.
    #[allow(dead_code)]
    src: String,
    #[serde(deserialize_with = "null_default")]
    mask: Vec<String>,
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
    super::has_lang(Some(&value), lang, primary)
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

/// Validate bank.json bytes with the course context. `modules` is empty when
/// the course has no syllabus modules, which skips the topic parity check.
pub(crate) fn validate(
    data: &[u8],
    info: &CourseInfo,
    modules: &[String],
) -> (Vec<String>, Vec<String>) {
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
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
            } else if variant.rubric.is_empty() {
                errors.push(format!("{vid}: open format without rubric"));
            }

            if matches!(fmt, "pick_false" | "justify_options" | "spot_error")
                && variant.rubric.is_empty()
            {
                errors.push(format!("{vid}: {fmt} needs a justification rubric"));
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
