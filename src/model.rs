//! JSON shapes returned by the read-only API (mirrors Go `internal/model`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const TIER_FAST: &str = "fast";
const TIER_BALANCED: &str = "balanced";
const TIER_DEEP: &str = "deep";
/// Tier order shown in the UI (Go `Tiers`); model triples follow this order.
const TIERS: [&str; 3] = [TIER_FAST, TIER_BALANCED, TIER_DEEP];

/// Provider and its three tier models, in Go's `FallbackOrder`: one table
/// feeds both `tier_models` and `default_fallbacks` so they cannot drift.
const PROVIDER_MODELS: [(&str, [&str; 3]); 9] = [
    ("claude", ["haiku", "sonnet", "opus"]),
    ("codex", ["", "", ""]),
    (
        "antigravity",
        [
            "gemini-3.8-flash-low",
            "gemini-3.8-flash-high",
            "claude-opus-4-6-thinking",
        ],
    ),
    ("cursor", ["", "", ""]),
    ("copilot", ["", "", ""]),
    ("kiro", ["", "", ""]),
    ("cline", ["", "", ""]),
    (
        "kilo",
        [
            "kilo/kilo-auto/free",
            "kilo/kilo-auto/free",
            "kilo/kilo-auto/free",
        ],
    ),
    (
        "opencode",
        [
            "opencode/deepseek-v4.1-flash-free",
            "opencode/glm-5.3-flash-free",
            "opencode/minimax-m3.1-flash-free",
        ],
    ),
];

/// Default tier of each agent job type (Go `DefaultTiers`).
const JOB_TIERS: [(&str, &str); 12] = [
    ("course.plan", TIER_DEEP),
    ("lesson.create", TIER_DEEP),
    ("lesson.translate", TIER_FAST),
    ("thread.answer", TIER_FAST),
    ("bank.build", TIER_BALANCED),
    ("bank.extend", TIER_BALANCED),
    ("exam.grade", TIER_FAST),
    ("reference.create", TIER_BALANCED),
    ("resources.find", TIER_BALANCED),
    ("materials.digest", TIER_FAST),
    ("materials.classify", TIER_FAST),
    ("diagram.redraw", TIER_BALANCED),
];

/// Codex reasoning effort per tier (Go `CodexEffort`).
const CODEX_EFFORT: [&str; 3] = ["low", "medium", "high"];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct LibraryRef {
    pub path: String,
    pub name: String,
}

/// One entry in a tier's ordered provider/model fallback chain (Go `FallbackStep`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FallbackStep {
    pub provider: String,
    pub model: String,
}

/// Built-in routing defaults exposed to the UI (Go `RoutingInfo`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RoutingInfo {
    pub tiers: Vec<String>,
    pub job_tiers: BTreeMap<String, String>,
    pub tier_models: BTreeMap<String, BTreeMap<String, String>>,
    pub codex_effort: BTreeMap<String, String>,
    pub default_fallbacks: BTreeMap<String, Vec<FallbackStep>>,
}

