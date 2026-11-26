//! Full CRUD lifecycle routes (create/update/delete), server-side staged undo,
//! dependency checks, optimistic concurrency (`ETag`/`If-Match`), and drift repair.

use super::{
    ApiError, DependentRef, check_if_match, course_cards,
    event_hub::EventHub,
    jobs::{Job, JobStore},
    json_with_etag,
};
use crate::{
    app::AppState,
    config::{self, Config},
    exam::Store as ExamStore,
    fsutil::{self, FsError},
    library::first_heading,
    model::{LessonDetail, Module, Syllabus, SyllabusLesson},
    schema, search, timeutil,
    trash::{self, RestoreOp, StagingTx},
    tutor,
};
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
    routing::{delete, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path as StdPath, PathBuf},
    sync::Arc,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/undo/{token}", post(post_undo).delete(delete_undo))
        .route("/courses/{id}", delete(delete_course))
        .route("/courses/{id}/repair", post(repair_course))
        .route("/courses/{id}/lessons", post(create_lesson))
        .route(
            "/courses/{id}/lessons/{lid}",
            put(update_lesson).delete(delete_lesson),
        )
        .route(
            "/courses/{id}/syllabus/modules/{mid}",
            put(update_module).delete(delete_module),
        )
        .route("/courses/{id}/glossary/terms", post(create_glossary_term))
        .route(
            "/courses/{id}/glossary/terms/{tid}",
            put(update_glossary_term).delete(delete_glossary_term),
        )
        .route(
            "/courses/{id}/resources",
            put(update_resources).delete(delete_resources),
        )
        .route("/courses/{id}/records", post(create_record))
        .route(
            "/courses/{id}/records/{rid}",
            put(update_record).delete(delete_record),
        )
        .route("/courses/{id}/reference", post(create_reference))
        .route(
            "/courses/{id}/reference/{slug}",
            put(update_reference).delete(delete_reference),
        )
        .route("/courses/{id}/digests", delete(delete_digest))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DeleteQuery {
    pub force: bool,
    pub delete_folder: bool,
    pub lang: String,
    pub path: String,
}

#[derive(Debug, Serialize)]
pub struct DeleteResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_deleted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_dependents: Option<usize>,
}

impl DeleteResponse {
    pub fn idempotent() -> Self {
        Self {
            ok: true,
            already_deleted: Some(true),
            undo_token: None,
            expires_at: None,
            removed_dependents: None,
        }
    }

    pub fn staged(token: String, expires_at: u64, removed_dependents: Option<usize>) -> Self {
        Self {
            ok: true,
            already_deleted: None,
            undo_token: Some(token),
            expires_at: Some(expires_at),
            removed_dependents,
        }
    }

    pub fn permanent(removed_dependents: Option<usize>) -> Self {
        Self {
            ok: true,
            already_deleted: None,
            undo_token: None,
            expires_at: None,
            removed_dependents,
        }
    }
}

fn course_dir(state: &AppState, id: &str) -> Result<(PathBuf, PathBuf), ApiError> {
    if !fsutil::valid_name(id) || id.starts_with('.') {
        return Err(ApiError::NotFound("unknown course"));
    }
    let root_display = state.library_root_display();
    let root = PathBuf::from(&root_display);
    let dir = fsutil::safe_join(&root, id)?;
    if !dir.join("study").join("course.json").is_file() {
        return Err(ApiError::NotFound("unknown course"));
    }
    Ok((root, dir))
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    out.trim_matches('-').to_owned()
}

fn stamp_markdown(body: &str, now: &str) -> String {
    let mut lines: Vec<&str> = body.lines().collect();
    if lines
        .last()
        .is_some_and(|l| l.trim().starts_with("<!-- carrel:"))
    {
        lines.pop();
    }
    let trimmed = lines.join("\n").trim_end_matches('\n').to_owned();
    format!("{trimmed}\n\n<!-- carrel:created={now} updated={now} -->\n")
}

pub fn course_etag(course_dir: &StdPath) -> String {
    let study = course_dir.join("study");
    fsutil::etag_for_files(&[
        &study.join("course.json"),
        &study.join("mission.md"),
        &study.join("syllabus.json"),
    ])
}

pub fn lesson_etag(lesson_dir: &StdPath) -> String {
    fsutil::etag_for_files(&[
        &lesson_dir.join("lesson.json"),
        &lesson_dir.join("lesson.en.md"),
        &lesson_dir.join("lesson.fr.md"),
        &lesson_dir.join("progress.json"),
        &lesson_dir.join("threads.json"),
    ])
}

// ------------------------------------------------------------------ Undo

async fn post_undo(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(token): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let cfg_root = config::config_dir();
    let lib_root = state
        .has_library()
        .then(|| PathBuf::from(state.library_root_display()));

    let restored = if let Some(ref root) = lib_root {
        match trash::restore(root, &token)? {
            Some(manifest) => Some(manifest),
            None => trash::restore(&cfg_root, &token)?,
        }
    } else {
        trash::restore(&cfg_root, &token)?
    };

    let Some(manifest) = restored else {
        return Err(ApiError::NotFound("undo window expired or unknown token"));
    };

    for op in &manifest.ops {
        match op {
            RestoreOp::RestoreSettings { settings } => {
                Config::replace_settings(settings.clone())?;
            }
            RestoreOp::RestoreJob { job } => {
                if let Ok(restored_job) = serde_json::from_value::<Job>(job.clone()) {
                    store.insert(restored_job.clone());
                    hub.publish(json!({ "type": "job", "job": restored_job }));
                }
            }
            _ => {}
        }
    }

    if let Some(ref root) = lib_root
        && !manifest.course.is_empty()
        && let Ok(cdir) = fsutil::safe_join(root, &manifest.course)
    {
        search::invalidate(&cdir);
        if manifest.kind == "attempt"
            && let Ok(Some(course)) = state.library().course(&manifest.course)
        {
            let exam_store = ExamStore::new(
                cdir.join("study").join("exam"),
                manifest.course.clone(),
                course.primary_language,
            );
            let _ = exam_store.recompute();
        }
    }

    for event in &manifest.changed_events {
        hub.publish(event.clone());
    }
    tracing::info!(
        token = %manifest.token,
        kind = %manifest.kind,
        target = %manifest.target_id,
        "staged delete restored"
    );
    Ok(Json(json!({
        "ok": true,
        "restored": {
            "kind": manifest.kind,
            "course": manifest.course,
            "id": manifest.target_id,
            "label": manifest.label,
        }
    })))
}

