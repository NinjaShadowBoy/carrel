//! Deterministic offline grading for submitted attempts. No provider CLI is
//! available in this port, so only answers the bank can verify exactly are
//! graded locally; anything else returns an error naming the missing key.

use super::types::{Attempt, Auto, GradePoint, Grading, Item, Score};
use crate::fsutil::FsError;
use serde_json::Value;

// Kept for item_done so these formats stay pending; they are never scored
// locally (see PROVIDER_ONLY) because their answers need line-level matching.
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

const PROVIDER_ONLY: &[&str] = &["code_trace", "parsons"];

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn text_value(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Object(map) => map
            .get("en")
            .or_else(|| map.get("fr"))
            .or_else(|| map.values().next())
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

fn norm(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| equal(a, b))
        }
        _ => false,
    }
}

fn numeric_set(value: &Value) -> Vec<f64> {
    let mut out = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(n) = item.as_f64()
                && !out.contains(&n)
            {
                out.push(n);
            }
        }
    }
    out
}

fn auto_points(item: &Item, format: &str, key: &Value, choice_points: f64) -> f64 {
    let answer = &item.answer;
    let choice = answer.get("choice").unwrap_or(&Value::Null);
    let value = match format {
        "mcq" | "pick_false" => {
            if equal(choice, key) {
                choice_points
            } else {
                0.0
            }
        }
        "multi" => {
            let keys = numeric_set(key);
            let chosen = numeric_set(choice);
            let right = chosen.iter().filter(|n| keys.contains(n)).count();
            let wrong = chosen.len() - right;
            if keys.is_empty() {
                0.0
            } else {
                choice_points * (right as f64 - wrong as f64).max(0.0) / keys.len() as f64
            }
        }
        "justify_options" | "order" | "label_diagram" => {
            let keys = key.as_array().cloned().unwrap_or_default();
            let chosen = choice.as_array().cloned().unwrap_or_default();
            let ok = keys
                .iter()
                .zip(chosen.iter())
                .filter(|(k, c)| equal(k, c))
                .count();
            if keys.is_empty() {
                0.0
            } else {
                choice_points * ok as f64 / keys.len() as f64
            }
        }
        "hotspot" => {
            let choice = if choice.is_null() {
                answer.get("region").unwrap_or(&Value::Null)
            } else {
                choice
            };
            match key {
                Value::String(expected) => {
                    if choice.as_str() == Some(expected.as_str()) {
                        choice_points
                    } else {
                        0.0
                    }
                }
                Value::Array(_) => {
                    let keys = key
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>())
                        .unwrap_or_default();
                    let chosen: Vec<&str> = if let Some(s) = choice.as_str() {
                        vec![s]
                    } else {
                        choice
                            .as_array()
                            .map(|a| a.iter().filter_map(Value::as_str).collect())
                            .unwrap_or_default()
                    };
                    let right = chosen.iter().filter(|s| keys.contains(s)).count();
                    let wrong = chosen.len() - right;
                    if keys.is_empty() {
                        0.0
                    } else {
                        choice_points * (right as f64 - wrong as f64).max(0.0) / keys.len() as f64
                    }
                }
                _ => 0.0,
            }
        }
        // code_trace and parsons are rejected before this point; scoring them
        // by JSON equality would award wrong points for line-level answers.
        _ => 0.0,
    };
    round(value)
}

fn has_rubric(item: &Item) -> bool {
    item.q
        .get("rubric")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty())
}

pub(crate) fn is_closed(format: &str) -> bool {
    CLOSED.contains(&format)
}

pub(crate) fn item_done(item: &Item) -> bool {
    let format = item.q.get("format").and_then(Value::as_str).unwrap_or("");
    let choice_points = item
        .q
        .get("choice_points")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if CLOSED.contains(&format) && choice_points != 0.0 && item.auto.is_none() {
        return false;
    }
    !has_rubric(item) || item.grading.as_ref().is_some_and(|g| g.status == "graded")
}

fn needs_grade(item: &Item) -> bool {
    !item_done(item)
        || item
            .contest
            .as_ref()
            .is_some_and(|c| c.resolution.is_empty())
}

pub fn has_pending(attempt: &Attempt) -> bool {
    attempt.status == "submitted" && attempt.items.iter().any(needs_grade)
}

/// Recompute status and score the way the Go exam engine's Finalize does.
pub fn finalize(attempt: &mut Attempt) {
    if attempt.status == "in_progress" {
        return;
    }
    let mut pts = 0.0;
    let mut max = 0.0;
    let mut pending = 0;
    for item in &attempt.items {
        max += item.points;
        pts += item.auto.as_ref().map_or(0.0, |a| a.pts)
            + item.grading.as_ref().and_then(|g| g.pts).unwrap_or(0.0);
        if !item_done(item) {
            pending += 1;
        }
    }
    let contested = attempt
        .items
        .iter()
        .any(|it| it.contest.as_ref().is_some_and(|c| c.resolution.is_empty()));
    attempt.status = if pending > 0 || contested {
        "submitted"
    } else {
        "graded"
    }
    .to_owned();
    attempt.score = Some(Score {
        pts: round(pts),
        max: round(max),
        on20: if max == 0.0 {
            0.0
        } else {
            round(20.0 * pts / max)
        },
        pending_items: pending,
    });
}

