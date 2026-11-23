//! Lesson assets, diagram variants and Tier B SVG cache.

use super::{store, support};
use crate::{
    api::{
        ApiError,
        exam_domain::{Attempt, Item, Store, public_attempt},
        jobs::{Job, JobExecutor},
    },
    app::AppState,
    fsutil::{self, FsError},
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Deserialize)]
pub struct AssetQuery {
    #[serde(default)]
    path: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DiagramVariant {
    id: String,
    src: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct VariantsManifest {
    active: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated: Option<String>,
    variants: Vec<DiagramVariant>,
}

impl Default for VariantsManifest {
    fn default() -> Self {
        Self {
            active: "original".into(),
            updated: None,
            variants: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ActiveBody {
    #[serde(alias = "variant")]
    active: String,
}

#[derive(Debug, Deserialize)]
pub struct CacheBody {
    #[serde(default)]
    scope: String,
    #[serde(default)]
    lesson: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    svg: String,
}

#[derive(Debug, Deserialize)]
pub struct RedrawBody {
    #[serde(default)]
    preset: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    lang: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DrillBody {
    lang: String,
    mode: String,
}

fn diagram_job(kind: &str, course: &str, title: String, params: Map<String, Value>) -> Job {
    Job {
        id: String::new(),
        kind: kind.into(),
        course: course.into(),
        params,
        title,
        status: String::new(),
        created: String::new(),
        started: None,
        finished: None,
        provider: String::new(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: None,
        usage_by_provider: None,
        usage_by_model: None,
    }
}

fn lesson_params(lid: &str, name: &str) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("lesson".into(), Value::String(lid.into()));
    params.insert("diagram".into(), Value::String(name.into()));
    params
}

#[derive(Debug, Deserialize)]
struct Fig {
    #[serde(default)]
    engine: String,
    #[serde(default)]
    title: Value,
    #[serde(default)]
    labels: BTreeMap<String, Value>,
    #[serde(default)]
    spec: Value,
}

#[derive(Debug, Deserialize)]
struct FigEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    label: Value,
}

#[derive(Debug, Clone)]
struct DrillEntry {
    id: String,
    label: Value,
}

fn text_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Object(map) => map.values().all(|v| match v {
            Value::String(text) => text.is_empty(),
            Value::Null => true,
            _ => false,
        }),
        _ => false,
    }
}

fn resolve_text(value: &Value, lang: &str, primary: &str) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(map) => map
            .get(lang)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                map.get(primary)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                let mut keys: Vec<_> = map.keys().collect();
                keys.sort();
                keys.into_iter().find_map(|key| {
                    map.get(key)
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                })
            })
            .unwrap_or("")
            .to_owned(),
        _ => String::new(),
    }
}

fn collect_fig_entries(fig: &Fig) -> Vec<DrillEntry> {
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    let mut add = |id: &str, label: Value| {
        let id = id.trim();
        if id.is_empty() || seen.contains(id) {
            return;
        }
        let label = if text_empty(&label) {
            fig.labels.get(id).cloned().unwrap_or(Value::Null)
        } else {
            label
        };
        if !text_empty(&label) {
            seen.insert(id.to_owned());
            entries.push(DrillEntry {
                id: id.into(),
                label,
            });
        }
    };
    for (id, label) in &fig.labels {
        add(id, label.clone());
    }
    let add_list = |key: &str, add: &mut dyn FnMut(&str, Value)| {
        let Some(list) = fig.spec.get(key).and_then(Value::as_array) else {
            return;
        };
        for raw in list {
            let Ok(entry) = serde_json::from_value::<FigEntry>(raw.clone()) else {
                continue;
            };
            let id = if entry.id.is_empty() {
                entry.region.as_str()
            } else {
                entry.id.as_str()
            };
            add(id, entry.label);
        }
    };
    match fig.engine.as_str() {
        "atlas" => {
            add_list("callouts", &mut add);
            add_list("highlights", &mut add);
        }
        "structure" => add_list("items", &mut add),
        "plot" => {
            add_list("curves", &mut add);
            add_list("regions", &mut add);
            add_list("points", &mut add);
        }
        "crop" => add_list("callouts", &mut add),
        "scene" => {
            add_list("elements", &mut add);
            add_list("components", &mut add);
        }
        "geo" => {
            add_list("regions", &mut add);
            add_list("markers", &mut add);
        }
        _ => {}
    }
    entries
}