async fn delete_undo(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if state.has_library() {
        let root = PathBuf::from(state.library_root_display());
        let _ = trash::finalize(&root, &token)?;
    }
    let _ = trash::finalize(&config::config_dir(), &token)?;
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ Courses

fn course_dependents(course_dir: &StdPath, course_id: &str, store: &JobStore) -> Vec<DependentRef> {
    let mut deps = Vec::new();
    for job in store.active_for_course(course_id) {
        deps.push(DependentRef {
            kind: "job".into(),
            id: job.id,
            label: job.title,
        });
    }
    let study = course_dir.join("study");
    if let Ok(entries) = fs::read_dir(study.join("lessons")) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let lid = entry.file_name().to_string_lossy().into_owned();
                if !lid.starts_with('.') {
                    deps.push(DependentRef {
                        kind: "lesson".into(),
                        id: lid.clone(),
                        label: lid,
                    });
                }
            }
        }
    }
    if let Ok(entries) = fs::read_dir(study.join("exam").join("attempts")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".json") && !name.starts_with('.') {
                let aid = name.trim_end_matches(".json").to_owned();
                deps.push(DependentRef {
                    kind: "attempt".into(),
                    id: aid.clone(),
                    label: aid,
                });
            }
        }
    }
    if let Ok(Some(doc)) = fsutil::read_json::<Value>(&study.join("glossary.json"))
        && let Some(terms) = doc.get("terms").and_then(Value::as_array)
        && !terms.is_empty()
    {
        deps.push(DependentRef {
            kind: "glossary".into(),
            id: "glossary".into(),
            label: format!("{} glossary term(s)", terms.len()),
        });
    }
    deps
}

async fn delete_course(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    if !fsutil::valid_name(&id) || id.starts_with('.') {
        return Err(ApiError::BadRequest("invalid course id".into()));
    }
    let root = PathBuf::from(state.library_root_display());
    let dir = fsutil::safe_join(&root, &id)?;
    let study = dir.join("study");
    if !study.join("course.json").is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    check_if_match(&headers, &course_etag(&dir))?;

    let deps = course_dependents(&dir, &id, &store);
    if !deps.is_empty() && !q.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "Course \"{id}\" still has {} related item(s). Confirm deletion to remove them all.",
                deps.len()
            ),
            dependents: deps,
        });
    }

    // Cancel any active jobs for this course first so background writers do not race deletion.
    store.cancel_for_course(&id, &hub);
    search::invalidate(&dir);

    // Clean up any guest progress stored outside the library under <config>/guests/*/<id>.
    let guests_dir = config::config_dir().join("guests");
    if let Ok(entries) = fs::read_dir(&guests_dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let target = entry.path().join(&id);
                if target.is_dir() {
                    let _ = fsutil::remove_dir_all_retry(&target);
                }
            }
        }
    }

    fsutil::with_path_lock(&study.join("course.json"), || -> Result<(), ApiError> {
        fsutil::remove_dir_all_retry(&study)?;
        if q.delete_folder {
            fsutil::remove_dir_all_retry(&dir)?;
        } else if let Ok(mut rd) = fs::read_dir(&dir)
            && rd.next().is_none()
        {
            let _ = fs::remove_dir(&dir);
        }
        Ok(())
    })?;

    tracing::info!(
        course = %id,
        delete_folder = q.delete_folder,
        dependents = deps.len(),
        "course deleted"
    );
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::permanent(Some(deps.len()))))
}

/// Repair external state drift in a course: remove stale digest entries for
/// missing PDFs and drop missing files from `materials.json`.
async fn repair_course(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let study = dir.join("study");
    let mut removed_digests = Vec::new();
    let mut removed_materials = Vec::new();

    let digest_index = study.join("digest").join("index.json");
    if digest_index.is_file() {
        fsutil::with_path_lock(&digest_index, || -> Result<(), ApiError> {
            let Some(mut doc) = fsutil::read_json::<Value>(&digest_index)? else {
                return Ok(());
            };
            if let Some(files) = doc.get_mut("files").and_then(Value::as_object_mut) {
                let missing: Vec<String> = files
                    .keys()
                    .filter(|rel| {
                        fsutil::safe_join(&dir, rel)
                            .map(|p| !p.is_file())
                            .unwrap_or(true)
                    })
                    .cloned()
                    .collect();
                for rel in missing {
                    files.remove(&rel);
                    if let Ok(md) = fsutil::safe_join(&study, &format!("digest/{rel}.md")) {
                        let _ = fsutil::remove_file_retry(&md);
                    }
                    removed_digests.push(rel);
                }
                if !removed_digests.is_empty() {
                    schema::stamp_schema(&mut doc);
                    fsutil::write_json_atomic(&digest_index, &doc)?;
                }
            }
            Ok(())
        })?;
    }

    let mat_path = study.join("materials.json");
    if mat_path.is_file() {
        fsutil::with_path_lock(&mat_path, || -> Result<(), ApiError> {
            let mut mat = crate::materials::load(&dir)?;
            let missing: Vec<String> = mat
                .files
                .keys()
                .filter(|rel| {
                    fsutil::safe_join(&dir, rel)
                        .map(|p| !p.is_file())
                        .unwrap_or(true)
                })
                .cloned()
                .collect();
            for rel in missing {
                mat.files.remove(&rel);
                removed_materials.push(rel);
            }
            if !removed_materials.is_empty() {
                fsutil::write_json_atomic(&mat_path, &mat)?;
            }
            Ok(())
        })?;
    }

    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "materials" }));
    Ok(Json(json!({
        "ok": true,
        "removed_digests": removed_digests,
        "removed_materials": removed_materials,
    })))
}

// ------------------------------------------------------------------ Lessons & Syllabus

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CreateLessonBody {
    id: String,
    module: String,
    module_title: Option<Value>,
    title: Value,
    summary: Option<Value>,
    concepts: Vec<String>,
    lang: String,
    markdown: String,
    minutes: Option<i64>,
}

fn text_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Object(m) => m
            .get("en")
            .or_else(|| m.get("fr"))
            .or_else(|| m.values().next())
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
        _ => String::new(),
    }
}

