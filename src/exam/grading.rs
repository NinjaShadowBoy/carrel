//! Deterministic offline grading for submitted attempts. Closed formats are
//! scored locally; rubric/open parts stay pending for a provider.

use super::types::{Attempt, AttemptStatus, Auto, GradingStatus, Item, Matcher, Score};
use crate::fsutil::FsError;
use crate::sandbox::{ExecResult, is_valid_preset};
use serde_json::Value;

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

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Go's `normTrace`: newlines first, then the bank's `match` mode.
fn norm_trace(value: &str, mode: &str) -> String {
    let value = value.replace("\r\n", "\n").replace('\r', "\n");
    match mode {
        "exact" => value,
        "collapsed" => value.split_whitespace().collect::<Vec<_>>().join(" "),
        "case_insensitive" => value
            .split('\n')
            .map(|line| line.trim_end_matches([' ', '\t']).to_lowercase())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned(),
        // "", "trimmed"
        _ => value
            .split('\n')
            .map(|line| line.trim_end_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned(),
    }
}

#[derive(Clone, Copy)]
struct ParsonsLine {
    line: i64,
    indent: i64,
    keyed: bool,
}

/// Go's `parsonsAnswer`: numbers are flat lines; objects may carry indentation.
fn parsons_answer(value: &Value) -> Vec<ParsonsLine> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            if let Some(line) = item.as_f64() {
                return Some(ParsonsLine {
                    line: line as i64,
                    indent: 0,
                    keyed: false,
                });
            }
            let line = item.get("line")?.as_f64()? as i64;
            let indent = item.get("indent").and_then(Value::as_f64);
            Some(ParsonsLine {
                line,
                indent: indent.unwrap_or(0.0) as i64,
                keyed: indent.is_some(),
            })
        })
        .collect()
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
        "code_trace" => {
            let mode = item.q.get("match").and_then(Value::as_str).unwrap_or("");
            let answer = choice
                .as_str()
                .filter(|text| !text.is_empty())
                .or_else(|| item.answer.get("text").and_then(Value::as_str))
                .unwrap_or("");
            let got = norm_trace(answer, mode);
            match key {
                Value::String(expected) if got == norm_trace(expected, mode) => choice_points,
                Value::Array(_) => {
                    let matches = key.as_array().is_some_and(|keys| {
                        keys.iter()
                            .filter_map(Value::as_str)
                            .any(|expected| got == norm_trace(expected, mode))
                    });
                    if matches { choice_points } else { 0.0 }
                }
                _ => 0.0,
            }
        }
        "parsons" => {
            let keys = parsons_answer(key);
            let chosen = parsons_answer(choice);
            if keys.is_empty() {
                0.0
            } else {
                let ok = keys
                    .iter()
                    .zip(chosen.iter())
                    .filter(|(expected, actual)| {
                        expected.line == actual.line
                            && (!expected.keyed
                                || (actual.keyed && expected.indent == actual.indent))
                    })
                    .count() as i64;
                let extra = (chosen.len() as i64 - keys.len() as i64).max(0);
                choice_points * (ok - extra).max(0) as f64 / keys.len() as f64
            }
        }
        _ => 0.0,
    };
    round(value)
}

fn parse_matcher(q: &Value) -> Option<Matcher> {
    let raw = q.get("matcher").filter(|v| !v.is_null())?;
    let matcher: Matcher = serde_json::from_value(raw.clone()).ok()?;
    matcher.is_valid().then_some(matcher)
}

pub(crate) fn has_valid_matcher(q: &Value) -> bool {
    parse_matcher(q).is_some()
}

fn matcher_answer(item: &Item) -> &str {
    item.answer
        .get("choice")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .or_else(|| item.answer.get("text").and_then(Value::as_str))
        .unwrap_or("")
}

fn has_rubric(item: &Item) -> bool {
    item.q
        .get("rubric")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty())
}