/// Grade every locally verifiable item and finalize the attempt.
/// Returns the number of items graded; errors when an item needs a provider.
pub fn grade_locally(attempt: &mut Attempt, now: &str) -> Result<i64, FsError> {
    let mut graded = 0;
    for item in &mut attempt.items {
        if !needs_grade(item) {
            continue;
        }
        let format = item.q.get("format").and_then(Value::as_str).unwrap_or("");
        if PROVIDER_ONLY.contains(&format) {
            return Err(FsError::Invalid(format!(
                "item {} needs AI grading: {format} requires provider matching",
                item.n
            )));
        }
        let key = item.q.get("key").filter(|v| !v.is_null());
        let choice_points = item
            .q
            .get("choice_points")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let rubric = item
            .q
            .get("rubric")
            .and_then(Value::as_array)
            .filter(|r| !r.is_empty());
        let model_answer = item.q.get("model_answer").and_then(text_value);
        let mut graded_item = false;

        if CLOSED.contains(&format) && key.is_some() && choice_points != 0.0 {
            item.auto = Some(Auto {
                pts: auto_points(item, format, key.unwrap_or(&Value::Null), choice_points),
                max: choice_points,
            });
            graded_item = true;
        }

        if let Some(points) = rubric {
            let Some(expected) = model_answer else {
                return Err(FsError::Invalid(format!(
                    "item {} needs AI grading: the bank has no model_answer",
                    item.n
                )));
            };
            let answer_text = item.answer.get("text").and_then(Value::as_str);
            let matched = answer_text.is_some_and(|text| norm(text) == norm(&expected));
            let mut awarded = Vec::new();
            let mut pts = 0.0;
            let mut max = 0.0;
            for point in points {
                let id = point
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let weight = point.get("pts").and_then(Value::as_f64).unwrap_or(0.0);
                let award = if matched { 1.0 } else { 0.0 };
                max += weight;
                pts += award * weight;
                awarded.push(GradePoint {
                    id,
                    award,
                    evidence: if matched {
                        "exact answer match"
                    } else {
                        "no exact answer match"
                    }
                    .to_owned(),
                    comment: "local grading".to_owned(),
                });
            }
            item.grading = Some(Grading {
                status: "graded".to_owned(),
                pts: Some(round(pts)),
                max: Some(round(max)),
                points: Some(awarded),
                feedback: Some(
                    if matched {
                        "Exact match with the bank answer"
                    } else {
                        "No exact match with the bank answer"
                    }
                    .to_owned(),
                ),
                grader: Some("local".to_owned()),
                graded_at: Some(now.to_owned()),
                error: None,
            });
            graded_item = true;
        }

        if !graded_item {
            return Err(FsError::Invalid(format!(
                "item {} needs AI grading: the bank has no key or rubric",
                item.n
            )));
        }
        if let Some(contest) = item.contest.as_mut()
            && contest.resolution.is_empty()
        {
            contest.resolution = "reviewed".to_owned();
        }
        graded += 1;
    }
    finalize(attempt);
    Ok(graded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn code_trace_and_parsons_are_left_to_the_provider() {
        for (format, key, answer) in [
            ("code_trace", json!("x = 1"), json!({"choice": "x = 1"})),
            ("parsons", json!([0, 2, 1]), json!({"choice": [0, 2, 1]})),
        ] {
            let mut attempt = Attempt {
                status: "submitted".to_owned(),
                items: vec![Item {
                    n: 1,
                    points: 2.0,
                    q: json!({"format": format, "key": key, "choice_points": 2}),
                    answer,
                    ..Item::default()
                }],
                ..Attempt::default()
            };
            let error = grade_locally(&mut attempt, "now").unwrap_err();
            assert!(error.to_string().contains("AI grading"), "{error}");
            assert!(
                attempt.items[0].auto.is_none(),
                "{format} got a local score"
            );
            assert!(!item_done(&attempt.items[0]));
            assert!(attempt.score.is_none());
        }
    }

    #[test]
    fn mcq_key_grades_without_a_provider() {
        let mut attempt = Attempt {
            status: "submitted".to_owned(),
            items: vec![Item {
                n: 1,
                points: 2.0,
                q: json!({"format": "mcq", "key": 1, "choice_points": 2}),
                answer: json!({"choice": 1}),
                ..Item::default()
            }],
            ..Attempt::default()
        };
        assert_eq!(grade_locally(&mut attempt, "now").unwrap(), 1);
        assert_eq!(attempt.score.as_ref().map(|s| s.pts), Some(2.0));
        assert_eq!(attempt.status, "graded");
    }
}
