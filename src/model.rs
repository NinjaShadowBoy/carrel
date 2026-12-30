//! JSON shapes returned by the read-only API (mirrors Go `internal/model`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub const TIER_FAST: &str = "fast";
pub const TIER_BALANCED: &str = "balanced";
pub const TIER_DEEP: &str = "deep";
/// Tier order shown in the UI (Go `Tiers`); model triples follow this order.
pub const TIERS: [&str; 3] = [TIER_FAST, TIER_BALANCED, TIER_DEEP];

/// Canonical provider order shown in config validation and provider detection.
pub const PROVIDER_IDS: &[&str] = &[
    "claude",
    "codex",
    "antigravity",
    "copilot",
    "cursor",
    "kiro",
    "cline",
    "opencode",
    "kilo",
    "qwen",
    "aider",
    "goose",
    "crush",
    "amp",
    "deepseek",
    "hermes",
    "pi",
    "grok",
    "http",
];

pub fn valid_provider(id: &str) -> bool {
    PROVIDER_IDS.contains(&id)
}

/// Providers whose CLI adapter accepts a resume flag and whose stream parser
/// round-trips a session id (`api::chat::supports_cli_resume`).
pub const RESUMABLE_CLI_PROVIDERS: &[&str] = &[
    "claude",
    "codex",
    "antigravity",
    "copilot",
    "cursor",
    "cline",
    "opencode",
    "kilo",
    "qwen",
    "grok",
];

/// Jobs that may run as single-shot `no_tools` calls on the direct HTTP provider.
pub fn is_http_single_shot_job(kind: &str) -> bool {
    matches!(
        kind,
        "materials.classify" | "thread.answer" | "text.polish" | "icon.generate" | "exam.grade"
    )
}

/// Fast/low-risk jobs eligible for automatic HTTP routing when configured.
/// `exam.grade` keeps a quality floor and only routes to HTTP when explicitly selected.
pub fn is_http_auto_job(kind: &str) -> bool {
    matches!(kind, "materials.classify" | "thread.answer" | "text.polish")
}

/// True when the user explicitly selected `"http"` in routing settings for `kind`/`tier`.
pub fn http_explicitly_routed(settings: &Value, kind: &str, tier: &str) -> bool {
    let primary = settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("");
    let tier_provider = settings
        .get("tier_providers")
        .and_then(Value::as_object)
        .and_then(|m| m.get(tier))
        .and_then(Value::as_str)
        .unwrap_or("");
    let job_provider = settings
        .get("job_providers")
        .and_then(Value::as_object)
        .and_then(|m| m.get(kind))
        .and_then(Value::as_str)
        .unwrap_or("");
    if job_provider == "http" || tier_provider == "http" || primary == "http" {
        return true;
    }
    settings
        .get("fallbacks")
        .and_then(Value::as_object)
        .and_then(|m| m.get(tier))
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|v| v.get("provider").and_then(Value::as_str) == Some("http"))
        })
}

/// Enforce the risk-split rule: agentic jobs stay on CLIs, `exam.grade` requires
/// explicit user routing, and fast single-shot jobs can use `"http"` automatically.
pub fn http_allowed_for_job(settings: &Value, kind: &str, tier: &str) -> bool {
    if is_http_auto_job(kind) {
        true
    } else if is_http_single_shot_job(kind) {
        http_explicitly_routed(settings, kind, tier)
    } else {
        false
    }
}

/// Provider and its three tier models, in Go's `FallbackOrder`: one table
/// feeds both `tier_models` and `default_fallbacks` so they cannot drift.
pub const PROVIDER_MODELS: [(&str, [&str; 3]); 18] = [
    ("claude", ["haiku", "sonnet", "opus"]),
    ("codex", ["", "", ""]),
    ("antigravity", ["", "", ""]),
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
            "opencode/big-pickle",
            "opencode/subq-savant-1.4-free",
        ],
    ),
    ("qwen", ["", "", ""]),
    ("aider", ["", "", ""]),
    ("goose", ["", "", ""]),
    ("crush", ["", "", ""]),
    ("amp", ["", "", ""]),
    ("deepseek", ["", "", ""]),
    ("hermes", ["", "", ""]),
    ("pi", ["", "", ""]),
    ("grok", ["", "", ""]),
];

/// Default tier of each agent job type (Go `DefaultTiers`).
pub const JOB_TIERS: [(&str, &str); 12] = [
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

pub const JOB_TYPES: &[&str] = &[
    "course.plan",
    "lesson.create",
    "lesson.translate",
    "thread.answer",
    "diagram.redraw",
    "bank.build",
    "bank.extend",
    "exam.grade",
    "reference.create",
    "resources.find",
    "materials.digest",
    "materials.classify",
];

pub const AGENT_JOB_TYPES: &[&str] = JOB_TYPES;

/// Borrowed course primary language tag, distinct from [`JobKind`] so callers
/// cannot accidentally swap language and job kind arguments at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PrimaryLang<'a>(pub &'a str);

impl<'a> PrimaryLang<'a> {
    pub const fn as_str(self) -> &'a str {
        self.0
    }
}