fn drill_entries(
    dir: &std::path::Path,
    name: &str,
) -> Result<(Vec<DrillEntry>, String, Value), ApiError> {
    let fig_path = fsutil::safe_join(dir, &format!("diagrams/{name}.fig.json"))?;
    if fig_path.is_file() {
        let bytes = fs::read(&fig_path).map_err(FsError::from)?;
        let fig: Fig = serde_json::from_slice(&bytes)
            .map_err(|e| ApiError::BadRequest(format!("parse {name}.fig.json: {e}")))?;
        return Ok((collect_fig_entries(&fig), fig.engine, fig.title));
    }
    let labels_path = fsutil::safe_join(dir, &format!("diagrams/{name}.labels.json"))?;
    if labels_path.is_file() {
        let bytes = fs::read(&labels_path).map_err(FsError::from)?;
        let sidecar: Fig = serde_json::from_slice(&bytes)
            .map_err(|e| ApiError::BadRequest(format!("parse {name}.labels.json: {e}")))?;
        let entries = sidecar
            .labels
            .into_iter()
            .filter(|(_, label)| !text_empty(label))
            .map(|(id, label)| DrillEntry { id, label })
            .collect();
        return Ok((entries, "d2".into(), Value::Null));
    }
    Err(ApiError::BadRequest(format!(
        "diagram {name:?} not found (expected {name}.fig.json or {name}.labels.json)"
    )))
}

/// Go's `math/rand/v2` PCG-DXSM generator, including its 128-bit LCG state.
struct Pcg {
    hi: u64,
    lo: u64,
}

impl Pcg {
    const MUL_HI: u64 = 2_549_297_995_355_413_924;
    const MUL_LO: u64 = 4_865_540_595_714_422_341;
    const INC_HI: u64 = 6_364_136_223_846_793_005;
    const INC_LO: u64 = 1_442_695_040_888_963_407;
    const CHEAP_MUL: u64 = 0xda94_2042_e4dd_58b5;

    fn new(seed: u64) -> Self {
        Self {
            hi: seed,
            lo: seed ^ 0x517c_c1b7_2722_0a95,
        }
    }

    fn next(&mut self) -> (u64, u64) {
        let product = u128::from(self.lo) * u128::from(Self::MUL_LO);
        let mut hi = (product >> 64) as u64;
        let mut lo = product as u64;
        hi = hi
            .wrapping_add(self.hi.wrapping_mul(Self::MUL_LO))
            .wrapping_add(self.lo.wrapping_mul(Self::MUL_HI));
        let (next_lo, carry) = lo.overflowing_add(Self::INC_LO);
        lo = next_lo;
        hi = hi.wrapping_add(Self::INC_HI).wrapping_add(u64::from(carry));
        self.hi = hi;
        self.lo = lo;
        (hi, lo)
    }

    fn u64(&mut self) -> u64 {
        let (mut hi, lo) = self.next();
        hi ^= hi >> 32;
        hi = hi.wrapping_mul(Self::CHEAP_MUL);
        hi ^= hi >> 48;
        hi.wrapping_mul(lo | 1)
    }

    fn uint64n(&mut self, n: u64) -> u64 {
        if n.is_power_of_two() {
            return self.u64() & (n - 1);
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let product = u128::from(self.u64()) * u128::from(n);
            let hi = (product >> 64) as u64;
            let lo = product as u64;
            if lo >= threshold {
                return hi;
            }
        }
    }

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.uint64n((i + 1) as u64) as usize;
            slice.swap(i, j);
        }
    }
}

fn drill_rng(course: &str, lesson: &str, name: &str) -> Pcg {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    for part in [course, lesson, name] {
        for byte in part.bytes() {
            seed = seed.wrapping_mul(31).wrapping_add(u64::from(byte));
        }
    }
    Pcg::new(seed)
}

fn manifest_path(dir: &std::path::Path, name: &str) -> Result<std::path::PathBuf, ApiError> {
    if !fsutil::valid_name(name) {
        return Err(ApiError::BadRequest("invalid diagram name".into()));
    }
    Ok(fsutil::safe_join(
        dir,
        &format!("diagrams/{name}.variants.json"),
    )?)
}

fn stamp_manifest(manifest: &mut VariantsManifest) {
    let now = support::now_utc();
    manifest.updated = Some(now.clone());
    for variant in &mut manifest.variants {
        if variant.created.as_deref().unwrap_or("").is_empty() {
            variant.created = Some(now.clone());
        }
    }
}

fn read_manifest(path: &std::path::Path) -> Result<VariantsManifest, ApiError> {
    let mut manifest: VariantsManifest = support::read_json(path)?.unwrap_or_default();
    if manifest.active.is_empty() {
        manifest.active = "original".into();
    }
    Ok(manifest)
}