pub(crate) fn needs_rubric(item: &Item) -> bool {
    has_rubric(item)
}

/// Go's `AutoGrade` for one item after its answer changed: score a closed
/// or matcher-backed item deterministically, and drop stale auto credit otherwise.
pub(crate) fn auto_grade_item(item: &mut Item) {
    let format = item.q.get("format").and_then(Value::as_str).unwrap_or("");
    let choice_points = item
        .q
        .get("choice_points")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if choice_points == 0.0 {
        item.auto = None;
        return;
    }
    if let Some(matcher) = parse_matcher(&item.q) {
        let pts = if matcher.matches(matcher_answer(item)) {
            round(choice_points)
        } else {
            0.0
        };
        item.auto = Some(Auto {
            pts,
            max: choice_points,
        });
        return;
    }
    let key = item.q.get("key").filter(|value| !value.is_null());
    if !CLOSED.contains(&format) || key.is_none() {
        item.auto = None;
        return;
    }
    item.auto = Some(Auto {
        pts: auto_points(item, format, key.unwrap_or(&Value::Null), choice_points),
        max: choice_points,
    });
}

pub(crate) fn has_sandbox_tests(item: &Item) -> bool {
    let valid_env = item
        .q
        .get("env")
        .and_then(Value::as_str)
        .is_some_and(is_valid_preset);
    let has_tests = match item.q.get("tests") {
        None | Some(Value::Null) => false,
        Some(Value::Array(list)) => !list.is_empty(),
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        Some(_) => true,
    };
    valid_env && has_tests
}

/// Apply a post-submit sandbox `ExecResult` to an item.
/// Returns `true` when the item received an objective auto score.
pub(crate) fn apply_exec_result(item: &mut Item, exec: ExecResult) {
    let choice_points = item
        .q
        .get("choice_points")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if exec.status != "unavailable" && choice_points != 0.0 {
        if !exec.cases.is_empty() {
            let total: f64 = exec
                .cases
                .iter()
                .map(|c| if c.weight > 0.0 { c.weight } else { 1.0 })
                .sum();
            let passed: f64 = exec
                .cases
                .iter()
                .filter(|c| c.passed)
                .map(|c| if c.weight > 0.0 { c.weight } else { 1.0 })
                .sum();
            if total > 0.0 {
                item.auto = Some(Auto {
                    pts: round(choice_points * passed / total),
                    max: choice_points,
                });
            }
        } else if matches!(
            exec.status.as_str(),
            "compile_error" | "timeout" | "runtime_error"
        ) {
            item.auto = Some(Auto {
                pts: 0.0,
                max: choice_points,
            });
        }
    }
    item.exec = Some(exec);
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
    let auto_gradable =
        CLOSED.contains(&format) || has_valid_matcher(&item.q) || has_sandbox_tests(item);
    if auto_gradable && choice_points != 0.0 && item.auto.is_none() {
        return false;
    }
    !has_rubric(item)
        || item
            .grading
            .as_ref()
            .is_some_and(|g| g.status == GradingStatus::Graded)
}

pub(crate) fn needs_grade(item: &Item) -> bool {
    !item_done(item)
        || item
            .contest
            .as_ref()
            .is_some_and(|c| c.resolution.is_empty())
}

pub fn has_pending(attempt: &Attempt) -> bool {
    attempt.status == AttemptStatus::Submitted && attempt.items.iter().any(needs_grade)
}

/// Recompute status and score the way the Go exam engine's Finalize does.
pub fn finalize(attempt: &mut Attempt) {
    if attempt.status == AttemptStatus::InProgress {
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
        AttemptStatus::Submitted
    } else {
        AttemptStatus::Graded
    };
    attempt.score = Some(Score {
        pts: round(pts),
        max,
        on20: if max == 0.0 {
            0.0
        } else {
            round(20.0 * pts / max)
        },
        pending_items: pending,
    });
}

