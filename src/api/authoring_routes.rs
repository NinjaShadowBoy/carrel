//! Routes for course creation/editing, file roles and digest generation.
//! Owned by the course-authoring wave; add routes here without editing api/mod.rs.

use crate::app::AppState;
use axum::{
    Router,
    routing::{get, post, put},
};

#[path = "authoring/courses.rs"]
mod courses;
#[path = "authoring/jobs.rs"]
mod jobs;
#[path = "authoring/materials.rs"]
mod materials;
#[path = "authoring/store.rs"]
mod store;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/courses/candidates", get(courses::candidates))
        .route("/courses", post(courses::post))
        .route("/courses/{id}", put(courses::put))
        .route("/icons/generate", post(jobs::generate_icon))
        .route("/ai/polish", post(jobs::polish_text))
        .route("/courses/{id}/files/role", put(materials::put_role))
        .route("/courses/{id}/digests", post(jobs::post_digests))
}