pub async fn asset(
    State(state): State<AppState>,
    Path((id, lid)): Path<(String, String)>,
    Query(q): Query<AssetQuery>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = fsutil::safe_join(&dir, &q.path)?;
    if !path.is_file() {
        return Err(ApiError::NotFound("asset not found"));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(support::file_response(
        &name,
        fs::read(path).map_err(FsError::from)?,
    ))
}

pub async fn variants(
    State(state): State<AppState>,
    Path((id, lid, name)): Path<(String, String, String)>,
) -> Result<Json<VariantsManifest>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = manifest_path(&dir, &name)?;
    Ok(Json(read_manifest(&path)?))
}

/// Go's postDiagramRedraw: validate the lesson and name, then queue the job.
pub async fn post_redraw(
    State(state): State<AppState>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Path((id, lid, name)): Path<(String, String, String)>,
    Json(body): Json<RedrawBody>,
) -> Result<Json<Job>, ApiError> {
    support::lesson_dir(&state, &id, &lid)?;
    if !fsutil::valid_name(&name) {
        return Err(ApiError::BadRequest("invalid diagram name".into()));
    }
    let mut params = lesson_params(&lid, &name);
    for (key, value) in [
        ("preset", body.preset.trim()),
        ("note", body.note.trim()),
        ("lang", body.lang.trim()),
    ] {
        params.insert(key.into(), Value::String(value.into()));
    }
    let job = executor.enqueue(diagram_job(
        "diagram.redraw",
        &id,
        format!("Redrawing diagram: {name}"),
        params,
    ));
    tracing::info!(
        job_id = %job.id,
        job_type = %job.kind,
        course = %id,
        diagram = %name,
        "diagram.redraw queued"
    );
    Ok(Json(job))
}

