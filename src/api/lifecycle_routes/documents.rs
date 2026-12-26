//! Markdown study documents: resources, learning records and reference sheets.

use super::{DeleteQuery, DeleteResponse, course_dir, slugify, stamp_markdown};
use crate::api::ApiError;
use crate::api::event_hub::EventHub;
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use crate::library::first_heading;
use crate::timeutil;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct MarkdownBody {
    markdown: String,
}

pub(super) async fn update_resources(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<MarkdownBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let path = fsutil::safe_join(&dir, "study/resources.md")?;
    let Json(body) = payload.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let stamped = stamp_markdown(&body.markdown, &timeutil::now_iso());
    fsutil::with_path_lock(&path, || fsutil::write_atomic(&path, stamped.as_bytes()))?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(json!({ "markdown": stamped })).into_response())
}

pub(super) async fn delete_resources(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    let path = fsutil::safe_join(&dir, "study/resources.md")?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    fsutil::with_path_lock(&path, || -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&path);
        fsutil::remove_if_exists(&path)?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::permanent(None)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct RecordBody {
    title: String,
    markdown: String,
    date: String,
}

pub(super) async fn create_record(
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
    let slug_src = if !title.is_empty() { title } else { "note" };
    let slug = slugify(slug_src);

    let rid = fsutil::with_path_lock(&records_dir, || -> Result<String, ApiError> {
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
        let rid = format!(
            "{next_num:04}-{}",
            if slug.is_empty() { "note" } else { &slug }
        );
        let path = fsutil::safe_join(&records_dir, &format!("{rid}.md"))?;
        fsutil::write_atomic(&path, stamped.as_bytes())?;
        Ok(rid)
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    let resolved_title = {
        let h = first_heading(&stamped);
        if h.is_empty() { rid.clone() } else { h }
    };
    Ok(
        Json(json!({ "id": rid, "title": resolved_title, "date": date, "markdown": stamped }))
            .into_response(),
    )
}

pub(super) async fn update_record(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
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
    Ok(
        Json(json!({ "id": rid, "title": resolved_title, "date": body.date, "markdown": stamped }))
            .into_response(),
    )
}

pub(super) async fn delete_record(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, rid)): Path<(String, String)>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&rid) || rid.starts_with('.') {
        return Err(ApiError::BadRequest("invalid record id".into()));
    }
    let path = fsutil::safe_join(&dir, &format!("study/records/{rid}.md"))?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    fsutil::with_path_lock(&path, || -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&path);
        fsutil::remove_if_exists(&path)?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::permanent(None)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct ReferenceBody {
    slug: String,
    new_slug: Option<String>,
    title: String,
    lang: String,
    markdown: String,
}

pub(super) async fn create_reference(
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
    fsutil::with_path_lock(&ref_dir, || -> Result<(), ApiError> {
        fs::create_dir_all(&ref_dir).map_err(|e| FsError::from_io(Some(&ref_dir), e))?;
        let file_name = format!("{slug}.{lang}.md");
        if fsutil::has_case_collision(&ref_dir, &file_name, None) {
            return Err(ApiError::Fs(FsError::CaseCollision(file_name)));
        }
        let path = fsutil::safe_join(&ref_dir, &file_name)?;
        fsutil::write_atomic(&path, markdown.as_bytes())?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(json!({ "slug": slug, "lang": lang, "markdown": markdown })).into_response())
}

pub(super) async fn update_reference(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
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
    let mut final_slug = slug.clone();

    fsutil::with_path_lock(&ref_dir, || -> Result<(), ApiError> {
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
            }
        }
        let path = fsutil::safe_join(&ref_dir, &format!("{final_slug}.{lang}.md"))?;
        fsutil::write_atomic(&path, body.markdown.as_bytes())?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(
        Json(json!({ "slug": final_slug, "lang": lang, "markdown": body.markdown }))
            .into_response(),
    )
}

pub(super) async fn delete_reference(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, slug)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let (_root, dir) = course_dir(&state, &id)?;
    if !fsutil::valid_name(&slug) || slug.starts_with('.') {
        return Err(ApiError::BadRequest("invalid reference slug".into()));
    }
    let ref_dir = dir.join("study").join("reference");
    let langs: Vec<&str> = if matches!(q.lang.as_str(), "fr" | "en") {
        vec![q.lang.as_str()]
    } else {
        vec!["fr", "en"]
    };
    let existing: Vec<PathBuf> = langs
        .into_iter()
        .filter_map(|l| {
            fsutil::safe_join(&dir, &format!("study/reference/{slug}.{l}.md"))
                .ok()
                .filter(|p| p.is_file())
        })
        .collect();
    if existing.is_empty() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    fsutil::with_path_lock(&ref_dir, || -> Result<(), ApiError> {
        for p in &existing {
            let _ = fsutil::backup_file(p);
            fsutil::remove_if_exists(p)?;
        }
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "course" }));
    Ok(Json(DeleteResponse::permanent(None)))
}
