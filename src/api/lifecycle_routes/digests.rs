//! PDF digest deletion.

use super::{DeleteQuery, DeleteResponse, course_dir};
use crate::api::ApiError;
use crate::api::event_hub::EventHub;
use crate::app::AppState;
use crate::{fsutil, schema, search};
use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) async fn delete_digest(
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

    let removed = fsutil::with_path_lock(&index_path, || -> Result<bool, ApiError> {
        let mut index =
            fsutil::read_json::<Value>(&index_path)?.unwrap_or_else(|| json!({"files": {}}));
        let had_entry = index
            .get("files")
            .and_then(Value::as_object)
            .is_some_and(|m| m.contains_key(&rel));
        if !had_entry && !md_path.is_file() {
            return Ok(false);
        }
        let _ = fsutil::backup_file(&index_path);
        if md_path.is_file() {
            fsutil::remove_if_exists(&md_path)?;
        }
        if let Some(files) = index.get_mut("files").and_then(Value::as_object_mut) {
            files.remove(&rel);
            schema::stamp_schema(&mut index);
            fsutil::write_json_atomic(&index_path, &index)?;
        }
        Ok(true)
    })?;

    if !removed {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    search::invalidate(&dir);
    hub.publish(json!({ "type": "changed", "course": id, "what": "materials" }));
    Ok(Json(DeleteResponse::permanent(None)))
}
