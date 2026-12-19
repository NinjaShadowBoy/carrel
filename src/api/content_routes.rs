//! Routes for course content, lessons, diagrams, progress and threads.
//! Owned by the course-content wave; add routes here without editing api/mod.rs.

use crate::app::AppState;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post, put},
};

#[path = "content/course.rs"]
pub mod course;
#[path = "content/diagrams.rs"]
mod diagrams;
#[path = "content/interactions.rs"]
pub mod interactions;
#[path = "content/support.rs"]
mod support;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/courses/{id}/materials", get(course::materials))
        .route("/courses/{id}/digests", get(course::digests))
        .route(
            "/courses/{id}/files",
            get(course::files)
                .post(course::upload_files)
                .layer(DefaultBodyLimit::max(64 << 20)),
        )
        .route("/courses/{id}/records", get(course::records))
        .route("/courses/{id}/glossary", get(course::glossary))
        .route("/courses/{id}/resources", get(course::resources))
        .route("/courses/{id}/reference", get(course::reference_list))
        .route("/courses/{id}/reference/{slug}", get(course::reference))
        .route("/courses/{id}/search", get(course::search))
        .route("/courses/{id}/lessons/{lid}/asset", get(diagrams::asset))
        .route(
            "/courses/{id}/lessons/{lid}/diagrams/{name}/variants",
            get(diagrams::variants),
        )
        .route(
            "/courses/{id}/lessons/{lid}/diagrams/{name}/redraw",
            post(diagrams::post_redraw),
        )
        .route(
            "/courses/{id}/lessons/{lid}/diagrams/{name}/drill",
            post(diagrams::post_drill),
        )
        .route(
            "/courses/{id}/lessons/{lid}/diagrams/{name}/active",
            put(diagrams::put_active),
        )
        .route(
            "/courses/{id}/lessons/{lid}/diagrams/{name}/variants/{vid}",
            delete(diagrams::delete_variant),
        )
        .route("/courses/{id}/diagrams/cache", put(diagrams::put_cache))
        .route(
            "/courses/{id}/lessons/{lid}/progress",
            put(interactions::put_progress),
        )
        .route("/courses/{id}/skipped", put(interactions::put_skipped))
        .route(
            "/courses/{id}/lessons/{lid}/threads",
            post(interactions::post_thread),
        )
        .route(
            "/courses/{id}/lessons/{lid}/threads/{tid}/messages",
            post(interactions::post_message),
        )
        .route(
            "/courses/{id}/lessons/{lid}/threads/{tid}",
            put(interactions::put_thread).delete(interactions::delete_thread),
        )
        .route(
            "/courses/{id}/lessons/{lid}/tutor",
            delete(interactions::delete_tutor),
        )
        // SVG payloads are capped in the handler; leave room for JSON escaping.
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024))
}