fn drill_items(
    course: &str,
    lid: &str,
    name: &str,
    mode: &str,
    entries: &[DrillEntry],
    engine: &str,
    title: Value,
) -> Result<Vec<Item>, ApiError> {
    let mode = match mode {
        "" | "both" => "both",
        "label_diagram" | "hotspot" => mode,
        _ => {
            return Err(ApiError::BadRequest(format!(
                "invalid drill mode {mode:?} (expected \"both\", \"label_diagram\", or \"hotspot\")"
            )));
        }
    };
    if entries.len() < 2 {
        return Err(ApiError::BadRequest(
            "diagram has fewer than 2 labeled structures to drill".into(),
        ));
    }
    let hotspot_ok = matches!(engine, "atlas" | "structure" | "geo" | "scene" | "d2");
    if mode == "hotspot" && !hotspot_ok {
        return Err(ApiError::BadRequest(format!(
            "diagram engine {engine:?} does not support hotspot drills"
        )));
    }

    let mut rng = drill_rng(course, lid, name);
    let mut picked = entries.to_vec();
    rng.shuffle(&mut picked);
    let diag_src = format!("lesson:{lid}/{name}");
    let concept = format!("drill:{lid}:{name}");
    let concept_title = if text_empty(&title) {
        json!({
            "en": format!("Diagram drill: {name}"),
            "fr": format!("Entraînement schéma : {name}"),
        })
    } else {
        title
    };
    let base = |n: i64, variant: String, points: f64, q: Value| Item {
        n,
        concept: concept.clone(),
        concept_title: concept_title.clone(),
        topic: lid.into(),
        variant,
        points,
        sources: vec![diag_src.clone()],
        q,
        answer: Value::Null,
        auto: None,
        grading: None,
        contest: None,
    };
    let mut items = Vec::new();

    if mode == "both" || mode == "label_diagram" {
        let mask_count = entries.len().min(5);
        let masked = &picked[..mask_count];
        let opt_count = picked.len().min(mask_count + 2);
        let mut opt_entries = picked[..opt_count].to_vec();
        rng.shuffle(&mut opt_entries);
        let options: Vec<_> = opt_entries
            .iter()
            .map(|entry| entry.label.clone())
            .collect();
        let option_index: BTreeMap<&str, usize> = opt_entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.id.as_str(), index))
            .collect();
        let key: Vec<_> = masked
            .iter()
            .map(|entry| option_index.get(entry.id.as_str()).copied().unwrap_or(0) as i64)
            .collect();
        let parts = |lang: &str, sep: &str| {
            masked
                .iter()
                .enumerate()
                .map(|(i, entry)| {
                    format!("{}{sep}{}", i + 1, resolve_text(&entry.label, lang, "en"))
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let variant = format!("drill-{name}-label");
        let q = json!({
            "id": variant,
            "format": "label_diagram",
            "level": 1.0,
            "minutes": 2.0,
            "diagram": {"src": diag_src, "mask": masked.iter().map(|e| &e.id).collect::<Vec<_>>()},
            "prompt": {
                "en": "Match each numbered pin on the diagram with the correct label.",
                "fr": "Associez chaque repère numéroté du schéma à la bonne étiquette.",
            },
            "options": options,
            "key": key,
            "choice_points": mask_count as f64,
            "rubric": Value::Null,
            "model_answer": {"en": parts("en", ": "), "fr": parts("fr", " : ")},
            "explanation": Value::Null,
        });
        items.push(base(items.len() as i64 + 1, variant, mask_count as f64, q));
    }

    if (mode == "both" || mode == "hotspot") && hotspot_ok {
        let targets: Vec<_> = entries.iter().map(|entry| &entry.id).collect();
        for (i, target) in picked.iter().take(3).enumerate() {
            let en = resolve_text(&target.label, "en", "en");
            let fr = resolve_text(&target.label, "fr", "en");
            let variant = format!("drill-{name}-hotspot-{}", i + 1);
            let q = json!({
                "id": variant,
                "format": "hotspot",
                "level": 1.0,
                "minutes": 1.0,
                "diagram": {"src": diag_src, "mask": ["*"]},
                "prompt": {
                    "en": format!("Click the structure: {en}"),
                    "fr": format!("Cliquez sur l'élément : {fr}"),
                },
                "targets": targets,
                "key": target.id,
                "choice_points": 1.0,
                "rubric": Value::Null,
                "model_answer": {"en": en, "fr": fr},
                "explanation": Value::Null,
            });
            items.push(base(items.len() as i64 + 1, variant, 1.0, q));
        }
    }
    Ok(items)
}

/// Go's postDiagramDrill builds a zero-token Attempt locally; it queues no job.
pub async fn post_drill(
    State(state): State<AppState>,
    Path((id, lid, name)): Path<(String, String, String)>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let lesson = support::lesson_dir(&state, &id, &lid)?;
    if !fsutil::valid_name(&name) {
        return Err(ApiError::BadRequest("invalid diagram name".into()));
    }
    let body: DrillBody = if body.trim().is_empty() {
        DrillBody::default()
    } else {
        serde_json::from_str(&body).map_err(|_| ApiError::BadRequest("invalid JSON body".into()))?
    };
    let (entries, engine, title) = drill_entries(&lesson, &name)?;
    let items = drill_items(
        &id,
        &lid,
        &name,
        body.mode.trim().to_ascii_lowercase().as_str(),
        &entries,
        &engine,
        title,
    )?;

    let primary = state
        .library()
        .course(&id)?
        .map(|course| course.primary_language)
        .unwrap_or_else(|| "en".into());
    let lang = if matches!(body.lang.as_str(), "fr" | "en" | "both") {
        body.lang.clone()
    } else {
        primary.clone()
    };
    let now = support::now_utc();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let attempt = Attempt {
        id: format!("att-{nanos}"),
        course: id.clone(),
        mode: "online".into(),
        kind: "lesson".into(),
        status: "in_progress".into(),
        created: now.clone(),
        started: Some(now),
        finished: None,
        limit_min: (items.len() as i64 * 2).max(5),
        bank_version: Value::Null,
        lang,
        needs_transcription: false,
        items,
        score: None,
    };
    let course_dir = support::course_dir(&state, &id)?;
    let store = Store::new(course_dir.join("study").join("exam"), id.clone(), primary);
    store.save_attempt(&attempt).map_err(ApiError::Fs)?;
    tracing::info!(
        attempt_id = %attempt.id,
        course = %id,
        diagram = %name,
        items = attempt.items.len(),
        "diagram drill attempt saved"
    );
    Ok(Json(public_attempt(&attempt)))
}

pub async fn put_active(
    State(state): State<AppState>,
    Path((id, lid, name)): Path<(String, String, String)>,
    Json(body): Json<ActiveBody>,
) -> Result<Json<VariantsManifest>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = manifest_path(&dir, &name)?;
    let active = body.active.trim().to_owned();
    if active.is_empty() {
        return Err(ApiError::BadRequest("active is required".into()));
    }
    let manifest = store::with_lock(&path, || {
        let mut manifest = read_manifest(&path)?;
        let known =
            active == "original" || manifest.variants.iter().any(|variant| variant.id == active);
        if !known {
            return Err(ApiError::BadRequest(format!("unknown variant {active}")));
        }
        manifest.active = active;
        stamp_manifest(&mut manifest);
        store::write_json(&path, &manifest)?;
        Ok(manifest)
    })?;
    Ok(Json(manifest))
}

