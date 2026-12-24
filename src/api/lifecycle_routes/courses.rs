//! Course deletion and drift repair.

use super::{DeleteQuery, DeleteResponse, course_dir};
use crate::api::event_hub::EventHub;
use crate::api::jobs::JobStore;
use crate::api::{ApiError, DependentRef};
use crate::app::AppState;
use crate::{fsutil, schema, search};
use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path as StdPath, PathBuf};
use std::sync::Arc;

pub(super) fn course_dependents(
    course_dir: &StdPath,
    course_id: &str,
    store: &JobStore,
) -> Vec<DependentRef> {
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

pub(super) async fn delete_course(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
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

    store.cancel_for_course(&id, &hub);
    search::invalidate(&dir);

    fsutil::with_path_lock(&study.join("course.json"), || -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&study.join("course.json"));
        let _ = fsutil::backup_file(&study.join("syllabus.json"));
        let _ = fsutil::backup_file(&study.join("glossary.json"));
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
pub(super) async fn repair_course(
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