async fn create_lesson(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<CreateLessonBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let course = state
        .library()
        .course(&id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;

    let title_plain = text_str(&body.title);
    if title_plain.is_empty() {
        return Err(ApiError::BadRequest("lesson title is required".into()));
    }
    let lid = if body.id.trim().is_empty() {
        let base = slugify(&title_plain);
        if base.is_empty() {
            format!("lesson-{}", timeutil::now_unix_secs())
        } else {
            base
        }
    } else {
        body.id.trim().to_owned()
    };
    if !fsutil::valid_name(&lid) || lid.starts_with('.') {
        return Err(ApiError::BadRequest("invalid lesson id".into()));
    }
    let lessons_root = dir.join("study").join("lessons");
    if fsutil::has_case_collision(&lessons_root, &lid, None) {
        return Err(ApiError::Fs(FsError::CaseCollision(lid)));
    }
    let lesson_dir = fsutil::safe_join(&dir, &format!("study/lessons/{lid}"))?;
    let lang = if matches!(body.lang.as_str(), "fr" | "en") {
        body.lang.clone()
    } else {
        course.primary_language.clone()
    };
    let module_id = if body.module.trim().is_empty() {
        "general".to_owned()
    } else {
        body.module.trim().to_owned()
    };
    if !fsutil::valid_name(&module_id) {
        return Err(ApiError::BadRequest("invalid module id".into()));
    }

    let now = timeutil::now_iso();
    let syl_path = dir.join("study").join("syllabus.json");
    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
        let mut syllabus: Syllabus = fsutil::read_json(&syl_path)?.unwrap_or_default();
        if syllabus
            .modules
            .iter()
            .flat_map(|m| &m.lessons)
            .any(|l| l.id.eq_ignore_ascii_case(&lid))
        {
            return Err(ApiError::Fs(FsError::CaseCollision(lid.clone())));
        }
        fs::create_dir_all(&lesson_dir).map_err(|e| FsError::from_io(Some(&lesson_dir), e))?;
        let mut meta = json!({
            "schema_version": schema::CURRENT_SCHEMA_VERSION,
            "id": lid,
            "module": module_id,
            "title": body.title,
            "concepts": body.concepts,
            "created": now,
            "updated": now,
        });
        if let Some(minutes) = body.minutes
            && minutes > 0
        {
            meta["minutes"] = json!(minutes);
        }
        fsutil::write_json_atomic(&lesson_dir.join("lesson.json"), &meta)?;

        let md = if body.markdown.trim().is_empty() {
            format!("# {title_plain}\n")
        } else {
            body.markdown.clone()
        };
        fsutil::write_atomic(&lesson_dir.join(format!("lesson.{lang}.md")), md.as_bytes())?;

        let entry = SyllabusLesson {
            id: lid.clone(),
            created: Some(now.clone()),
            title: body.title.clone(),
            summary: body.summary.clone(),
            concepts: body.concepts.clone(),
            sources: None,
            status: "ready".into(),
            langs: vec![lang.clone()],
            skipped: None,
        };
        if let Some(m) = syllabus.modules.iter_mut().find(|m| m.id == module_id) {
            m.lessons.push(entry);
        } else {
            let mtitle = body
                .module_title
                .clone()
                .unwrap_or_else(|| json!({ "en": module_id, "fr": module_id }));
            syllabus.modules.push(Module {
                id: module_id.clone(),
                title: mtitle,
                lessons: vec![entry],
            });
        }
        if syllabus.created.is_none() {
            syllabus.created = Some(now.clone());
        }
        syllabus.updated = Some(now.clone());
        let mut syl_val = serde_json::to_value(&syllabus).map_err(FsError::from)?;
        schema::stamp_schema(&mut syl_val);
        fsutil::write_json_atomic(&syl_path, &syl_val)?;
        Ok(())
    })?;

    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    hub.publish(json!({ "type": "changed", "course": id, "what": "lesson", "id": lid }));
    let detail: LessonDetail = state
        .lesson_detail(&id, &lid, "")?
        .ok_or(ApiError::NotFound("lesson not found after creation"))?;
    Ok(json_with_etag(detail, &lesson_etag(&lesson_dir)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct UpdateLessonBody {
    title: Option<Value>,
    summary: Option<Value>,
    module: Option<String>,
    concepts: Option<Vec<String>>,
    minutes: Option<i64>,
    lang: Option<String>,
    markdown: Option<String>,
    content: Option<Map<String, Value>>,
    new_id: Option<String>,
}

async fn update_lesson(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, lid)): Path<(String, String)>,
    payload: Result<Json<UpdateLessonBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&lid) || lid.starts_with('.') {
        return Err(ApiError::NotFound("unknown lesson"));
    }
    let lessons_root = dir.join("study").join("lessons");
    let mut lesson_dir = fsutil::safe_join(&dir, &format!("study/lessons/{lid}"))?;
    if !lesson_dir.is_dir() {
        return Err(ApiError::NotFound("unknown lesson"));
    }
    check_if_match(&headers, &lesson_etag(&lesson_dir))?;

    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let course = state
        .library()
        .course(&id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let now = timeutil::now_iso();
    let syl_path = dir.join("study").join("syllabus.json");
    let mut final_id = lid.clone();

    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
        // Optional rename first so subsequent writes hit the new path cleanly.
        if let Some(raw_new) = body
            .new_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && raw_new != lid
        {
            if !fsutil::valid_name(raw_new) || raw_new.starts_with('.') {
                return Err(ApiError::BadRequest("invalid new lesson id".into()));
            }
            if fsutil::has_case_collision(&lessons_root, raw_new, Some(&lid)) {
                return Err(ApiError::Fs(FsError::CaseCollision(raw_new.to_owned())));
            }
            let target_dir = fsutil::safe_join(&lessons_root, raw_new)?;
            fsutil::rename_retry(&lesson_dir, &target_dir)?;
            lesson_dir = target_dir;
            final_id = raw_new.to_owned();
            rewrite_lesson_references(&dir, &lid, Some(&final_id))?;
        }

        // Update lesson.json
        let meta_path = lesson_dir.join("lesson.json");
        let mut meta: Map<String, Value> = fsutil::read_json(&meta_path)?.unwrap_or_default();
        meta.insert(
            "schema_version".into(),
            json!(schema::CURRENT_SCHEMA_VERSION),
        );
        meta.insert("id".into(), Value::String(final_id.clone()));
        if let Some(title) = &body.title {
            if text_str(title).is_empty() {
                return Err(ApiError::BadRequest("lesson title cannot be empty".into()));
            }
            meta.insert("title".into(), title.clone());
        }
        if let Some(module) = &body.module {
            if !fsutil::valid_name(module) {
                return Err(ApiError::BadRequest("invalid module id".into()));
            }
            meta.insert("module".into(), Value::String(module.clone()));
        }
        if let Some(concepts) = &body.concepts {
            meta.insert("concepts".into(), json!(concepts));
        }
        if let Some(minutes) = body.minutes {
            meta.insert("minutes".into(), json!(minutes));
        }
        meta.insert("updated".into(), Value::String(now.clone()));
        fsutil::write_json_atomic(&meta_path, &meta)?;

        // Update markdown content
        if let Some(md) = &body.markdown {
            let lang = body
                .lang
                .as_deref()
                .filter(|l| matches!(*l, "fr" | "en"))
                .unwrap_or(&course.primary_language);
            let md_path = fsutil::safe_join(&lesson_dir, &format!("lesson.{lang}.md"))?;
            fsutil::write_atomic(&md_path, md.as_bytes())?;
        }
        if let Some(content) = &body.content {
            for (lang, val) in content {
                if !matches!(lang.as_str(), "fr" | "en") {
                    continue;
                }
                if let Some(md) = val.as_str() {
                    let md_path = fsutil::safe_join(&lesson_dir, &format!("lesson.{lang}.md"))?;
                    fsutil::write_atomic(&md_path, md.as_bytes())?;
                }
            }
        }

        // Keep syllabus.json in sync
        if let Some(mut syl_doc) = fsutil::read_json::<Value>(&syl_path)?
            && let Some(modules) = syl_doc.get_mut("modules").and_then(Value::as_array_mut)
        {
            for module in modules.iter_mut() {
                if let Some(lessons) = module.get_mut("lessons").and_then(Value::as_array_mut) {
                    for entry in lessons.iter_mut() {
                        if entry.get("id").and_then(Value::as_str) == Some(final_id.as_str()) {
                            if let Some(title) = &body.title {
                                entry["title"] = title.clone();
                            }
                            if let Some(summary) = &body.summary {
                                entry["summary"] = summary.clone();
                            }
                            if let Some(concepts) = &body.concepts {
                                entry["concepts"] = json!(concepts);
                            }
                        }
                    }
                }
            }
            syl_doc["updated"] = Value::String(now.clone());
            schema::stamp_schema(&mut syl_doc);
            fsutil::write_json_atomic(&syl_path, &syl_doc)?;
        }
        Ok(())
    })?;

    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    hub.publish(json!({ "type": "changed", "course": id, "what": "lesson", "id": final_id }));
    let detail = state
        .lesson_detail(&id, &final_id, "")?
        .ok_or(ApiError::NotFound("unknown lesson"))?;
    Ok(json_with_etag(detail, &lesson_etag(&lesson_dir)))
}

