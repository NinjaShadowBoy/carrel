//! Full CRUD lifecycle routes (create/update/delete), dependency checks,
//! pre-delete `.carrel-backups/` snapshots, and drift repair.

use super::ApiError;
use crate::{
    app::AppState,
    fsutil::{self},
};
use axum::{
    Router,
    routing::{delete, post, put},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

mod courses;
mod digests;
mod documents;
mod glossary;
mod lessons;
mod syllabus;

pub use courses::missing_course_files;
use courses::{delete_course, repair_course};
use digests::delete_digest;
use documents::{
    create_record, create_reference, delete_record, delete_reference, delete_resources,
    update_record, update_reference, update_resources,
};
use glossary::{create_glossary_term, delete_glossary_term, update_glossary_term};
use lessons::{create_lesson, delete_lesson, update_lesson};
use syllabus::{delete_module, reorder_syllabus, update_module};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/courses/{id}", delete(delete_course))
        .route("/courses/{id}/repair", post(repair_course))
        .route("/courses/{id}/lessons", post(create_lesson))
        .route(
            "/courses/{id}/lessons/{lid}",
            put(update_lesson).delete(delete_lesson),
        )
        .route("/courses/{id}/syllabus/order", put(reorder_syllabus))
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
    pub removed_dependents: Option<usize>,
}

impl DeleteResponse {
    pub fn idempotent() -> Self {
        Self {
            ok: true,
            already_deleted: Some(true),
            removed_dependents: None,
        }
    }

    pub fn permanent(removed_dependents: Option<usize>) -> Self {
        Self {
            ok: true,
            already_deleted: None,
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
