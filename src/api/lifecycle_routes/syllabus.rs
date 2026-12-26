//! Syllabus ordering and module update and delete.

use super::lessons::{rewrite_lesson_references, text_str};
use super::{DeleteQuery, DeleteResponse, course_dir};
use crate::api::event_hub::EventHub;
use crate::api::jobs::JobStore;
use crate::api::{ApiError, DependentRef, course_cards};
use crate::app::AppState;
use crate::{fsutil, schema, search, timeutil, tutor};
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub(super) struct ReorderModule {
    id: String,
    lessons: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReorderSyllabusBody {
    modules: Vec<ReorderModule>,
}

pub(super) async fn reorder_syllabus(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<ReorderSyllabusBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let syl_path = dir.join("study").join("syllabus.json");
    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
        let mut doc = fsutil::read_json::<Value>(&syl_path)?
            .ok_or(ApiError::NotFound("syllabus not found"))?;
        let Some(existing_modules) = doc.get("modules").and_then(Value::as_array) else {
            return Err(ApiError::BadRequest("syllabus has no modules array".into()));
        };

        let mut mod_map: BTreeMap<String, Value> = BTreeMap::new();
        let mut lesson_map: BTreeMap<String, Value> = BTreeMap::new();
        for m in existing_modules {
            let Some(mid) = m.get("id").and_then(Value::as_str) else {
                return Err(ApiError::BadRequest("existing module missing id".into()));
            };
            mod_map.insert(mid.to_owned(), m.clone());
            if let Some(lessons) = m.get("lessons").and_then(Value::as_array) {
                for l in lessons {
                    let Some(lid) = l.get("id").and_then(Value::as_str) else {
                        return Err(ApiError::BadRequest("existing lesson missing id".into()));
                    };
                    lesson_map.insert(lid.to_owned(), l.clone());
                }
            }
        }

        let mut seen_mods: BTreeSet<String> = BTreeSet::new();
        let mut seen_lessons: BTreeSet<String> = BTreeSet::new();
        let mut rebuilt: Vec<Value> = Vec::with_capacity(body.modules.len());

        for req_mod in &body.modules {
            if !seen_mods.insert(req_mod.id.clone()) {
                return Err(ApiError::BadRequest(format!(
                    "duplicate module id: {}",
                    req_mod.id
                )));
            }
            let Some(mut mod_val) = mod_map.remove(&req_mod.id) else {
                return Err(ApiError::BadRequest(format!(
                    "unknown module id: {}",
                    req_mod.id
                )));
            };
            let mut new_lessons: Vec<Value> = Vec::with_capacity(req_mod.lessons.len());
            for lid in &req_mod.lessons {
                if !seen_lessons.insert(lid.clone()) {
                    return Err(ApiError::BadRequest(format!("duplicate lesson id: {lid}")));
                }
                let Some(lesson_val) = lesson_map.remove(lid) else {
                    return Err(ApiError::BadRequest(format!("unknown lesson id: {lid}")));
                };
                new_lessons.push(lesson_val);
            }
            mod_val["lessons"] = Value::Array(new_lessons);
            rebuilt.push(mod_val);
        }

        if let Some(missing_mod) = mod_map.keys().next() {
            return Err(ApiError::BadRequest(format!(
                "missing module id: {missing_mod}"
            )));
        }
        if let Some(missing_lesson) = lesson_map.keys().next() {
            return Err(ApiError::BadRequest(format!(
                "missing lesson id: {missing_lesson}"
            )));
        }

        doc["modules"] = Value::Array(rebuilt);
        doc["updated"] = Value::String(timeutil::now_iso());
        schema::stamp_schema(&mut doc);
        fsutil::write_json_atomic(&syl_path, &doc)?;
        Ok(())
    })?;

    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct UpdateModuleBody {
    title: Value,
}

pub(super) async fn update_module(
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
    course_cards::enrich_detail(&state, &mut detail, &store);
    Ok(Json(detail).into_response())
}

pub(super) async fn delete_module(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, mid)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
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

    for job in store.active_for_course(&id) {
        if let Some(lid) = job.params.get("lesson").and_then(Value::as_str)
            && lesson_ids.iter().any(|target| target == lid)
        {
            let _ = store.cancel_by_id(&job.id, &hub);
        }
    }

    fsutil::with_path_lock(&syl_path, || -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&syl_path);
        for lid in &lesson_ids {
            if let Ok(lesson_dir) = fsutil::safe_join(&dir, &format!("study/lessons/{lid}"))
                && lesson_dir.is_dir()
            {
                let _ = fsutil::remove_dir_all_retry(&lesson_dir);
            }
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
        Ok(())
    })?;

    for lid in &lesson_ids {
        let _ = tutor::delete(&tutor::key(&dir, lid));
    }
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
    Ok(Json(DeleteResponse::permanent(Some(deps.len()))))
}