/// Update or strip references to `old_lid` in syllabus.json, skipped.json, glossary.json, and exam/bank.json.
/// When `new_lid` is `Some(x)`, references are renamed; when `None`, references are removed.
fn rewrite_lesson_references(
    course_dir: &StdPath,
    old_lid: &str,
    new_lid: Option<&str>,
) -> Result<(), ApiError> {
    let study = course_dir.join("study");
    let now = timeutil::now_iso();

    // syllabus.json
    let syl_path = study.join("syllabus.json");
    if let Some(mut doc) = fsutil::read_json::<Value>(&syl_path)?
        && let Some(modules) = doc.get_mut("modules").and_then(Value::as_array_mut)
    {
        let mut changed = false;
        for m in modules.iter_mut() {
            if let Some(lessons) = m.get_mut("lessons").and_then(Value::as_array_mut) {
                match new_lid {
                    Some(renamed) => {
                        for l in lessons.iter_mut() {
                            if l.get("id").and_then(Value::as_str) == Some(old_lid) {
                                l["id"] = Value::String(renamed.to_owned());
                                changed = true;
                            }
                        }
                    }
                    None => {
                        let before = lessons.len();
                        lessons.retain(|l| l.get("id").and_then(Value::as_str) != Some(old_lid));
                        if lessons.len() != before {
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            doc["updated"] = Value::String(now.clone());
            schema::stamp_schema(&mut doc);
            fsutil::write_json_atomic(&syl_path, &doc)?;
        }
    }

    // skipped.json
    let skip_path = study.join("skipped.json");
    if let Some(mut doc) = fsutil::read_json::<Value>(&skip_path)?
        && let Some(list) = doc.get_mut("lessons").and_then(Value::as_array_mut)
    {
        let before = list.clone();
        match new_lid {
            Some(renamed) => {
                for item in list.iter_mut() {
                    if item.as_str() == Some(old_lid) {
                        *item = Value::String(renamed.to_owned());
                    }
                }
            }
            None => list.retain(|v| v.as_str() != Some(old_lid)),
        }
        if *list != before {
            if list.is_empty() {
                let _ = fsutil::remove_file_retry(&skip_path);
            } else {
                doc["updated"] = Value::String(now.clone());
                fsutil::write_json_atomic(&skip_path, &doc)?;
            }
        }
    }

    // glossary.json
    let gloss_path = study.join("glossary.json");
    if let Some(mut doc) = fsutil::read_json::<Value>(&gloss_path)?
        && let Some(terms) = doc.get_mut("terms").and_then(Value::as_array_mut)
    {
        let mut changed = false;
        for term in terms.iter_mut() {
            if let Some(ls) = term.get_mut("lessons").and_then(Value::as_array_mut) {
                let before = ls.clone();
                match new_lid {
                    Some(renamed) => {
                        for item in ls.iter_mut() {
                            if item.as_str() == Some(old_lid) {
                                *item = Value::String(renamed.to_owned());
                            }
                        }
                    }
                    None => ls.retain(|v| v.as_str() != Some(old_lid)),
                }
                if *ls != before {
                    changed = true;
                }
            }
        }
        if changed {
            doc["updated"] = Value::String(now.clone());
            schema::stamp_schema(&mut doc);
            fsutil::write_json_atomic(&gloss_path, &doc)?;
        }
    }

    // exam/bank.json
    let bank_path = study.join("exam").join("bank.json");
    if let Some(mut doc) = fsutil::read_json::<Value>(&bank_path)?
        && let Some(concepts) = doc.get_mut("concepts").and_then(Value::as_array_mut)
    {
        let mut changed = false;
        for c in concepts.iter_mut() {
            if let Some(ls) = c.get_mut("lessons").and_then(Value::as_array_mut) {
                let before = ls.clone();
                match new_lid {
                    Some(renamed) => {
                        for item in ls.iter_mut() {
                            if item.as_str() == Some(old_lid) {
                                *item = Value::String(renamed.to_owned());
                            }
                        }
                    }
                    None => ls.retain(|v| v.as_str() != Some(old_lid)),
                }
                if *ls != before {
                    changed = true;
                }
            }
        }
        if changed {
            doc["updated"] = Value::String(now);
            schema::stamp_schema(&mut doc);
            fsutil::write_json_atomic(&bank_path, &doc)?;
        }
    }
    Ok(())
}

fn lesson_dependents(
    course_dir: &StdPath,
    course_id: &str,
    lid: &str,
    store: &JobStore,
) -> Vec<DependentRef> {
    let mut deps = Vec::new();
    for job in store.active_for_course(course_id) {
        if job.params.get("lesson").and_then(Value::as_str) == Some(lid) {
            deps.push(DependentRef {
                kind: "job".into(),
                id: job.id,
                label: job.title,
            });
        }
    }
    let study = course_dir.join("study");
    if let Ok(Some(doc)) =
        fsutil::read_json::<Value>(&study.join("lessons").join(lid).join("threads.json"))
        && let Some(threads) = doc.get("threads").and_then(Value::as_array)
        && !threads.is_empty()
    {
        deps.push(DependentRef {
            kind: "threads".into(),
            id: format!("{lid}:threads"),
            label: format!("{} tutor thread(s)", threads.len()),
        });
    }
    if let Ok(Some(doc)) = fsutil::read_json::<Value>(&study.join("glossary.json"))
        && let Some(terms) = doc.get("terms").and_then(Value::as_array)
    {
        for t in terms {
            if t.get("lessons")
                .and_then(Value::as_array)
                .is_some_and(|ls| ls.iter().any(|v| v.as_str() == Some(lid)))
            {
                let tid = t.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
                deps.push(DependentRef {
                    kind: "glossary_term".into(),
                    id: tid.clone(),
                    label: format!(
                        "Glossary term: {}",
                        text_str(t.get("term").unwrap_or(&Value::Null))
                    ),
                });
            }
        }
    }
    if let Ok(Some(doc)) = fsutil::read_json::<Value>(&study.join("exam").join("bank.json"))
        && let Some(concepts) = doc.get("concepts").and_then(Value::as_array)
    {
        for c in concepts {
            if c.get("lessons")
                .and_then(Value::as_array)
                .is_some_and(|ls| ls.iter().any(|v| v.as_str() == Some(lid)))
            {
                let cid = c.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
                deps.push(DependentRef {
                    kind: "concept".into(),
                    id: cid.clone(),
                    label: format!(
                        "Exam concept: {}",
                        text_str(c.get("title").unwrap_or(&Value::Null))
                    ),
                });
            }
        }
    }
    deps
}

async fn delete_lesson(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, lid)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&lid) || lid.starts_with('.') {
        return Err(ApiError::BadRequest("invalid lesson id".into()));
    }
    let lesson_dir = fsutil::safe_join(&dir, &format!("study/lessons/{lid}"))?;
    let in_syllabus = state
        .library()
        .syllabus(&id)?
        .modules
        .iter()
        .flat_map(|m| &m.lessons)
        .any(|l| l.id == lid);
    if !lesson_dir.is_dir() && !in_syllabus {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    if lesson_dir.is_dir() {
        check_if_match(&headers, &lesson_etag(&lesson_dir))?;
    }

    let deps = lesson_dependents(&dir, &id, &lid, &store);
    if !deps.is_empty() && !q.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "Lesson \"{lid}\" has {} dependent reference(s). Confirm to remove it and clean up references.",
                deps.len()
            ),
            dependents: deps,
        });
    }

    // Cancel active jobs targeting this lesson.
    for job in store.active_for_course(&id) {
        if job.params.get("lesson").and_then(Value::as_str) == Some(lid.as_str()) {
            let _ = store.cancel_by_id(&job.id, &hub);
        }
    }

    let syl_path = dir.join("study").join("syllabus.json");
    let manifest =
        fsutil::with_path_lock(&syl_path, || -> Result<trash::UndoManifest, ApiError> {
            let mut tx = StagingTx::begin(&root, "library", "lesson", &id, &lid, &lid)?;
            tx.snapshot_file(&format!("{id}/study/syllabus.json"))?;
            tx.snapshot_file(&format!("{id}/study/skipped.json"))?;
            tx.snapshot_file(&format!("{id}/study/glossary.json"))?;
            tx.snapshot_file(&format!("{id}/study/exam/bank.json"))?;
            tx.move_path(&format!("{id}/study/lessons/{lid}"))?;
            rewrite_lesson_references(&dir, &lid, None)?;
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "syllabus" }));
            tx.add_changed_event(
                json!({ "type": "changed", "course": id, "what": "lesson", "id": lid }),
            );
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "glossary" }));
            Ok(tx.commit()?)
        })?;

    let _ = tutor::delete(&tutor::key(&dir, &lid, ""));
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    hub.publish(json!({ "type": "changed", "course": id, "what": "lesson", "id": lid }));
    hub.publish(json!({ "type": "changed", "course": id, "what": "glossary" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        Some(deps.len()),
    )))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct UpdateModuleBody {
    title: Value,
}

