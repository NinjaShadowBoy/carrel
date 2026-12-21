//! Core types for multi-file interview coding and debugging scenarios.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use thiserror::Error;

/// Default maximum total size (10 MiB) enforced when loading a scenario tree.
pub const MAX_SCENARIO_BYTES: u64 = 10 * 1024 * 1024;

/// Directories rejected anywhere inside a scenario tree.
pub const FORBIDDEN_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv"];

/// Relative path prefixes that learner or oracle patches may never modify.
pub const DEFAULT_PROTECTED_PREFIXES: &[&str] = &["public_tests", "hidden_tests", "private"];

/// Bilingual text accepting either a single string or a language map (e.g. `{"en": "...", "fr": "..."}`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Biling {
    Str(String),
    Map(BTreeMap<String, String>),
}

impl Default for Biling {
    fn default() -> Self {
        Self::Str(String::new())
    }
}

impl Biling {
    pub fn en_fr(en: impl Into<String>, fr: impl Into<String>) -> Self {
        let mut map = BTreeMap::new();
        map.insert("en".to_owned(), en.into());
        map.insert("fr".to_owned(), fr.into());
        Self::Map(map)
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Str(s) => s.trim().is_empty(),
            Self::Map(m) => m.values().all(|v| v.trim().is_empty()),
        }
    }

    pub fn get(&self, lang: &str) -> Option<&str> {
        match self {
            Self::Str(s) => (!s.is_empty()).then_some(s.as_str()),
            Self::Map(m) => m.get(lang).map(String::as_str).filter(|s| !s.is_empty()),
        }
    }

    pub fn resolve(&self, lang: &str, primary: &str) -> &str {
        match self {
            Self::Str(s) => s.as_str(),
            Self::Map(m) => m
                .get(lang)
                .map(String::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| m.get(primary).map(String::as_str).filter(|s| !s.is_empty()))
                .or_else(|| m.values().map(String::as_str).find(|s| !s.is_empty()))
                .unwrap_or(""),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioMode {
    #[default]
    Debug,
    Feature,
    Refactor,
}

impl ScenarioMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Feature => "feature",
            Self::Refactor => "refactor",
        }
    }
}

impl fmt::Display for ScenarioMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreviewSpec {
    #[serde(default)]
    pub command: Vec<String>,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_url_path: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StageSpec {
    pub id: String,
    #[serde(default)]
    pub title: Biling,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<Biling>,
    #[serde(default)]
    pub required_tests: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<Biling>,
}

/// Public scenario manifest stored at `scenarios/<id>/scenario.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScenarioMeta {
    pub id: String,
    #[serde(default)]
    pub title: Biling,
    pub preset: String,
    #[serde(default)]
    pub mode: ScenarioMode,
    #[serde(default)]
    pub time_limit_min: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<PreviewSpec>,
    #[serde(default)]
    pub stages: Vec<StageSpec>,
    #[serde(default)]
    pub difficulty: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dep_volume_path: Option<String>,
    #[serde(default)]
    pub allow_network_for_setup: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RubricCriterion {
    pub id: String,
    #[serde(default)]
    pub description: Biling,
    #[serde(default)]
    pub points: f64,
}

/// Private grading configuration stored at `scenarios/<id>/private/grading.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct GradingSpec {
    #[serde(default)]
    pub fail_to_pass: Vec<String>,
    #[serde(default)]
    pub pass_to_pass: Vec<String>,
    #[serde(default)]
    pub weights: BTreeMap<String, f64>,
    #[serde(default)]
    pub regression_penalty: f64,
    #[serde(default)]
    pub rubric: Vec<RubricCriterion>,
}

/// Learner-facing view that structurally cannot hold any `private/` data.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScenarioPublicView {
    pub meta: ScenarioMeta,
    pub tickets: BTreeMap<String, String>,
    pub repo_files: Vec<String>,
    pub public_test_files: Vec<String>,
    pub attachments: Vec<String>,
}

/// Full scenario including private grading specification and oracle patch (grader/author only).
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedScenario {
    pub public: ScenarioPublicView,
    pub grading: GradingSpec,
    pub oracle_patch: Option<String>,
    pub hidden_test_files: Vec<String>,
    pub root_dir: PathBuf,
}

/// Lightweight listing entry read strictly from `scenario.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScenarioSummary {
    pub id: String,
    pub title: Biling,
    pub preset: String,
    pub mode: ScenarioMode,
    pub time_limit_min: u32,
    pub difficulty: String,
    pub tags: Vec<String>,
    pub has_preview: bool,
    pub stage_count: usize,
}

impl From<&ScenarioMeta> for ScenarioSummary {
    fn from(meta: &ScenarioMeta) -> Self {
        Self {
            id: meta.id.clone(),
            title: meta.title.clone(),
            preset: meta.preset.clone(),
            mode: meta.mode,
            time_limit_min: meta.time_limit_min,
            difficulty: meta.difficulty.clone(),
            tags: meta.tags.clone(),
            has_preview: meta.preview.is_some(),
            stage_count: meta.stages.len(),
        }
    }
}

#[derive(Debug, Error)]
pub enum ScenarioError {
    #[error("invalid scenario id '{0}'")]
    InvalidId(String),
    #[error("scenario not found: {0}")]
    NotFound(String),
    #[error("unsafe path in scenario: {0}")]
    UnsafePath(String),
    #[error("symlinks are forbidden in scenarios: {0}")]
    SymlinkForbidden(String),
    #[error("forbidden directory '{dir}' found at '{path}'")]
    ForbiddenDirectory { path: String, dir: String },
    #[error("scenario size ({total} bytes) exceeds {limit}-byte limit")]
    SizeLimitExceeded { total: u64, limit: u64 },
    #[error("invalid scenario manifest: {0}")]
    InvalidMeta(String),
    #[error("invalid grading spec: {0}")]
    InvalidGrading(String),
    #[error("invalid patch: {0}")]
    InvalidPatch(String),
    #[error("patch attempts to modify protected path '{0}'")]
    ProtectedPath(String),
    #[error("failed to apply patch: {0}")]
    PatchApplyFailed(String),
    #[error("scenario runner failed: {0}")]
    Runner(String),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("JSON error in {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error(transparent)]
    Fs(#[from] crate::fsutil::FsError),
}
