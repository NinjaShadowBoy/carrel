//! Answer-key checks for the closed formats: one function per format.

use super::Variant;
use serde_json::Value;
use std::collections::HashSet;

/// Report a missing or malformed answer key for a closed-format variant.
pub(super) fn check(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    match variant.format.as_str() {
        "mcq" | "pick_false" => choice(variant, vid, errors),
        "multi" => multi(variant, vid, errors),
        "justify_options" => justify_options(variant, vid, errors),
        "order" => order(variant, vid, errors),
        "label_diagram" => label_diagram(variant, vid, errors),
        "hotspot" => hotspot(variant, vid, errors),
        "code_trace" => code_trace(variant, vid, errors),
        "parsons" => parsons(variant, vid, errors),
        _ => {}
    }
}

fn choice(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    let opts = variant.options.len();
    if !index_in_range(key, opts) {
        errors.push(format!("{vid}: key out of range"));
    }
}

fn multi(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    let opts = variant.options.len();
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

fn justify_options(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    let opts = variant.options.len();
    let good = key
        .as_array()
        .is_some_and(|list| list.len() == opts && list.iter().all(|x| x.as_bool().is_some()));
    if !good {
        errors.push(format!(
            "{vid}: justify_options key must have one boolean per option"
        ));
    }
}

fn order(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    let opts = variant.options.len();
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

fn label_diagram(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    let opts = variant.options.len();
    match variant.diagram.as_ref() {
        Some(diagram) if diagram.mask.len() >= 2 => {
            let list = key.as_array();
            let mut good = list.is_some_and(|l| l.len() == diagram.mask.len());
            if good {
                for x in list.into_iter().flatten() {
                    let Some(k) = x.as_f64() else {
                        good = false;
                        break;
                    };
                    if k != (k as i64) as f64 || k < 0.0 || (k as i64) >= opts as i64 {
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
    }
}

fn hotspot(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    if variant.diagram.is_none() {
        errors.push(format!("{vid}: hotspot requires a diagram"));
    }
    if variant.targets.len() < 2 {
        errors.push(format!("{vid}: hotspot requires at least 2 targets"));
    } else {
        let targets: HashSet<&str> = variant.targets.iter().map(String::as_str).collect();
        match key {
            Value::String(s) if !targets.contains(s.as_str()) => {
                errors.push(format!("{vid}: hotspot key {s:?} must be in targets"))
            }
            Value::Array(list) => {
                let good = !list.is_empty()
                    && list
                        .iter()
                        .all(|x| x.as_str().is_some_and(|s| targets.contains(s)));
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

fn code_trace(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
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

fn parsons(variant: &Variant, vid: &str, errors: &mut Vec<String>) {
    let key = &variant.key;
    let opts = variant.options.len();
    if opts < 2 {
        errors.push(format!("{vid}: parsons requires at least 2 options"));
    }
    if !valid_parsons_key(key, opts, variant.indent) {
        errors.push(format!("{vid}: bad parsons key"));
    }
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
