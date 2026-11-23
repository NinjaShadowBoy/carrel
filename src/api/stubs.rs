use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

// Placeholders only: the Vue app calls these at boot, but this slice has no jobs, imports, changelog or SSE.
pub async fn jobs() -> Json<Value> {
    Json(json!([]))
}

pub async fn imports_pending() -> Json<Value> {
    Json(json!([]))
}

pub async fn changelog() -> Json<Value> {
    Json(json!({ "markdown": "" }))
}

pub async fn events() -> Response {
    (
        StatusCode::NO_CONTENT,
        [(header::CONTENT_TYPE, "text/event-stream")],
    )
        .into_response()
}