/// Grade every locally verifiable item and finalize the attempt.
/// Returns the number of items graded; rubric/open items stay pending for a
/// provider and are reported by item number.
pub fn grade_locally(attempt: &mut Attempt, _now: &str) -> Result<i64, FsError> {
    if attempt.mode == "paper" && attempt.needs_transcription {
        return Err(FsError::Invalid(
            "paper exam needs AI transcription before grading".to_owned(),
        ));
    }
    let mut graded = 0;
    let mut pending_rubric = Vec::new();
    let mut pending_contest = Vec::new();
    let mut missing = None;
    for item in &mut attempt.items {
        if !needs_grade(item) {
            if !has_rubric(item)
                && item.auto.is_some()
                && item
                    .grading
                    .as_ref()
                    .is_some_and(|g| g.status == GradingStatus::Error)
            {
                item.grading = None;
            }
            continue;
        }
        let format = item.q.get("format").and_then(Value::as_str).unwrap_or("");
        let key = item.q.get("key").filter(|v| !v.is_null());
        let choice_points = item
            .q
            .get("choice_points")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let rubric_graded = has_rubric(item)
            && item
                .grading
                .as_ref()
                .is_some_and(|g| g.status == GradingStatus::Graded);
        let rubric_pending = has_rubric(item) && !rubric_graded;
        let contest_pending = item
            .contest
            .as_ref()
            .is_some_and(|c| c.resolution.is_empty());
        let matcher = parse_matcher(&item.q);
        let closed_key = CLOSED.contains(&format) && key.is_some() && choice_points != 0.0;
        let sandbox_scored = has_sandbox_tests(item) && item.auto.is_some();
        let auto_score = matcher.is_some() && choice_points != 0.0 || closed_key;

        if auto_score {
            let newly_scored = item.auto.is_none();
            let pts = if let Some(ref m) = matcher {
                if m.matches(matcher_answer(item)) {
                    round(choice_points)
                } else {
                    0.0
                }
            } else {
                auto_points(item, format, key.unwrap_or(&Value::Null), choice_points)
            };
            item.auto = Some(Auto {
                pts,
                max: choice_points,
            });
            if !has_rubric(item)
                && item
                    .grading
                    .as_ref()
                    .is_some_and(|g| g.status == GradingStatus::Error)
            {
                item.grading = None;
            }
            if newly_scored {
                graded += 1;
            }
        }
        if rubric_pending {
            pending_rubric.push(item.n);
        }
        if contest_pending {
            pending_contest.push(item.n);
        }
        if !auto_score && !sandbox_scored && !rubric_graded && !rubric_pending && !contest_pending {
            missing = Some(item.n);
            break;
        }
        if !auto_score && (sandbox_scored || rubric_graded) && !contest_pending {
            graded += 1;
        }
    }
    // Persist any closed credit earned before the provider error.
    if graded > 0 || (missing.is_none() && pending_rubric.is_empty() && pending_contest.is_empty())
    {
        finalize(attempt);
    }
    if let Some(n) = missing {
        return Err(FsError::Invalid(format!(
            "item {n} needs AI grading: the bank has no key or rubric"
        )));
    }
    if !pending_rubric.is_empty() {
        let items = pending_rubric
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        return Err(FsError::Invalid(format!(
            "item(s) [{items}] need AI grading: rubric points require a provider"
        )));
    }
    if !pending_contest.is_empty() {
        let items = pending_contest
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        return Err(FsError::Invalid(format!(
            "item(s) [{items}] need AI grading: contested items require a provider"
        )));
    }
    Ok(graded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn code_trace_and_parsons_are_graded_offline() {
        for (format, key, answer) in [
            ("code_trace", json!("x = 1"), json!({"choice": "x = 1"})),
            ("parsons", json!([0, 2, 1]), json!({"choice": [0, 2, 1]})),
        ] {
            let mut attempt = Attempt {
                status: AttemptStatus::Submitted,
                items: vec![Item {
                    n: 1,
                    points: 2.0,
                    q: json!({"format": format, "key": key, "choice_points": 2}),
                    answer,
                    ..Item::default()
                }],
                ..Attempt::default()
            };
            assert_eq!(grade_locally(&mut attempt, "now").unwrap(), 1);
            assert_eq!(attempt.items[0].auto.as_ref().map(|a| a.pts), Some(2.0));
            assert!(item_done(&attempt.items[0]));
            assert_eq!(attempt.score.as_ref().map(|s| s.pts), Some(2.0));
        }
    }

    #[test]
    fn mcq_key_grades_without_a_provider() {
        let mut attempt = Attempt {
            status: AttemptStatus::Submitted,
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
        assert_eq!(attempt.status, AttemptStatus::Graded);
    }

    #[test]
    fn objective_matchers_grade_offline_with_zero_ai() {
        // numeric_tol: dot & comma decimals, whitespace, units, strict rejection of non-numeric junk
        let mut numeric_attempt = Attempt {
            status: AttemptStatus::Submitted,
            items: vec![
                Item {
                    n: 1,
                    points: 2.0,
                    q: json!({
                        "format": "short",
                        "choice_points": 2.0,
                        "matcher": {"kind": "numeric_tol", "expected": 2.75, "tol": 0.01}
                    }),
                    answer: json!({"text": "  2,752 ms "}),
                    ..Item::default()
                },
                Item {
                    n: 2,
                    points: 2.0,
                    q: json!({
                        "format": "short",
                        "choice_points": 2.0,
                        "matcher": {"kind": "numeric_tol", "expected": 42.0, "tol": 0.0}
                    }),
                    answer: json!({"text": "42 and 43"}),
                    ..Item::default()
                },
            ],
            ..Attempt::default()
        };
        assert_eq!(grade_locally(&mut numeric_attempt, "now").unwrap(), 2);
        assert_eq!(
            numeric_attempt.items[0].auto.as_ref().map(|a| a.pts),
            Some(2.0)
        );
        assert_eq!(
            numeric_attempt.items[1].auto.as_ref().map(|a| a.pts),
            Some(0.0)
        );

        // exact_output: CRLF normalization, trim & ignore_case flags
        let mut exact_attempt = Attempt {
            status: AttemptStatus::Submitted,
            items: vec![Item {
                n: 1,
                points: 3.0,
                q: json!({
                    "format": "code_write",
                    "language": "python",
                    "choice_points": 3.0,
                    "matcher": {
                        "kind": "exact_output",
                        "expected": "Hello\nWorld",
                        "trim": true,
                        "ignore_case": true
                    }
                }),
                answer: json!({"text": "  hello\r\nWORLD\n"}),
                ..Item::default()
            }],
            ..Attempt::default()
        };
        assert_eq!(grade_locally(&mut exact_attempt, "now").unwrap(), 1);
        assert_eq!(
            exact_attempt.items[0].auto.as_ref().map(|a| a.pts),
            Some(3.0)
        );
        assert_eq!(exact_attempt.status, AttemptStatus::Graded);

        // canonical_set: comma/newline splitting, deduplication, order-insensitive
        let mut set_attempt = Attempt {
            status: AttemptStatus::Submitted,
            items: vec![Item {
                n: 1,
                points: 2.0,
                q: json!({
                    "format": "short",
                    "choice_points": 2.0,
                    "matcher": {
                        "kind": "canonical_set",
                        "expected": ["Atomicity", "Consistency", "Isolation"],
                        "ignore_case": true
                    }
                }),
                answer: json!({"text": "isolation, atomicity\nconsistency, atomicity"}),
                ..Item::default()
            }],
            ..Attempt::default()
        };
        assert_eq!(grade_locally(&mut set_attempt, "now").unwrap(), 1);
        assert_eq!(set_attempt.items[0].auto.as_ref().map(|a| a.pts), Some(2.0));
        assert!(has_valid_matcher(&set_attempt.items[0].q));
    }
}