async fn update_module(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, mid)): Path<(String, String)>,
    payload: Result<Json<UpdateModuleBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    if text_str(&body.title).is_empty() {
        return Err(ApiError::BadRequest("module title is required".into()));
    }
    let syl_path = dir.join("study").join("syllabus.json");
    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
        let mut doc = fsutil::read_json::<Value>(&syl_path)?
            .ok_or(ApiError::NotFound("syllabus not found"))?;
        let Some(modules) = doc.get_mut("modules").and_then(Value::as_array_mut) else {
            return Err(ApiError::NotFound("module not found"));
        };
        let Some(module) = modules
            .iter_mut()
            .find(|m| m.get("id").and_then(Value::as_str) == Some(mid.as_str()))
        else {
            return Err(ApiError::NotFound("module not found"));
        };
        module["title"] = body.title.clone();
        doc["updated"] = Value::String(timeutil::now_iso());
        schema::stamp_schema(&mut doc);
        fsutil::write_json_atomic(&syl_path, &doc)?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    let mut detail = state
        .course_detail(&id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    course_cards::enrich_card(&state, &mut detail.card, &store);
    detail.weak_concepts = course_cards::weak_concepts_for(&state, &id);
    Ok(json_with_etag(detail, &course_etag(&dir)))
}

async fn delete_module(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, mid)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    let syl_path = dir.join("study").join("syllabus.json");
    let Some(doc) = fsutil::read_json::<Value>(&syl_path)? else {
        return Ok(Json(DeleteResponse::idempotent()));
    };
    let Some(module) = doc.get("modules").and_then(Value::as_array).and_then(|ms| {
        ms.iter()
            .find(|m| m.get("id").and_then(Value::as_str) == Some(mid.as_str()))
    }) else {
        return Ok(Json(DeleteResponse::idempotent()));
    };
    let lesson_ids: Vec<String> = module
        .get("lessons")
        .and_then(Value::as_array)
        .map(|ls| {
            ls.iter()
                .filter_map(|l| l.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let deps: Vec<DependentRef> = lesson_ids
        .iter()
        .map(|lid| DependentRef {
            kind: "lesson".into(),
            id: lid.clone(),
            label: lid.clone(),
        })
        .collect();
    if !deps.is_empty() && !q.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "Module \"{mid}\" contains {} lesson(s). Confirm to remove the module and its lessons.",
                deps.len()
            ),
            dependents: deps,
        });
    }

    let manifest =
        fsutil::with_path_lock(&syl_path, || -> Result<trash::UndoManifest, ApiError> {
            let mut tx = StagingTx::begin(&root, "library", "module", &id, &mid, &mid)?;
            tx.snapshot_file(&format!("{id}/study/syllabus.json"))?;
            tx.snapshot_file(&format!("{id}/study/skipped.json"))?;
            tx.snapshot_file(&format!("{id}/study/glossary.json"))?;
            tx.snapshot_file(&format!("{id}/study/exam/bank.json"))?;
            for lid in &lesson_ids {
                tx.move_path(&format!("{id}/study/lessons/{lid}"))?;
                rewrite_lesson_references(&dir, lid, None)?;
            }
            let mut cur =
                fsutil::read_json::<Value>(&syl_path)?.unwrap_or_else(|| json!({"modules": []}));
            if let Some(modules) = cur.get_mut("modules").and_then(Value::as_array_mut) {
                modules.retain(|m| m.get("id").and_then(Value::as_str) != Some(mid.as_str()));
            }
            cur["updated"] = Value::String(timeutil::now_iso());
            schema::stamp_schema(&mut cur);
            fsutil::write_json_atomic(&syl_path, &cur)?;
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "syllabus" }));
            Ok(tx.commit()?)
        })?;

    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        Some(deps.len()),
    )))
}

