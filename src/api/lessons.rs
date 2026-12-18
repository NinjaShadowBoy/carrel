use crate::{
    api::{ApiError, event_hub::EventHub},
    app::AppState,
    fsutil,
};
use axum::{
    Json,
    extract::{Extension, Path, State},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn detail(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, lid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let (progress, changed) = state.mark_lesson_opened(&id, &lid)?;
    if changed {
        hub.publish(json!({
            "type": "changed",
            "course": id,
            "what": "lesson",
            "id": lid,
        }));
    }
    let mut detail = state
        .lesson_detail(&id, &lid)?
        .ok_or(ApiError::NotFound("unknown lesson"))?;
    let course_dir = fsutil::safe_join(std::path::Path::new(&state.library_root_display()), &id)?;
    let concepts = super::lesson_detail::concepts(&course_dir, &id, &lid, &detail.meta);
    let problems = super::lesson_detail::problems(&course_dir, &lid);
    detail.concepts = concepts;
    detail.problems = problems;
    detail.progress = progress;
    detail.status = if detail
        .content
        .as_object()
        .is_some_and(|map| !map.is_empty())
    {
        match detail.progress.get("status").and_then(Value::as_str) {
            Some(status @ ("reading" | "done")) => status.to_owned(),
            _ => "ready".into(),
        }
    } else {
        "planned".into()
    };
    Ok(Json(detail).into_response())
}
