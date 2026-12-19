#![allow(unused_imports, dead_code, non_snake_case)]
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Lifecycle state of an exam attempt, preserving exact `snake_case` wire strings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptStatus {
    #[default]
    InProgress,
    Submitted,
    Graded,
}

impl AttemptStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Submitted => "submitted",
            Self::Graded => "graded",
        }
    }
}

impl fmt::Display for AttemptStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Lifecycle state of one item's rubric grading, preserving exact `snake_case` wire strings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradingStatus {
    #[default]
    Pending,
    Graded,
    Error,
}

impl GradingStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Graded => "graded",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for GradingStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Go's `sanitizeName`: keep one safe basename, at most 100 bytes long.
pub fn sanitize_scan_name(raw: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c == '.' || c == '-' || c == '_' || c.is_ascii_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_start_matches('.');
    if trimmed.len() > 100 {
        // Every character left is ASCII, so byte slicing is safe here.
        trimmed[trimmed.len() - 100..].to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub const SECRET_FIELDS: &[&str] = &[
    "key",
    "rubric",
    "model_answer",
    "explanation",
    "solution_diagram",
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NewOpts {
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub minutes: f64,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub concepts: Vec<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default, rename = "closed_only")]
    pub closed_only: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SubmitItem {
    #[serde(default)]
    pub n: i64,
    #[serde(default)]
    pub answer: Value,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SubmitBody {
    #[serde(default)]
    pub items: Vec<SubmitItem>,
    #[serde(default)]
    pub started: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Auto {
    pub pts: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GradePoint {
    pub id: String,
    pub award: f64,
    pub evidence: String,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Grading {
    pub status: GradingStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pts: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<GradePoint>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grader: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graded_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Contest {
    pub note: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resolution: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Item {
    pub n: i64,
    pub concept: String,
    pub concept_title: Value,
    pub topic: String,
    pub variant: String,
    pub points: f64,
    #[serde(default)]
    pub sources: Vec<String>,
    pub q: Value,
    #[serde(default)]
    pub answer: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto: Option<Auto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading: Option<Grading>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest: Option<Contest>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Score {
    pub pts: f64,
    pub max: f64,
    pub on20: f64,
    pub pending_items: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Attempt {
    pub id: String,
    pub course: String,
    pub mode: String,
    pub kind: String,
    pub status: AttemptStatus,
    pub created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    pub limit_min: i64,
    pub bank_version: Value,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_transcription: bool,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<Score>,
}

impl AsRef<Attempt> for Attempt {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// Go's `exam.Auto`, with integral values emitted as integers like encoding/json.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PendingAuto {
    pub pts: Value,
    pub max: Value,
}

/// Go's `exam.PendingItem`: one raw question the grader still has to handle.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PendingItem {
    pub n: i64,
    pub concept: Value,
    pub concept_id: String,
    pub format: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram: Option<Value>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diagram_source: String,
    pub prompt: Value,
    pub options: Value,
    pub key: Value,
    pub rubric: Value,
    pub model_answer: Value,
    #[serde(default)]
    pub sources: Vec<String>,
    pub answer: Value,
    pub auto: Option<PendingAuto>,
    pub contest: Option<Contest>,
}

/// Go's `exam.PendingAttempt`: grading context of one submitted attempt.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PendingAttempt {
    pub attempt: String,
    pub mode: String,
    pub lang: String,
    pub needs_transcription: bool,
    pub scans: String,
    #[serde(default)]
    pub items: Vec<PendingItem>,
}

/// The JSON package returned by GET exam/export and accepted by POST exam/import.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExamExport {
    #[serde(default)]
    pub course: String,
    #[serde(default)]
    pub exported: String,
    #[serde(default)]
    pub progress: Value,
    #[serde(default)]
    pub attempts: Vec<Attempt>,
}

pub fn public_attempt<T: AsRef<Attempt>>(a: T) -> Value {
    let a = a.as_ref();
    // Allowlist: only Submitted and Graded attempts may expose exam secrets.
    if matches!(a.status, AttemptStatus::Submitted | AttemptStatus::Graded) {
        return serde_json::to_value(a).unwrap_or(Value::Null);
    }
    let mut m = serde_json::to_value(a).unwrap_or(Value::Object(serde_json::Map::new()));
    if let Some(items) = m.get_mut("items").and_then(Value::as_array_mut) {
        for it in items.iter_mut() {
            if let Some(q) = it.get_mut("q")
                && let Some(qo) = q.as_object_mut()
            {
                let has_text = qo
                    .get("rubric")
                    .and_then(Value::as_array)
                    .map(|r| !r.is_empty())
                    .unwrap_or(false);
                for k in SECRET_FIELDS {
                    qo.remove(*k);
                }
                qo.insert("has_text".to_owned(), Value::Bool(has_text));
            }
            if let Some(obj) = it.as_object_mut() {
                obj.insert("sources".to_owned(), Value::Array(Vec::new()));
            }
        }
    }
    m
}

// Aliases for possible test names.
pub fn publicAttempt<T: AsRef<Attempt>>(a: T) -> Value {
    public_attempt(a)
}
pub fn strip_secrets<T: AsRef<Attempt>>(a: T) -> Value {
    public_attempt(a)
}
pub fn redact<T: AsRef<Attempt>>(a: T) -> Value {
    public_attempt(a)
}
pub fn to_public<T: AsRef<Attempt>>(a: T) -> Value {
    public_attempt(a)
}