// ------------------------------------------------------------------ Glossary CRUD

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct GlossaryTermBody {
    id: String,
    term: Value,
    definition: Value,
    lessons: Vec<String>,
    source: Option<String>,
}

async fn create_glossary_term(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<GlossaryTermBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let term_plain = text_str(&body.term);
    if term_plain.is_empty() {
        return Err(ApiError::BadRequest("term text is required".into()));
    }
    if text_str(&body.definition).is_empty() {
        return Err(ApiError::BadRequest("definition is required".into()));
    }
    let tid = if body.id.trim().is_empty() {
        let s = slugify(&term_plain);
        if s.is_empty() {
            format!("term-{}", timeutil::now_unix_secs())
        } else {
            s
        }
    } else {
        body.id.trim().to_owned()
    };
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid term id".into()));
    }

    let path = dir.join("study").join("glossary.json");
    let now = timeutil::now_iso();
    let created = fsutil::with_path_lock(&path, || -> Result<Value, ApiError> {
        let mut doc = fsutil::read_json::<Value>(&path)?.unwrap_or_else(|| json!({ "terms": [] }));
        if !doc.is_object() {
            doc = json!({ "terms": [] });
        }
        let terms = doc
            .as_object_mut()
            .and_then(|o| {
                o.entry("terms")
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
            })
            .ok_or_else(|| ApiError::BadRequest("glossary.json terms is not an array".into()))?;
        if terms.iter().any(|t| {
            t.get("id")
                .and_then(Value::as_str)
                .is_some_and(|existing| existing.eq_ignore_ascii_case(&tid))
        }) {
            return Err(ApiError::Conflict(format!(
                "glossary term \"{tid}\" already exists"
            )));
        }
        let mut entry = json!({
            "id": tid,
            "term": body.term,
            "definition": body.definition,
            "lessons": body.lessons,
            "created": now,
            "updated": now,
        });
        if let Some(src) = body
            .source
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            entry["source"] = Value::String(src.to_owned());
        }
        terms.push(entry.clone());
        doc["updated"] = Value::String(now.clone());
        if doc.get("created").is_none() {
            doc["created"] = Value::String(now);
        }
        schema::stamp_schema(&mut doc);
        fsutil::write_json_atomic(&path, &doc)?;
        Ok(entry)
    })?;

    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "glossary" }));
    Ok(json_with_etag(created, &fsutil::etag_for_files(&[&path])))
}

async fn update_glossary_term(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, tid)): Path<(String, String)>,
    payload: Result<Json<GlossaryTermBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let path = dir.join("study").join("glossary.json");
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let now = timeutil::now_iso();

    let updated = fsutil::with_path_lock(&path, || -> Result<Value, ApiError> {
        let mut doc = fsutil::read_json::<Value>(&path)?
            .ok_or(ApiError::NotFound("glossary term not found"))?;
        let terms = doc
            .get_mut("terms")
            .and_then(Value::as_array_mut)
            .ok_or(ApiError::NotFound("glossary term not found"))?;
        let idx = terms
            .iter()
            .position(|t| t.get("id").and_then(Value::as_str) == Some(tid.as_str()))
            .ok_or(ApiError::NotFound("glossary term not found"))?;
        let entry = &mut terms[idx];
        if !body.term.is_null() {
            if text_str(&body.term).is_empty() {
                return Err(ApiError::BadRequest("term text cannot be empty".into()));
            }
            entry["term"] = body.term.clone();
        }
        if !body.definition.is_null() {
            if text_str(&body.definition).is_empty() {
                return Err(ApiError::BadRequest("definition cannot be empty".into()));
            }
            entry["definition"] = body.definition.clone();
        }
        if !body.lessons.is_empty() {
            entry["lessons"] = json!(body.lessons);
        }
        if let Some(src) = &body.source {
            if src.trim().is_empty() {
                if let Some(obj) = entry.as_object_mut() {
                    obj.remove("source");
                }
            } else {
                entry["source"] = Value::String(src.trim().to_owned());
            }
        }
        entry["updated"] = Value::String(now.clone());
        let saved = entry.clone();
        doc["updated"] = Value::String(now);
        schema::stamp_schema(&mut doc);
        fsutil::write_json_atomic(&path, &doc)?;
        Ok(saved)
    })?;

    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "glossary" }));
    Ok(json_with_etag(updated, &fsutil::etag_for_files(&[&path])))
}