pub async fn delete_variant(
    State(state): State<AppState>,
    Path((id, lid, name, vid)): Path<(String, String, String, String)>,
) -> Result<Json<VariantsManifest>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = manifest_path(&dir, &name)?;
    if !fsutil::valid_name(&vid) {
        return Err(ApiError::BadRequest("invalid variant name".into()));
    }
    if vid == "original" {
        return Err(ApiError::BadRequest(
            "cannot delete original diagram".into(),
        ));
    }
    let manifest = store::with_lock(&path, || {
        let mut manifest = read_manifest(&path)?;
        let Some(index) = manifest.variants.iter().position(|v| v.id == vid) else {
            return Err(ApiError::NotFound("variant not found"));
        };
        let removed = manifest.variants.remove(index);
        if manifest.active == vid {
            manifest.active = "original".into();
        }
        if fsutil::valid_name(&removed.src) {
            for ext in [
                ".d2",
                ".fig.json",
                ".svg",
                ".puml",
                ".crop.png",
                ".labels.json",
            ] {
                let file = format!("diagrams/{}{ext}", removed.src);
                if let Ok(file) = fsutil::safe_join(&dir, &file) {
                    let _ = fs::remove_file(file);
                }
            }
        }
        stamp_manifest(&mut manifest);
        store::write_json(&path, &manifest)?;
        Ok(manifest)
    })?;
    Ok(Json(manifest))
}

fn unsafe_svg(svg: &str) -> bool {
    if svg.len() > 2 * 1024 * 1024 || svg.is_empty() {
        return true;
    }
    let trimmed = svg.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("<svg") || lower.starts_with("<?xml"))
        || !lower.contains("</svg>")
        || lower.contains("<script")
        || lower.contains("javascript:")
    {
        return true;
    }
    // Equivalent of Go's \bon[a-z]+\s*= without pulling in a regex crate.
    // RE2's \b is an ASCII word boundary: the preceding byte must not be a
    // letter, digit or underscore, so `<svg/onload=` and `x="1"onclick=` match.
    let bytes = lower.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i] != b'o' || bytes[i + 1] != b'n' {
            continue;
        }
        if i > 0 {
            let prev = bytes[i - 1];
            if prev.is_ascii_alphanumeric() || prev == b'_' {
                continue;
            }
        }
        let mut j = i + 2;
        while j < bytes.len() && bytes[j].is_ascii_lowercase() {
            j += 1;
        }
        if j == i + 2 {
            continue;
        }
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if bytes.get(j) == Some(&b'=') {
            return true;
        }
    }
    false
}

fn stamp_svg(svg: &str, now: &str) -> String {
    let mut stamped = svg.to_owned();
    while let Some(start) = stamped.find("<!-- carrel:generated=")
        && let Some(end) = stamped[start..].find("-->")
    {
        stamped.replace_range(start..=start + end + 2, "");
    }
    if let Some(pos) = stamped.find("</svg>") {
        stamped.insert_str(pos, &format!("<!-- carrel:generated={now} -->\n"));
    }
    stamped
}

pub async fn put_cache(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<CacheBody>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    if !fsutil::valid_name(&body.name) {
        return Err(ApiError::BadRequest("invalid diagram name".into()));
    }
    let target_dir = match body.scope.as_str() {
        "lesson" => {
            let lesson = support::lesson_dir(&state, &id, &body.lesson)?;
            fsutil::safe_join(&lesson, "diagrams")?
        }
        "exam" => fsutil::safe_join(&course, "study/exam/diagrams")?,
        _ => return Err(ApiError::BadRequest("scope must be lesson or exam".into())),
    };
    let spec = fsutil::safe_join(&target_dir, &format!("{}.fig.json", body.name))?;
    if !spec.is_file() {
        return Err(ApiError::NotFound("diagram spec not found"));
    }
    if unsafe_svg(&body.svg) {
        return Err(ApiError::BadRequest("unsafe or invalid svg".into()));
    }
    let svg_path = fsutil::safe_join(&target_dir, &format!("{}.svg", body.name))?;
    let svg = stamp_svg(&body.svg, &support::now_utc());
    store::with_lock(&svg_path, || store::write_bytes(&svg_path, svg.as_bytes()))?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::Pcg;

    #[test]
    fn pcg_matches_go_dxsm_test_vector() {
        let mut rng = Pcg { hi: 1, lo: 2 };
        assert_eq!(rng.u64(), 0xc4f5_a586_56ee_f510);
    }
}
