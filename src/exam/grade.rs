//! Manual grade output: validation and application, mirroring Go's
//! `exam.ValidateGrades` / `exam.Store.ApplyGrades` used by `carrel grade`.

use super::grading;
use super::store::Store;
use super::types::{
    Attempt, AttemptStatus, GradePoint as StoredGradePoint, Grading, GradingStatus,
};
use crate::fsutil::FsError;
use crate::timeutil;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Structured output of an `exam.grade` job (`docs/design.md`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GradeOutput {
    /// Go's `map[string]map[string]any`: a non-object entry is a decode error.
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub answers: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub items: BTreeMap<String, ItemGrade>,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub misconceptions: Vec<Misconception>,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ItemGrade {
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub points: Vec<GradePoint>,
    #[serde(default)]
    pub feedback: Option<String>,
    #[serde(default)]
    pub contest_resolution: Option<String>,
}

/// Grader input shape: evidence and comment are optional in the wire format.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GradePoint {
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub award: f64,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub evidence: String,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub comment: String,
}

impl GradePoint {
    fn into_stored(self) -> StoredGradePoint {
        StoredGradePoint {
            id: self.id,
            award: self.award,
            evidence: self.evidence,
            comment: self.comment,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Misconception {
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub concept: String,
    #[serde(default, deserialize_with = "crate::fsutil::null_default")]
    pub text: String,
}

/// Result of applying one grade output to an attempt.
#[derive(Debug)]
pub struct ApplyResult {
    pub attempt: Attempt,
    /// Pending item numbers the grader did not return; their grading is "error".
    pub missing: Vec<i64>,
}

fn points_for(item: &super::types::Item) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    if let Some(rows) = item.q.get("rubric").and_then(Value::as_array) {
        for row in rows {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let pts = row.get("pts").and_then(Value::as_f64).unwrap_or(0.0);
            out.insert(id, pts);
        }
    }
    out
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn value_is_blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty() || a.iter().all(value_is_blank),
        Value::Object(m) => m
            .iter()
            .all(|(k, val)| k == "confidence" || value_is_blank(val)),
        _ => false,
    }
}

/// True when the rubric-graded part of an item's answer is empty.
/// For `pick_false` / `justify_options`, the closed choice is auto-scored, so
/// the rubric grades only `answer.text` (the justification).
fn is_blank_rubric_answer(item: &super::types::Item) -> bool {
    let format = item.q.get("format").and_then(Value::as_str).unwrap_or("");
    if matches!(format, "pick_false" | "justify_options") {
        return item.answer.get("text").is_none_or(value_is_blank);
    }
    value_is_blank(&item.answer)
}

fn auto_part_satisfied(item: &super::types::Item) -> bool {
    let format = item.q.get("format").and_then(Value::as_str).unwrap_or("");
    let choice_points = item
        .q
        .get("choice_points")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let auto_gradable = grading::is_closed(format)
        || grading::has_valid_matcher(&item.q)
        || grading::has_sandbox_tests(item);
    !auto_gradable || choice_points == 0.0 || item.auto.is_some()
}

/// Check a grade output against an attempt without changing anything.
/// Item keys are visited in sorted order, as in Go's `ValidateGrades`.
pub fn validate_grades(attempt: &Attempt, output: &GradeOutput) -> Result<(), FsError> {
    let by_number: BTreeMap<String, &super::types::Item> = attempt
        .items
        .iter()
        .map(|item| (item.n.to_string(), item))
        .collect();
    for number in output.answers.keys() {
        if !by_number.contains_key(number) {
            return Err(FsError::Invalid(format!("answers: no item {number}")));
        }
    }
    for (number, grade) in &output.items {
        let Some(item) = by_number.get(number) else {
            return Err(FsError::Invalid(format!("no item {number}")));
        };
        let rubric = points_for(item);
        let mut graded = HashSet::new();
        for point in &grade.points {
            if point.award != 0.0 && point.award != 0.5 && point.award != 1.0 {
                return Err(FsError::Invalid(format!(
                    "item {number}: award must be 0, 0.5 or 1"
                )));
            }
            if !rubric.contains_key(&point.id) {
                return Err(FsError::Invalid(format!(
                    "item {number}: unknown rubric point {:?}",
                    point.id
                )));
            }
            graded.insert(point.id.as_str());
        }
        let missing: Vec<&str> = rubric
            .keys()
            .map(String::as_str)
            .filter(|id| !graded.contains(id))
            .collect();
        if !missing.is_empty() {
            return Err(FsError::Invalid(format!(
                "item {number}: rubric points not graded: [{}]",
                missing.join(" ")
            )));
        }
    }
    Ok(())
}

/// Apply transcribed answers, rubric grades and misconceptions to an attempt.
/// Invalid output leaves the attempt, progress and bank untouched.
pub fn apply_grades(store: &Store, id: &str, output: &GradeOutput) -> Result<ApplyResult, FsError> {
    store.with_attempts_lock(|| {
        let mut attempt = store.load_attempt(id)?;
        if attempt.status == AttemptStatus::InProgress {
            return Err(FsError::Invalid("attempt not submitted yet".into()));
        }
        validate_grades(&attempt, output)?;

        let by_number: BTreeMap<String, usize> = attempt
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| (item.n.to_string(), index))
            .collect();
        let pending_before: HashSet<i64> = attempt
            .items
            .iter()
            .filter(|item| grading::needs_grade(item))
            .map(|item| item.n)
            .collect();

        for (number, fields) in &output.answers {
            let Some(&index) = by_number.get(number) else {
                continue; // already validated; keep Go's map-driven shape
            };
            let item = &mut attempt.items[index];
            let mut merged = item.answer.as_object().cloned().unwrap_or_default();
            for (key, value) in fields {
                merged.insert(key.clone(), value.clone());
            }
            item.answer = Value::Object(merged);
            grading::auto_grade_item(item);
            if !grading::needs_rubric(item) {
                item.grading = None;
            }
        }

        // Screen attempts already hold the learner's answers; score any
        // un-auto-graded closed items from their key so legacy attempts never
        // fail with bogus "grader skipped items" errors when answers is {}.
        if attempt.mode != "paper" {
            for item in &mut attempt.items {
                if item.auto.is_none() {
                    grading::auto_grade_item(item);
                    if item.auto.is_some()
                        && !grading::needs_rubric(item)
                        && item
                            .grading
                            .as_ref()
                            .is_some_and(|g| g.status == GradingStatus::Error)
                    {
                        item.grading = None;
                    }
                }
            }
        }

        let now = timeutil::now_iso();
        for (number, grade) in &output.items {
            let Some(&index) = by_number.get(number) else {
                continue;
            };
            let item = &mut attempt.items[index];
            let rubric = points_for(item);
            let mut pts = 0.0;
            let mut max = 0.0;
            for value in rubric.values() {
                max += *value;
            }
            for point in &grade.points {
                pts += point.award * rubric.get(&point.id).copied().unwrap_or(0.0);
            }
            item.grading = Some(Grading {
                status: GradingStatus::Graded,
                pts: Some(round2(pts)),
                max: Some(max),
                points: if grade.points.is_empty() {
                    None
                } else {
                    Some(
                        grade
                            .points
                            .iter()
                            .cloned()
                            .map(GradePoint::into_stored)
                            .collect(),
                    )
                },
                feedback: grade.feedback.clone().filter(|text| !text.is_empty()),
                grader: Some("manual".to_owned()),
                graded_at: Some(now.clone()),
                error: None,
            });
            if let (Some(resolution), Some(contest)) =
                (grade.contest_resolution.as_deref(), item.contest.as_mut())
                && !resolution.is_empty()
            {
                contest.resolution = resolution.to_owned();
            }
        }

        if !output.answers.is_empty() {
            attempt.needs_transcription = false;
        }

        let mut missing = Vec::new();
        for item in &mut attempt.items {
            if pending_before.contains(&item.n) && grading::needs_grade(item) {
                let unresolved_contest = item
                    .contest
                    .as_ref()
                    .is_some_and(|c| c.resolution.is_empty());
                let paper_untranscribed = attempt.mode == "paper"
                    && (attempt.needs_transcription
                        || !output.answers.contains_key(&item.n.to_string()));
                let can_auto_zero_blank = grading::needs_rubric(item)
                    && auto_part_satisfied(item)
                    && !unresolved_contest
                    && !paper_untranscribed
                    && is_blank_rubric_answer(item);
                if can_auto_zero_blank {
                    let rubric = points_for(item);
                    let max: f64 = rubric.values().sum();
                    let points: Vec<StoredGradePoint> = rubric
                        .keys()
                        .map(|id| StoredGradePoint {
                            id: id.clone(),
                            award: 0.0,
                            evidence: String::new(),
                            comment: "No answer.".to_owned(),
                        })
                        .collect();
                    tracing::info!(
                        attempt = %id,
                        item = item.n,
                        max,
                        "grader omitted blank rubric item; auto-scored 0"
                    );
                    item.grading = Some(Grading {
                        status: GradingStatus::Graded,
                        pts: Some(0.0),
                        max: Some(max),
                        points: (!points.is_empty()).then_some(points),
                        feedback: Some("No answer.".to_owned()),
                        grader: Some("auto_blank".to_owned()),
                        graded_at: Some(now.clone()),
                        error: None,
                    });
                    continue;
                }
                missing.push(item.n);
                if grading::needs_rubric(item) || !grading::item_done(item) {
                    item.grading = Some(Grading {
                        status: GradingStatus::Error,
                        error: Some("the grader returned no grade for this item".to_owned()),
                        ..Grading::default()
                    });
                }
            }
        }

        grading::finalize(&mut attempt);
        store.save_attempt_locked(&attempt)?;
        store.recompute()?;
        let entries: Vec<(String, String)> = output
            .misconceptions
            .iter()
            .map(|entry| (entry.concept.clone(), entry.text.clone()))
            .collect();
        store.add_misconceptions(&entries)?;
        Ok(ApplyResult { attempt, missing })
    })
}

/// Strict Codex schema equivalent of `exam.grade.json` (`internal/app/codexgrade.go`).
pub const CODEX_GRADE_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["answers", "items", "misconceptions", "summary"],
  "properties": {
    "answers": {"type": "array", "items": {
      "type": "object", "additionalProperties": false,
      "required": ["n", "choice", "text", "confidence"],
      "properties": {
        "n": {"type": "string"},
        "choice": {"type": "string"},
        "text": {"type": "string"},
        "confidence": {"type": "string", "enum": ["sure", "unsure", "guess", ""]}
      }}},
    "items": {"type": "array", "items": {
      "type": "object", "additionalProperties": false,
      "required": ["n", "points", "feedback", "contest_resolution"],
      "properties": {
        "n": {"type": "string"},
        "points": {"type": "array", "items": {
          "type": "object", "additionalProperties": false,
          "required": ["id", "award", "evidence", "comment"],
          "properties": {
            "id": {"type": "string"},
            "award": {"type": "number", "enum": [0, 0.5, 1]},
            "evidence": {"type": "string"},
            "comment": {"type": "string"}
          }}},
        "feedback": {"type": "string"},
        "contest_resolution": {"type": "string"}
      }}},
    "misconceptions": {"type": "array", "items": {
      "type": "object", "additionalProperties": false,
      "required": ["concept", "text"],
      "properties": {"concept": {"type": "string"}, "text": {"type": "string"}}}},
    "summary": {"type": "string"}
  }
}"#;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CodexAnswerRow {
    n: String,
    choice: String,
    text: String,
    confidence: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CodexItemRow {
    n: String,
    points: Vec<GradePoint>,
    feedback: String,
    contest_resolution: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CodexGradeDoc {
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    answers: Vec<CodexAnswerRow>,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    items: Vec<CodexItemRow>,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    misconceptions: Vec<Misconception>,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    summary: String,
}

/// Converts Codex's strict array encoding (or canonical object shape) into `GradeOutput`.
pub fn from_codex_grade(raw: &Value) -> Result<GradeOutput, FsError> {
    if raw.get("items").is_some_and(Value::is_object) {
        return Ok(serde_json::from_value(raw.clone())?);
    }
    let doc: CodexGradeDoc = serde_json::from_value(raw.clone())?;
    let mut answers = BTreeMap::new();
    for a in doc.answers {
        let mut map = BTreeMap::new();
        map.insert("text".to_owned(), Value::String(a.text));
        let choice = a.choice.trim();
        if !choice.is_empty() {
            let parsed: Value = serde_json::from_str(choice).map_err(|_| {
                FsError::Invalid(format!("answers {}: choice {:?} is not JSON", a.n, choice))
            })?;
            map.insert("choice".to_owned(), parsed);
        }
        if !a.confidence.is_empty() {
            map.insert("confidence".to_owned(), Value::String(a.confidence));
        }
        answers.insert(a.n, map);
    }
    let mut items = BTreeMap::new();
    for it in doc.items {
        items.insert(
            it.n,
            ItemGrade {
                points: it.points,
                feedback: (!it.feedback.is_empty()).then_some(it.feedback),
                contest_resolution: (!it.contest_resolution.is_empty())
                    .then_some(it.contest_resolution),
            },
        );
    }
    Ok(GradeOutput {
        answers,
        items,
        misconceptions: doc.misconceptions,
        summary: doc.summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exam::types::{Contest, Item};
    use serde_json::json;

    fn make_store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "C".to_owned(), "en".to_owned());
        (dir, store)
    }

    fn save_attempt(
        store: &Store,
        id: &str,
        mode: &str,
        needs_transcription: bool,
        items: Vec<Item>,
    ) {
        let attempt = Attempt {
            id: id.to_owned(),
            course: "C".to_owned(),
            mode: mode.to_owned(),
            kind: "exam".to_owned(),
            status: AttemptStatus::Submitted,
            created: "2026-12-20T12:00:00Z".to_owned(),
            needs_transcription,
            items,
            ..Attempt::default()
        };
        store
            .with_attempts_lock(|| store.save_attempt_locked(&attempt))
            .unwrap();
    }

    fn rubric_item(n: i64, format: &str, answer: Value, contest: Option<Contest>) -> Item {
        Item {
            n,
            concept: "c1".to_owned(),
            points: 3.0,
            q: json!({
                "format": format,
                "rubric": [
                    {"id": "r1", "pts": 2.0, "text": "core"},
                    {"id": "r2", "pts": 1.0, "text": "detail"}
                ]
            }),
            answer,
            contest,
            ..Item::default()
        }
    }

    #[test]
    fn omitted_blank_rubric_item_auto_scores_zero() {
        let (_dir, store) = make_store();
        save_attempt(
            &store,
            "a1",
            "screen",
            false,
            vec![
                rubric_item(8, "open", json!({"text": "   "}), None),
                rubric_item(9, "code_write", Value::Null, None),
                rubric_item(10, "open", json!({"confidence": "guess"}), None),
            ],
        );
        let out = GradeOutput {
            summary: "Left blank.".to_owned(),
            ..GradeOutput::default()
        };
        let res = apply_grades(&store, "a1", &out).unwrap();
        assert!(res.missing.is_empty());
        assert_eq!(res.attempt.status, AttemptStatus::Graded);
        for it in &res.attempt.items {
            let g = it.grading.as_ref().unwrap();
            assert_eq!(g.status, GradingStatus::Graded);
            assert_eq!(g.pts, Some(0.0));
            assert_eq!(g.max, Some(3.0));
            assert_eq!(g.grader.as_deref(), Some("auto_blank"));
            assert_eq!(g.points.as_ref().unwrap().len(), 2);
        }
    }

    #[test]
    fn omitted_non_blank_or_contested_or_untranscribed_paper_still_errors() {
        let (_dir, store) = make_store();
        save_attempt(
            &store,
            "a2",
            "screen",
            false,
            vec![
                rubric_item(1, "open", json!({"text": "actual answer"}), None),
                rubric_item(
                    2,
                    "open",
                    json!({"text": ""}),
                    Some(Contest {
                        note: "wrong key".to_owned(),
                        at: "2026-12-20T12:00:00Z".to_owned(),
                        resolution: String::new(),
                    }),
                ),
                rubric_item(3, "open", Value::Null, None),
            ],
        );
        let res = apply_grades(&store, "a2", &GradeOutput::default()).unwrap();
        assert_eq!(res.missing, vec![1, 2]);
        assert_eq!(
            res.attempt.items[2].grading.as_ref().unwrap().status,
            GradingStatus::Graded
        );

        save_attempt(
            &store,
            "p1",
            "paper",
            true,
            vec![rubric_item(1, "open", Value::Null, None)],
        );
        let res_paper = apply_grades(&store, "p1", &GradeOutput::default()).unwrap();
        assert_eq!(res_paper.missing, vec![1]);
    }
}