async fn delete_glossary_term(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, tid)): Path<(String, String)>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    let path = dir.join("study").join("glossary.json");
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;

    let staged = fsutil::with_path_lock(
        &path,
        || -> Result<Option<trash::UndoManifest>, ApiError> {
            let Some(mut doc) = fsutil::read_json::<Value>(&path)? else {
                return Ok(None);
            };
            let Some(terms) = doc.get_mut("terms").and_then(Value::as_array_mut) else {
                return Ok(None);
            };
            let Some(pos) = terms
                .iter()
                .position(|t| t.get("id").and_then(Value::as_str) == Some(tid.as_str()))
            else {
                return Ok(None);
            };
            let label = text_str(terms[pos].get("term").unwrap_or(&Value::Null));
            let mut tx = StagingTx::begin(&root, "library", "glossary_term", &id, &tid, &label)?;
            tx.snapshot_file(&format!("{id}/study/glossary.json"))?;
            terms.remove(pos);
            doc["updated"] = Value::String(timeutil::now_iso());
            schema::stamp_schema(&mut doc);
            fsutil::write_json_atomic(&path, &doc)?;
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "glossary" }));
            Ok(Some(tx.commit()?))
        },
    )?;

    let Some(manifest) = staged else {
        return Ok(Json(DeleteResponse::idempotent()));
    };
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "glossary" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        None,
    )))
}

// ------------------------------------------------------------------ Resources U/D

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct MarkdownBody {
    markdown: String,
}

async fn update_resources(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    payload: Result<Json<MarkdownBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let path = fsutil::safe_join(&dir, "study/resources.md")?;
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let stamped = stamp_markdown(&body.markdown, &timeutil::now_iso());
    fsutil::with_path_lock(&path, || fsutil::write_atomic(&path, stamped.as_bytes()))?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(json_with_etag(
        json!({ "markdown": stamped }),
        &fsutil::etag_for_files(&[&path]),
    ))
}

async fn delete_resources(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    let path = fsutil::safe_join(&dir, "study/resources.md")?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    let manifest = fsutil::with_path_lock(&path, || -> Result<trash::UndoManifest, ApiError> {
        let mut tx =
            StagingTx::begin(&root, "library", "resources", &id, "resources", "Resources")?;
        tx.move_path(&format!("{id}/study/resources.md"))?;
        tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "course" }));
        Ok(tx.commit()?)
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        None,
    )))
}

// ------------------------------------------------------------------ Learning Records C/U/D

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RecordBody {
    title: String,
    markdown: String,
    date: String,
}

async fn create_record(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<RecordBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let title = body.title.trim();
    if title.is_empty() && body.markdown.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "record title or content is required".into(),
        ));
    }
    let records_dir = dir.join("study").join("records");
    fs::create_dir_all(&records_dir).map_err(|e| FsError::from_io(Some(&records_dir), e))?;

    let mut next_num = 1u32;
    if let Ok(entries) = fs::read_dir(&records_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(prefix) = name.split('-').next()
                && let Ok(n) = prefix.parse::<u32>()
            {
                next_num = next_num.max(n + 1);
            }
        }
    }
    let slug_src = if !title.is_empty() { title } else { "note" };
    let slug = slugify(slug_src);
    let rid = format!(
        "{next_num:04}-{}",
        if slug.is_empty() { "note" } else { &slug }
    );
    let path = fsutil::safe_join(&records_dir, &format!("{rid}.md"))?;
    let date = if body.date.trim().is_empty() {
        timeutil::today_date()
    } else {
        body.date.trim().to_owned()
    };
    let content = if body.markdown.trim().starts_with("# ") {
        body.markdown.clone()
    } else {
        format!("# {title}\nDate: {date}\n\n{}\n", body.markdown.trim())
    };
    let stamped = stamp_markdown(&content, &timeutil::now_iso());
    fsutil::write_atomic(&path, stamped.as_bytes())?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    let resolved_title = {
        let h = first_heading(&stamped);
        if h.is_empty() { rid.clone() } else { h }
    };
    Ok(json_with_etag(
        json!({ "id": rid, "title": resolved_title, "date": date, "markdown": stamped }),
        &fsutil::etag_for_files(&[&path]),
    ))
}

async fn update_record(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, rid)): Path<(String, String)>,
    payload: Result<Json<RecordBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&rid) || rid.starts_with('.') {
        return Err(ApiError::NotFound("record not found"));
    }
    let path = fsutil::safe_join(&dir, &format!("study/records/{rid}.md"))?;
    if !path.is_file() {
        return Err(ApiError::NotFound("record not found"));
    }
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let content = if !body.title.trim().is_empty() && !body.markdown.trim().starts_with("# ") {
        let date = if body.date.trim().is_empty() {
            timeutil::today_date()
        } else {
            body.date.trim().to_owned()
        };
        format!(
            "# {}\nDate: {date}\n\n{}\n",
            body.title.trim(),
            body.markdown.trim()
        )
    } else {
        body.markdown.clone()
    };
    let stamped = stamp_markdown(&content, &timeutil::now_iso());
    fsutil::with_path_lock(&path, || fsutil::write_atomic(&path, stamped.as_bytes()))?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    let resolved_title = {
        let h = first_heading(&stamped);
        if h.is_empty() { rid.clone() } else { h }
    };
    Ok(json_with_etag(
        json!({ "id": rid, "title": resolved_title, "date": body.date, "markdown": stamped }),
        &fsutil::etag_for_files(&[&path]),
    ))
}

async fn delete_record(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, rid)): Path<(String, String)>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&rid) || rid.starts_with('.') {
        return Err(ApiError::BadRequest("invalid record id".into()));
    }
    let path = fsutil::safe_join(&dir, &format!("study/records/{rid}.md"))?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    let manifest = fsutil::with_path_lock(&path, || -> Result<trash::UndoManifest, ApiError> {
        let mut tx = StagingTx::begin(&root, "library", "record", &id, &rid, &rid)?;
        tx.move_path(&format!("{id}/study/records/{rid}.md"))?;
        tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "course" }));
        Ok(tx.commit()?)
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        None,
    )))
}

// ------------------------------------------------------------------ Reference Sheets C/U/D

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ReferenceBody {
    slug: String,
    new_slug: Option<String>,
    title: String,
    lang: String,
    markdown: String,
}