impl RoutingInfo {
    pub fn defaults() -> Self {
        let mut tier_models: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for (provider, models) in PROVIDER_MODELS {
            tier_models.insert(
                (*provider).to_owned(),
                TIERS
                    .iter()
                    .zip(models)
                    .map(|(tier, model)| ((*tier).to_owned(), (*model).to_owned()))
                    .collect(),
            );
        }
        let default_fallbacks = TIERS
            .iter()
            .enumerate()
            .map(|(index, tier)| {
                (
                    (*tier).to_owned(),
                    PROVIDER_MODELS
                        .iter()
                        .map(|(provider, models)| FallbackStep {
                            provider: (*provider).to_owned(),
                            model: models[index].to_owned(),
                        })
                        .collect(),
                )
            })
            .collect();
        Self {
            tiers: TIERS.iter().map(|tier| (*tier).to_owned()).collect(),
            job_tiers: JOB_TIERS
                .iter()
                .map(|(job, tier)| ((*job).to_owned(), (*tier).to_owned()))
                .collect(),
            tier_models,
            codex_effort: TIERS
                .iter()
                .zip(CODEX_EFFORT)
                .map(|(tier, effort)| ((*tier).to_owned(), (*effort).to_owned()))
                .collect(),
            default_fallbacks,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AppInfo {
    pub version: String,
    pub library: Option<LibraryRef>,
    pub recent_libraries: Vec<String>,
    pub settings: Value,
    pub providers: Value,
    pub plantuml: Value,
    pub routing: RoutingInfo,
}

/// Public paired-device view (Go `remote.Public`): no secret hash.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PublicDevice {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub created: String,
    pub last_seen: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learner: Option<String>,
}

/// `GET /api/app` from a paired device: `AppInfo` plus caller fields (Go `appInfo`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DeviceAppInfo {
    #[serde(flatten)]
    pub info: AppInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<PublicDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guest_ai_left: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Course {
    pub id: String,
    pub title: String,
    pub short: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub languages: Vec<String>,
    pub primary_language: String,
    pub mode: String,
    pub materials: Vec<String>,
    pub restricted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exam_date: Option<String>,
    pub created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CourseStats {
    pub lessons_planned: i64,
    pub lessons_ready: i64,
    pub lessons_done: i64,
    pub concepts: i64,
    pub due: i64,
    pub mastery: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_score: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NextLesson {
    pub id: String,
    pub title: Value,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DailyTarget {
    pub days_left: i64,
    pub lessons_left: i64,
    pub lessons_today: i64,
    pub due_today: i64,
    pub reviews_today: i64,
    pub minutes_today: i64,
    pub exam_date: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct CourseCard {
    #[serde(flatten)]
    pub course: Course,
    pub stats: CourseStats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_lesson: Option<NextLesson>,
    pub running_jobs: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_target: Option<DailyTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_materials: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Syllabus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    pub modules: Vec<Module>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Module {
    pub id: String,
    pub title: Value,
    pub lessons: Vec<SyllabusLesson>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SyllabusLesson {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    pub title: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
    pub concepts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Value>,
    pub status: String,
    pub langs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WeakConcept {
    pub id: String,
    pub title: Value,
    pub r#box: i64,
    pub lapses: i64,
    pub confident_error: bool,
    pub lessons: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct CourseDetail {
    #[serde(flatten)]
    pub card: CourseCard,
    pub mission: String,
    pub syllabus: Syllabus,
    pub weak_concepts: Vec<WeakConcept>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LessonDetail {
    pub meta: Value,
    pub status: String,
    pub content: Value,
    pub threads: Vec<Value>,
    pub progress: Value,
    pub concepts: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tutor: Option<TutorSession>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<String>>,
}

/// Machine-local agent conversation for a lesson (Go `model.TutorSession`).
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct TutorSession {
    pub provider: String,
    pub id: String,
    /// Lesson files the session read; a rewrite starts a new session.
    pub stamp: String,
    pub turns: i64,
    pub started: String,
    pub updated: String,
}

/// GET /api/courses/{id}/offline: what a phone saves to read offline.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct OfflineManifest {
    pub langs: Vec<String>,
    pub lessons: Vec<OfflineLesson>,
    pub references: Vec<RefSheet>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct OfflineLesson {
    pub id: String,
    /// Paths relative to the lesson folder, with "/" separators.
    pub assets: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct RefSheet {
    pub slug: String,
    pub title: String,
    pub langs: Vec<String>,
}

/// carrel-package.json, the manifest at the root of a `.carrel` zip.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PackageManifest {
    pub format: i64,
    pub kind: String,
    pub carrel_version: String,
    pub created: String,
    pub course: PackageCourseInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson: Option<String>,
    pub files: Vec<PackageFile>,
    pub pdfs: Vec<PackagePdf>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PackageCourseInfo {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    pub languages: Vec<String>,
    pub primary_language: String,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PackageFile {
    pub path: String,
    pub sha256: String,
    pub size: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PackagePdf {
    pub path: String,
    pub sha256: String,
    pub pages: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Inspected {
    pub manifest: PackageManifest,
    pub targets: Vec<ImportTarget>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ImportTarget {
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub possible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ImportResult {
    pub course: String,
    pub kind: String,
    pub created: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renamed_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_added: Option<bool>,
    pub added: Added,
    pub missing_pdfs: Vec<PackagePdf>,
    pub found_pdfs: Vec<FoundPdf>,
    pub validation: Validation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marked: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Added {
    pub terms: i64,
    pub concepts: i64,
    pub topics: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FoundPdf {
    pub path: String,
    pub sha256: String,
    pub found_at: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Validation {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PendingPackage {
    pub path: String,
    pub name: String,
    pub size: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carrel_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// JSON body of POST /api/imports/pending/import.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PendingImportRequest {
    pub path: String,
    pub target: Option<String>,
    pub name: Option<String>,
    pub overwrite: bool,
}
