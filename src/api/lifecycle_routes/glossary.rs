//! Glossary term create, update and delete.

use super::lessons::text_str;
use super::{DeleteResponse, course_dir, slugify};
use crate::api::ApiError;
use crate::api::event_hub::EventHub;
use crate::app::AppState;
use crate::{fsutil, schema, search, timeutil};
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct GlossaryTermBody {
    id: String,
    term: Value,
    definition: Value,
    lessons: Option<Vec<String>>,
    source: Option<String>,
}

pub(super) async fn create_glossary_term(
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
            "lessons": body.lessons.unwrap_or_default(),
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
    Ok(Json(created).into_response())
}

pub(super) async fn update_glossary_term(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, tid)): Path<(String, String)>,
    payload: Result<Json<GlossaryTermBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let path = dir.join("study").join("glossary.json");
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
        if let Some(lessons) = &body.lessons {
            entry["lessons"] = json!(lessons);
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
    Ok(Json(updated).into_response())
}

pub(super) async fn delete_glossary_term(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, tid)): Path<(String, String)>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let path = dir.join("study").join("glossary.json");
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }

    let removed = fsutil::with_path_lock(&path, || -> Result<bool, ApiError> {
        let Some(mut doc) = fsutil::read_json::<Value>(&path)? else {
            return Ok(false);
        };
        let Some(terms) = doc.get_mut("terms").and_then(Value::as_array_mut) else {
            return Ok(false);
        };
        let Some(pos) = terms
            .iter()
            .position(|t| t.get("id").and_then(Value::as_str) == Some(tid.as_str()))
        else {
            return Ok(false);
        };
        let _ = fsutil::backup_file(&path);
        terms.remove(pos);
        doc["updated"] = Value::String(timeutil::now_iso());
        schema::stamp_schema(&mut doc);
        fsutil::write_json_atomic(&path, &doc)?;
        Ok(true)
    })?;

    if !removed {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "glossary" }));
    Ok(Json(DeleteResponse::permanent(None)))
}