/// Typed agent job kind preserving exact wire strings (`"lesson.create"`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobKind {
    #[serde(rename = "course.plan")]
    CoursePlan,
    #[serde(rename = "lesson.create")]
    LessonCreate,
    #[serde(rename = "lesson.translate")]
    LessonTranslate,
    #[serde(rename = "thread.answer")]
    ThreadAnswer,
    #[serde(rename = "diagram.redraw")]
    DiagramRedraw,
    #[serde(rename = "bank.build")]
    BankBuild,
    #[serde(rename = "bank.extend")]
    BankExtend,
    #[serde(rename = "exam.grade")]
    ExamGrade,
    #[serde(rename = "reference.create")]
    ReferenceCreate,
    #[serde(rename = "resources.find")]
    ResourcesFind,
    #[serde(rename = "materials.digest")]
    MaterialsDigest,
    #[serde(rename = "materials.classify")]
    MaterialsClassify,
}

impl JobKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CoursePlan => "course.plan",
            Self::LessonCreate => "lesson.create",
            Self::LessonTranslate => "lesson.translate",
            Self::ThreadAnswer => "thread.answer",
            Self::DiagramRedraw => "diagram.redraw",
            Self::BankBuild => "bank.build",
            Self::BankExtend => "bank.extend",
            Self::ExamGrade => "exam.grade",
            Self::ReferenceCreate => "reference.create",
            Self::ResourcesFind => "resources.find",
            Self::MaterialsDigest => "materials.digest",
            Self::MaterialsClassify => "materials.classify",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "course.plan" => Some(Self::CoursePlan),
            "lesson.create" => Some(Self::LessonCreate),
            "lesson.translate" => Some(Self::LessonTranslate),
            "thread.answer" => Some(Self::ThreadAnswer),
            "diagram.redraw" => Some(Self::DiagramRedraw),
            "bank.build" => Some(Self::BankBuild),
            "bank.extend" => Some(Self::BankExtend),
            "exam.grade" => Some(Self::ExamGrade),
            "reference.create" => Some(Self::ReferenceCreate),
            "resources.find" => Some(Self::ResourcesFind),
            "materials.digest" => Some(Self::MaterialsDigest),
            "materials.classify" => Some(Self::MaterialsClassify),
            _ => None,
        }
    }
}

impl std::fmt::Display for JobKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for JobKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| format!("unknown job kind: {s}"))
    }
}

/// Codex reasoning effort per tier (Go `CodexEffort`).
pub const CODEX_EFFORT: [&str; 3] = ["low", "medium", "high"];

pub fn default_tier_for(kind: &str) -> &'static str {
    JOB_TIERS
        .iter()
        .find(|(job, _)| *job == kind)
        .map(|(_, tier)| *tier)
        .unwrap_or(TIER_BALANCED)
}

pub fn default_model_for(provider: &str, tier: &str) -> &'static str {
    let Some(tier_idx) = TIERS.iter().position(|t| *t == tier) else {
        return "";
    };
    PROVIDER_MODELS
        .iter()
        .find(|(id, _)| *id == provider)
        .map(|(_, models)| models[tier_idx])
        .unwrap_or("")
}

pub fn codex_effort_for(tier: &str) -> &'static str {
    TIERS
        .iter()
        .position(|t| *t == tier)
        .map(|idx| CODEX_EFFORT[idx])
        .unwrap_or("medium")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunStep {
    pub provider: String,
    pub model: String,
    pub effort: String,
}

fn valid_tier(tier: &str) -> bool {
    matches!(tier, TIER_FAST | TIER_BALANCED | TIER_DEEP)
}

pub fn tier_route_from_settings(settings: &Value, provider: &str, tier: &str) -> (String, String) {
    let mut model = default_model_for(provider, tier).to_owned();
    if let Some(custom) = settings
        .get("tier_models")
        .and_then(Value::as_object)
        .and_then(|map| map.get(provider))
        .and_then(Value::as_object)
        .and_then(|tiers| tiers.get(tier))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        model = custom.to_owned();
    }
    let effort = if provider == "codex" {
        codex_effort_for(tier).to_owned()
    } else {
        String::new()
    };
    (model, effort)
}

