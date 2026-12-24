//! Pure exam-bank validation, ported from Go `internal/exam/validate.go`.
//! Findings are returned without the `exam/bank.json: ` prefix added by the caller.

use crate::fsutil::null_default;
use crate::visual::envelope;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod answer_key;
mod check;
mod diagram_ref;
mod oracle;

pub(super) use check::validate;
pub(crate) use diagram_ref::resolve_diagram_source;
pub use oracle::{OracleFailure, OracleReport, verify_bank_oracles};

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

#[cfg(test)]
mod tests;
