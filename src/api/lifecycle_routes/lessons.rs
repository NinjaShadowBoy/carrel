//! Lesson create, update and delete, including reference rewrites on rename.

use super::{DeleteQuery, DeleteResponse, course_dir, slugify};
use crate::api::event_hub::EventHub;
use crate::api::jobs::JobStore;
use crate::api::{ApiError, DependentRef};
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use crate::model::{LessonDetail, Module, Syllabus, SyllabusLesson};
use crate::{schema, search, timeutil, tutor};
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::Path as StdPath;
use std::sync::Arc;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct CreateLessonBody {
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

pub(super) fn text_str(v: &Value) -> String {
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

pub(super) async fn create_lesson(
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
        .lesson_detail(&id, &lid)?
        .ok_or(ApiError::NotFound("lesson not found after creation"))?;
    Ok(Json(detail).into_response())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct UpdateLessonBody {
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

pub(super) async fn update_lesson(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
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

    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let course = state
        .library()
        .course(&id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let now = timeutil::now_iso();
    let syl_path = dir.join("study").join("syllabus.json");
    let mut final_id = lid.clone();

    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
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

        // Keep syllabus.json in sync, including moving the lesson between modules.
        if let Some(mut syl_doc) = fsutil::read_json::<Value>(&syl_path)?
            && let Some(modules) = syl_doc.get_mut("modules").and_then(Value::as_array_mut)
        {
            let mut moved_entry: Option<Value> = None;
            let mut already_in_target = false;
            for module in modules.iter_mut() {
                let mod_id = module.get("id").and_then(Value::as_str).unwrap_or("");
                let is_target = body.module.as_deref() == Some(mod_id);
                if let Some(lessons) = module.get_mut("lessons").and_then(Value::as_array_mut)
                    && let Some(pos) = lessons.iter().position(|e| {
                        e.get("id").and_then(Value::as_str) == Some(final_id.as_str())
                    })
                {
                    let entry = &mut lessons[pos];
                    if let Some(title) = &body.title {
                        entry["title"] = title.clone();
                    }
                    if let Some(summary) = &body.summary {
                        entry["summary"] = summary.clone();
                    }
                    if let Some(concepts) = &body.concepts {
                        entry["concepts"] = json!(concepts);
                    }
                    if body.module.is_some() {
                        if is_target {
                            already_in_target = true;
                        } else {
                            moved_entry = Some(lessons.remove(pos));
                        }
                    }
                }
            }
            if let Some(target_mod) = body.module.as_deref()
                && !already_in_target
            {
                let entry = moved_entry.unwrap_or_else(|| {
                    json!({
                        "id": final_id,
                        "title": meta.get("title").cloned().unwrap_or_else(|| json!(final_id)),
                        "concepts": meta.get("concepts").cloned().unwrap_or_else(|| json!([])),
                    })
                });
                if let Some(target) = modules
                    .iter_mut()
                    .find(|m| m.get("id").and_then(Value::as_str) == Some(target_mod))
                {
                    let lessons = target
                        .as_object_mut()
                        .map(|o| {
                            o.entry("lessons")
                                .or_insert_with(|| Value::Array(Vec::new()))
                        })
                        .and_then(Value::as_array_mut);
                    if let Some(lessons) = lessons {
                        lessons.push(entry);
                    }
                } else {
                    modules.push(json!({
                        "id": target_mod,
                        "title": { "en": target_mod, "fr": target_mod },
                        "lessons": [entry],
                    }));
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
        .lesson_detail(&id, &final_id)?
        .ok_or(ApiError::NotFound("unknown lesson"))?;
    Ok(Json(detail).into_response())
}

/// Update or strip references to `old_lid` in syllabus.json, skipped.json, glossary.json, and exam/bank.json.
pub(super) fn rewrite_lesson_references(
    course_dir: &StdPath,
    old_lid: &str,
    new_lid: Option<&str>,
) -> Result<(), ApiError> {
    let study = course_dir.join("study");
    let now = timeutil::now_iso();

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

pub(super) fn lesson_dependents(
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

pub(super) async fn delete_lesson(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, lid)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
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

    for job in store.active_for_course(&id) {
        if job.params.get("lesson").and_then(Value::as_str) == Some(lid.as_str()) {
            let _ = store.cancel_by_id(&job.id, &hub);
        }
    }

    let syl_path = dir.join("study").join("syllabus.json");
    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&syl_path);
        let _ = fsutil::backup_file(&dir.join("study").join("glossary.json"));
        let _ = fsutil::backup_file(&lesson_dir.join("lesson.json"));
        if lesson_dir.is_dir() {
            fsutil::remove_dir_all_retry(&lesson_dir)?;
        }
        rewrite_lesson_references(&dir, &lid, None)?;
        Ok(())
    })?;

    let _ = tutor::delete(&tutor::key(&dir, &lid));
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    hub.publish(json!({ "type": "changed", "course": id, "what": "lesson", "id": lid }));
    hub.publish(json!({ "type": "changed", "course": id, "what": "glossary" }));
    Ok(Json(DeleteResponse::permanent(Some(deps.len()))))
}
