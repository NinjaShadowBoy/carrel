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
    #[serde(default)]
    pub answers: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default)]
    pub items: BTreeMap<String, ItemGrade>,
    #[serde(default)]
    pub misconceptions: Vec<Misconception>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ItemGrade {
    #[serde(default)]
    pub points: Vec<GradePoint>,
    #[serde(default)]
    pub feedback: Option<String>,
    #[serde(default)]
    pub contest_resolution: Option<String>,
}

/// Grader input shape: evidence and comment are optional in the wire format.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GradePoint {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub award: f64,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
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
    #[serde(default)]
    pub concept: String,
    #[serde(default)]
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
    answers: Vec<CodexAnswerRow>,
    items: Vec<CodexItemRow>,
    misconceptions: Vec<Misconception>,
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