/// Port of Go's `Settings.Chain`: ordered fallback steps after `first`.
pub fn fallback_chain(settings: &Value, first: RunStep, tier: &str) -> Vec<RunStep> {
    let mut out = vec![first.clone()];
    let single_model = settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let no_fallbacks = settings
        .get("no_fallbacks")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !single_model.is_empty() || no_fallbacks || !valid_tier(tier) {
        return out;
    }
    let mut seen = std::collections::HashSet::new();
    seen.insert(format!("{}|{}", first.provider, first.model));

    let custom_steps: Vec<FallbackStep> = settings
        .get("fallbacks")
        .and_then(Value::as_object)
        .and_then(|m| m.get(tier))
        .and_then(|v| serde_json::from_value::<Vec<FallbackStep>>(v.clone()).ok())
        .unwrap_or_default();
    let auto = custom_steps.is_empty();
    let steps = if auto {
        let tier_idx = TIERS.iter().position(|t| *t == tier).unwrap_or(1);
        PROVIDER_MODELS
            .iter()
            .map(|(provider, models)| FallbackStep {
                provider: (*provider).to_owned(),
                model: models[tier_idx].to_owned(),
            })
            .collect()
    } else {
        custom_steps
    };

    for step in steps {
        if !valid_provider(&step.provider) {
            continue;
        }
        let (mut model, effort) = tier_route_from_settings(settings, &step.provider, tier);
        if !step.model.is_empty() && !auto {
            model = step.model;
        }
        let key = format!("{}|{model}", step.provider);
        if !seen.insert(key) {
            continue;
        }
        out.push(RunStep {
            provider: step.provider,
            model,
            effort,
        });
    }
    out
}

/// Fallback chain filtered by risk-split policy for `kind` (keeping agentic
/// file-editing jobs on CLI providers and enforcing the `exam.grade` quality floor).
pub fn fallback_chain_for_job(
    settings: &Value,
    first: RunStep,
    tier: &str,
    kind: &str,
) -> Vec<RunStep> {
    let allow_http = http_allowed_for_job(settings, kind, tier);
    let mut chain = fallback_chain(settings, first, tier);
    if !allow_http {
        chain.retain(|step| step.provider != "http");
        if chain.is_empty() {
            let (model, effort) = tier_route_from_settings(settings, "claude", tier);
            chain.push(RunStep {
                provider: "claude".to_owned(),
                model,
                effort,
            });
        }
    }
    chain
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_status: Option<String>,
    pub recent_libraries: Vec<String>,
    pub settings: Value,
    pub providers: Value,
    pub plantuml: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Value>,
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
}

/// `GET /api/app` from a paired device: `AppInfo` plus caller device info.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DeviceAppInfo {
    #[serde(flatten)]
    pub info: AppInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<PublicDevice>,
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
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub languages: Vec<String>,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub primary_language: String,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub mode: String,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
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
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub modules: Vec<Module>,
}

impl Syllabus {
    pub fn concept_lessons_map(&self) -> HashMap<String, Vec<String>> {
        let mut lessons: HashMap<String, Vec<String>> = HashMap::new();
        for module in &self.modules {
            for lesson in &module.lessons {
                for concept in &lesson.concepts {
                    lessons
                        .entry(concept.clone())
                        .or_default()
                        .push(lesson.id.clone());
                }
            }
        }
        lessons
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Module {
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub id: String,
    pub title: Value,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub lessons: Vec<SyllabusLesson>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SyllabusLesson {
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    pub title: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub concepts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Value>,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
    pub status: String,
    #[serde(deserialize_with = "crate::fsutil::null_default")]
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

/// Token/cost counters reported by a provider run. Wire type shared by the
/// job store, the API, and the analytics bridge.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct JobUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_output: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turns: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm_trips: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_estimated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagrams_rendered: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagrams_redrawn: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lessons_in_syllabus: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jobs: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn provider_models_cover_every_cli_provider_exactly_once() {
        let cli_ids: Vec<&str> = PROVIDER_IDS
            .iter()
            .copied()
            .filter(|id| *id != "http")
            .collect();
        let model_ids: Vec<&str> = PROVIDER_MODELS.iter().map(|(id, _)| *id).collect();
        let unique: HashSet<&str> = model_ids.iter().copied().collect();
        assert_eq!(
            unique.len(),
            model_ids.len(),
            "duplicate provider in PROVIDER_MODELS"
        );
        for id in &cli_ids {
            assert!(unique.contains(id), "PROVIDER_MODELS is missing {id}");
        }
        for id in &unique {
            assert!(cli_ids.contains(id), "PROVIDER_MODELS has unknown CLI {id}");
        }
    }

    #[test]
    fn provider_ids_are_unique_and_include_http() {
        let unique: HashSet<&str> = PROVIDER_IDS.iter().copied().collect();
        assert_eq!(unique.len(), PROVIDER_IDS.len());
        assert!(PROVIDER_IDS.contains(&"http"));
    }

    #[test]
    fn job_kind_strings_round_trip() {
        let kinds = [
            JobKind::CoursePlan,
            JobKind::LessonCreate,
            JobKind::LessonTranslate,
            JobKind::ThreadAnswer,
            JobKind::DiagramRedraw,
            JobKind::BankBuild,
            JobKind::BankExtend,
            JobKind::ExamGrade,
            JobKind::ReferenceCreate,
            JobKind::ResourcesFind,
            JobKind::MaterialsDigest,
            JobKind::MaterialsClassify,
        ];
        for kind in kinds {
            assert_eq!(JobKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(JobKind::parse("not.a.job"), None);
        for (kind, _) in JOB_TIERS {
            assert!(
                JobKind::parse(kind).is_some(),
                "JOB_TIERS has unknown {kind}"
            );
        }
    }
}