async fn create_reference(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<ReferenceBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let course = state
        .library()
        .course(&id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let lang = if matches!(body.lang.as_str(), "fr" | "en") {
        body.lang.clone()
    } else {
        course.primary_language.clone()
    };
    let slug = if !body.slug.trim().is_empty() {
        slugify(body.slug.trim())
    } else if !body.title.trim().is_empty() {
        slugify(body.title.trim())
    } else {
        slugify(&first_heading(&body.markdown))
    };
    if slug.is_empty() || !fsutil::valid_name(&slug) {
        return Err(ApiError::BadRequest(
            "valid reference slug or title is required".into(),
        ));
    }
    let ref_dir = dir.join("study").join("reference");
    fs::create_dir_all(&ref_dir).map_err(|e| FsError::from_io(Some(&ref_dir), e))?;
    let file_name = format!("{slug}.{lang}.md");
    if fsutil::has_case_collision(&ref_dir, &file_name, None) {
        return Err(ApiError::Fs(FsError::CaseCollision(file_name)));
    }
    let path = fsutil::safe_join(&ref_dir, &file_name)?;
    let markdown = if body.markdown.trim().is_empty() {
        let heading = if body.title.trim().is_empty() {
            slug.as_str()
        } else {
            body.title.trim()
        };
        format!("# {heading}\n")
    } else {
        body.markdown.clone()
    };
    fsutil::write_atomic(&path, markdown.as_bytes())?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(json_with_etag(
        json!({ "slug": slug, "lang": lang, "markdown": markdown }),
        &fsutil::etag_for_files(&[&path]),
    ))
}

async fn update_reference(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, slug)): Path<(String, String)>,
    payload: Result<Json<ReferenceBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&slug) || slug.starts_with('.') {
        return Err(ApiError::NotFound("invalid reference slug"));
    }
    let course = state
        .library()
        .course(&id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let lang = if matches!(body.lang.as_str(), "fr" | "en") {
        body.lang.clone()
    } else {
        course.primary_language.clone()
    };
    let ref_dir = dir.join("study").join("reference");
    let mut path = fsutil::safe_join(&dir, &format!("study/reference/{slug}.{lang}.md"))?;
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;
    let mut final_slug = slug.clone();

    if let Some(raw_new) = body
        .new_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let next = slugify(raw_new);
        if next.is_empty() || !fsutil::valid_name(&next) {
            return Err(ApiError::BadRequest("invalid new reference slug".into()));
        }
        if next != slug {
            for l in ["fr", "en"] {
                let old_file = format!("{slug}.{l}.md");
                let new_file = format!("{next}.{l}.md");
                let old_p = fsutil::safe_join(&ref_dir, &old_file)?;
                if old_p.is_file() {
                    if fsutil::has_case_collision(&ref_dir, &new_file, Some(&old_file)) {
                        return Err(ApiError::Fs(FsError::CaseCollision(new_file)));
                    }
                    let new_p = fsutil::safe_join(&ref_dir, &new_file)?;
                    fsutil::rename_retry(&old_p, &new_p)?;
                }
            }
            final_slug = next;
            path = fsutil::safe_join(&ref_dir, &format!("{final_slug}.{lang}.md"))?;
        }
    }

    fsutil::with_path_lock(&path, || {
        fsutil::write_atomic(&path, body.markdown.as_bytes())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(json_with_etag(
        json!({ "slug": final_slug, "lang": lang, "markdown": body.markdown }),
        &fsutil::etag_for_files(&[&path]),
    ))
}

async fn delete_reference(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, slug)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&slug) || slug.starts_with('.') {
        return Err(ApiError::BadRequest("invalid reference slug".into()));
    }
    let ref_dir = dir.join("study").join("reference");
    let langs: Vec<&str> = if matches!(q.lang.as_str(), "fr" | "en") {
        vec![q.lang.as_str()]
    } else {
        vec!["fr", "en"]
    };
    let existing: Vec<String> = langs
        .into_iter()
        .filter_map(|l| {
            let rel = format!("{id}/study/reference/{slug}.{l}.md");
            fsutil::safe_join(&dir, &format!("study/reference/{slug}.{l}.md"))
                .ok()
                .filter(|p| p.is_file())
                .map(|_| rel)
        })
        .collect();
    if existing.is_empty() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    let manifest =
        fsutil::with_path_lock(&ref_dir, || -> Result<trash::UndoManifest, ApiError> {
            let mut tx = StagingTx::begin(&root, "library", "reference", &id, &slug, &slug)?;
            for rel in &existing {
                tx.move_path(rel)?;
            }
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "course" }));
            Ok(tx.commit()?)
        })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        None,
    )))
}

// ------------------------------------------------------------------ Digests D

async fn delete_digest(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (root, dir) = course_dir(&state, &id)?;
    let rel = q.path.trim().replace('\\', "/");
    if rel.is_empty() {
        return Err(ApiError::BadRequest(
            "path query parameter is required".into(),
        ));
    }
    fsutil::check_rel(&rel)?;
    let index_path = dir.join("study").join("digest").join("index.json");
    let md_rel = format!("{id}/study/digest/{rel}.md");
    let md_path = fsutil::safe_join(&root, &md_rel)?;

    let staged = fsutil::with_path_lock(
        &index_path,
        || -> Result<Option<trash::UndoManifest>, ApiError> {
            let mut index =
                fsutil::read_json::<Value>(&index_path)?.unwrap_or_else(|| json!({"files": {}}));
            let had_entry = index
                .get("files")
                .and_then(Value::as_object)
                .is_some_and(|m| m.contains_key(&rel));
            if !had_entry && !md_path.is_file() {
                return Ok(None);
            }
            let mut tx = StagingTx::begin(&root, "library", "digest", &id, &rel, &rel)?;
            tx.snapshot_file(&format!("{id}/study/digest/index.json"))?;
            if md_path.is_file() {
                tx.move_path(&md_rel)?;
            }
            if let Some(files) = index.get_mut("files").and_then(Value::as_object_mut) {
                files.remove(&rel);
                schema::stamp_schema(&mut index);
                fsutil::write_json_atomic(&index_path, &index)?;
            }
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "materials" }));
            Ok(Some(tx.commit()?))
        },
    )?;

    let Some(manifest) = staged else {
        return Ok(Json(DeleteResponse::idempotent()));
    };
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "materials" }));
    Ok(Json(DeleteResponse::staged(
        manifest.token,
        manifest.expires_at,
        None,
    )))
}

/// Detect PDFs recorded in `digest/index.json` or syllabus sources whose files disappeared on disk.
pub fn missing_course_files(course_dir: &StdPath) -> Vec<String> {
    let mut missing = BTreeSet::new();
    let study = course_dir.join("study");
    if let Ok(Some(doc)) = fsutil::read_json::<Value>(&study.join("digest/index.json"))
        && let Some(files) = doc.get("files").and_then(Value::as_object)
    {
        for rel in files.keys() {
            if fsutil::safe_join(course_dir, rel)
                .map(|p| !p.is_file())
                .unwrap_or(true)
            {
                missing.insert(rel.clone());
            }
        }
    }
    missing.into_iter().collect()
}
