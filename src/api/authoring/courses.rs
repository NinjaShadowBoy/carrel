//! Course authoring: candidate folders, creation and metadata updates.

use crate::{
    api::{ApiError, course_cards, event_hub::EventHub, jobs, jobs::JobStore},
    app::AppState,
    fsutil::{self, FsError},
    library::validate::valid_color,
    materials,
    model::{Course, CourseDetail, Syllabus},
};
use axum::{
    Json,
    extract::{Extension, Path, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, fs, path::Path as StdPath, sync::Arc};

const PALETTE: &[&str] = &[
    "#2e6bd6", "#1f7a8c", "#2f7d4f", "#6b7a1f", "#b7791f", "#c0562b", "#b3365b", "#8a3f9e",
    "#5b4fc4", "#7a5a3a", "#3f5f7f", "#5c6670",
];

#[derive(Debug, Serialize)]
pub struct Candidate {
    folder: String,
    has_files: bool,
    restricted: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Mission {
    why: String,
    goal: String,
    constraints: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NewCourse {
    folder: String,
    title: String,
    short: String,
    color: String,
    icon: String,
    languages: Vec<String>,
    primary_language: String,
    mode: String,
    materials: Vec<String>,
    level: String,
    exam_date: String,
    mission: Mission,
    plan_now: bool,
}

fn restricted_names(root: &StdPath) -> Result<HashSet<String>, ApiError> {
    let path = fsutil::safe_join(root, "carrel.json")?;
    let doc: Value = fsutil::read_json(&path)?.unwrap_or(Value::Null);
    Ok(doc
        .get("restricted_folders")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default())
}

fn slug(name: &str) -> bool {
    !name.is_empty()
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Lucide name, Simple Icons slug or a small inline SVG, as in Go's ValidIcon.
fn valid_icon(name: &str) -> bool {
    if let Some(svg) = name.strip_prefix("svg:") {
        let lower = svg.to_ascii_lowercase();
        return svg.starts_with("<svg")
            && svg.ends_with("</svg>")
            && svg.len() <= 8192
            && ![
                "<script",
                "<text",
                "<image",
                "<style",
                "<foreignobject",
                "onload=",
                "onclick=",
            ]
            .iter()
            .any(|bad| lower.contains(bad));
    }
    if let Some(simple) = name.strip_prefix("si:") {
        return simple.len() <= 60 && slug(simple);
    }
    name.len() <= 60 && slug(name)
}

fn free_color(state: &AppState) -> Result<String, ApiError> {
    let library = state.library();
    let mut used: HashSet<String> = HashSet::new();
    for id in library.courses()? {
        if let Some(course) = library.course(&id.id)? {
            used.insert(course.color.to_ascii_lowercase());
        }
    }
    Ok(PALETTE
        .iter()
        .find(|color| !used.contains(&color.to_ascii_lowercase()))
        .or_else(|| PALETTE.first())
        .map(|color| (*color).to_owned())
        .unwrap_or_default())
}

fn empty_study_json(key: &str, now: &str) -> Value {
    let mut map = Map::new();
    map.insert(key.into(), Value::Array(Vec::new()));
    map.insert("created".into(), Value::String(now.into()));
    map.insert("updated".into(), Value::String(now.into()));
    Value::Object(map)
}

fn stamp_markdown(body: &str, now: &str) -> String {
    let body = body.trim_end_matches('\n');
    format!("{body}\n\n<!-- carrel:created={now} updated={now} -->\n")
}

fn mission_markdown(mission: &Mission, level: &str, now: &str) -> String {
    let section = |heading: &str, body: &str| format!("## {heading}\n\n{}\n", body.trim());
    let body = format!(
        "# Mission\n\n{}\n{}\n{}\n{}",
        section("Why", &mission.why),
        section("Goal", &mission.goal),
        section("Constraints", &mission.constraints),
        section("Level", level)
    );
    stamp_markdown(&body, now)
}

fn detail(state: &AppState, store: &JobStore, id: &str) -> Result<Json<CourseDetail>, ApiError> {
    let Some(mut detail) = state.course_detail(id)? else {
        return Err(ApiError::NotFound("unknown course"));
    };
    course_cards::enrich_card(state, &mut detail.card, store);
    detail.weak_concepts = course_cards::weak_concepts_for(state, id);
    Ok(Json(detail))
}

pub async fn candidates(State(state): State<AppState>) -> Result<Json<Vec<Candidate>>, ApiError> {
    let root_display = state.library_root_display();
    let root = StdPath::new(&root_display);
    let restricted = restricted_names(root)?;
    let mut out = Vec::new();
    for entry in fs::read_dir(root).map_err(FsError::from)? {
        let entry = entry.map_err(FsError::from)?;
        let folder = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type().map_err(FsError::from)?.is_dir()
            || folder.starts_with('.')
            || folder.starts_with('_')
            || !fsutil::valid_name(&folder)
            || materials::skip_dir(&folder)
        {
            continue;
        }
        let dir = fsutil::safe_join(root, &folder)?;
        if fsutil::safe_join(&dir, "study/course.json")?.is_file() {
            continue;
        }
        let is_restricted = restricted.contains(&folder.to_ascii_lowercase());
        let has_files = is_restricted
            || fs::read_dir(&dir)
                .map_err(FsError::from)?
                .next()
                .is_some_and(|entry| entry.is_ok());
        out.push(Candidate {
            folder,
            has_files,
            restricted: is_restricted,
        });
    }
    out.sort_by(|a, b| a.folder.cmp(&b.folder));
    Ok(Json(out))
}

pub async fn post(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn jobs::JobExecutor>>,
    Extension(events): Extension<Arc<EventHub>>,
    payload: Result<Json<NewCourse>, JsonRejection>,
) -> Result<Json<CourseDetail>, ApiError> {
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let folder = body.folder.trim();
    if !fsutil::valid_name(folder) || folder.starts_with('.') {
        return Err(ApiError::BadRequest("bad folder name".into()));
    }
    let root_display = state.library_root_display();
    let root = StdPath::new(&root_display);
    let course_path = fsutil::safe_join(root, &format!("{folder}/study/course.json"))?;
    let now = jobs::now_iso();

    fsutil::with_path_lock(&course_path, || -> Result<(), ApiError> {
        if fsutil::has_case_collision(root, folder, Some(folder)) {
            return Err(ApiError::Fs(FsError::CaseCollision(folder.to_owned())));
        }
        if course_path.is_file() {
            return Err(ApiError::BadRequest(format!(
                "{folder} is already a course"
            )));
        }
        let mut languages = body.languages.clone();
        if languages.is_empty() {
            languages.push("en".into());
        }
        let primary_language = if body.primary_language.trim().is_empty() {
            languages[0].clone()
        } else {
            body.primary_language.trim().to_owned()
        };
        let title = if body.title.trim().is_empty() {
            folder.to_owned()
        } else {
            body.title.trim().to_owned()
        };
        let short = if body.short.trim().is_empty() {
            folder.to_owned()
        } else {
            body.short.trim().to_owned()
        };
        let mode = if body.mode.trim().is_empty() {
            "materials".to_owned()
        } else {
            body.mode.trim().to_owned()
        };
        let color = if valid_color(&body.color) {
            body.color.clone()
        } else {
            free_color(&state)?
        };
        let icon = if valid_icon(&body.icon) {
            Some(body.icon.clone())
        } else {
            None
        };
        let course = Course {
            id: folder.to_owned(),
            title,
            short,
            color,
            icon,
            languages,
            primary_language,
            mode,
            materials: body.materials.clone(),
            restricted: restricted_names(root)?.contains(&folder.to_ascii_lowercase()),
            level: (!body.level.is_empty()).then(|| body.level.clone()),
            exam_date: (!body.exam_date.is_empty()).then(|| body.exam_date.clone()),
            created: now.clone(),
            updated: Some(now.clone()),
        };
        let mut doc = serde_json::to_value(course).map_err(FsError::from)?;
        if let Value::Object(map) = &mut doc {
            map.remove("id");
        }
        let study = fsutil::safe_join(root, &format!("{folder}/study"))?;
        fs::create_dir_all(&study).map_err(FsError::from)?;
        // Seed documents are written only when absent; course.json goes last.
        let markdown = [
            (
                "mission.md",
                mission_markdown(&body.mission, &body.level, &now),
            ),
            ("notes.md", stamp_markdown("", &now)),
            ("resources.md", stamp_markdown("", &now)),
        ];
        for (name, text) in markdown {
            let path = fsutil::safe_join(root, &format!("{folder}/study/{name}"))?;
            if !path.exists() {
                fsutil::write_atomic(&path, text.as_bytes())?;
            }
        }
        let syllabus_path = fsutil::safe_join(root, &format!("{folder}/study/syllabus.json"))?;
        if !syllabus_path.exists() {
            let syllabus = Syllabus {
                created: Some(now.clone()),
                updated: Some(now.clone()),
                modules: Vec::new(),
            };
            fsutil::write_json_atomic(&syllabus_path, &syllabus)?;
        }
        let glossary_path = fsutil::safe_join(root, &format!("{folder}/study/glossary.json"))?;
        if !glossary_path.exists() {
            fsutil::write_json_atomic(&glossary_path, &empty_study_json("terms", &now))?;
        }
        fsutil::write_json_atomic(&course_path, &doc)?;
        Ok(())
    })?;

    if body.plan_now {
        let job = executor.enqueue(super::jobs::new_job(
            "course.plan",
            folder,
            "Planning the course".to_owned(),
            Map::new(),
        ));
        tracing::info!(job_id = %job.id, course = %folder, "course.plan queued");
    }
    let detail = detail(&state, &store, folder);
    events.publish(json!({ "type": "changed", "course": folder, "what": "course" }));
    detail
}

pub async fn put(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(events): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Result<Response, ApiError> {
    if !fsutil::valid_name(&id) || state.library().course(&id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let root_display = state.library_root_display();
    let root = StdPath::new(&root_display);
    let mut active_id = id.clone();
    let mut dir = fsutil::safe_join(root, &id)?;
    crate::api::check_if_match(&headers, &crate::api::lifecycle_routes::course_etag(&dir))?;

    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let fields = body
        .as_object()
        .ok_or_else(|| ApiError::BadRequest("body must be a JSON object".into()))?;
    if let Some(icon) = fields.get("icon") {
        let icon = icon
            .as_str()
            .ok_or_else(|| ApiError::BadRequest("icon must be a string".into()))?;
        if !icon.is_empty() && !valid_icon(icon) {
            return Err(ApiError::BadRequest(
                "icon must be an icon name, logo (si:<slug>), or valid inline SVG".into(),
            ));
        }
    }

    // Optional course folder rename (keeps IDs, caches, and carrel.json consistent).
    if let Some(new_folder) = fields
        .get("folder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != id)
    {
        if !fsutil::valid_name(new_folder) || new_folder.starts_with('.') {
            return Err(ApiError::BadRequest("bad folder name".into()));
        }
        let active_jobs = store.active_for_course(&id);
        if !active_jobs.is_empty() {
            return Err(ApiError::HasDependents {
                message: format!(
                    "Cannot rename \"{id}\" while {} task(s) are running.",
                    active_jobs.len()
                ),
                dependents: active_jobs
                    .into_iter()
                    .map(|j| crate::api::DependentRef {
                        kind: "job".into(),
                        id: j.id,
                        label: j.title,
                    })
                    .collect(),
            });
        }
        if fsutil::has_case_collision(root, new_folder, Some(&id)) {
            return Err(ApiError::Fs(FsError::CaseCollision(new_folder.to_owned())));
        }
        let target = fsutil::safe_join(root, new_folder)?;
        fsutil::rename_retry(&dir, &target)?;
        crate::search::invalidate(&dir);
        dir = target;
        active_id = new_folder.to_owned();
    }

    if let Some(mission) = fields.get("mission") {
        let mission = mission
            .as_str()
            .ok_or_else(|| ApiError::BadRequest("mission must be a string".into()))?;
        let path = fsutil::safe_join(&dir, "study/mission.md")?;
        let stamped = stamp_markdown(mission, &jobs::now_iso());
        fsutil::with_path_lock(&path, || fsutil::write_atomic(&path, stamped.as_bytes()))?;
    }

    let path = fsutil::safe_join(&dir, "study/course.json")?;
    let now = jobs::now_iso();
    let allowed = [
        "title",
        "short",
        "color",
        "icon",
        "languages",
        "primary_language",
        "mode",
        "materials",
        "restricted",
        "level",
        "exam_date",
    ];
    fsutil::with_path_lock(&path, || -> Result<(), ApiError> {
        let mut doc: Map<String, Value> = fsutil::read_json(&path)?.unwrap_or_default();
        for (key, value) in fields {
            if allowed.contains(&key.as_str()) {
                doc.insert(key.clone(), value.clone());
            }
        }
        doc.insert(
            "schema_version".into(),
            json!(crate::schema::CURRENT_SCHEMA_VERSION),
        );
        doc.insert("updated".into(), Value::String(now.clone()));
        // Go validates the merged document before writing it.
        let _: Course = serde_json::from_value(Value::Object(doc.clone()))
            .map_err(|e| ApiError::BadRequest(format!("invalid course fields: {e}")))?;
        Ok(fsutil::write_json_atomic(&path, &doc)?)
    })?;
    crate::search::invalidate(&dir);
    let Json(detail) = detail(&state, &store, &active_id)?;
    events.publish(json!({ "type": "changed", "course": active_id, "what": "course" }));
    if active_id != id {
        events.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    }
    Ok(crate::api::json_with_etag(
        detail,
        &crate::api::lifecycle_routes::course_etag(&dir),
    ))
}
