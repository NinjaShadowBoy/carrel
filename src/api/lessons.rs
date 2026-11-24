use crate::{
    api::{
        ApiError, event_hub::EventHub, remote_domain::RemoteState, remote_routes::DEVICE_COOKIE,
    },
    app::AppState,
    fsutil,
};
use axum::{
    Json,
    extract::{Extension, Path, State},
    http::{HeaderMap, header},
    response::IntoResponse,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// A paired guest studies with their own progress; the PC owner is `""`.
pub(crate) fn learner_from_request(headers: &HeaderMap, remote: &RemoteState) -> String {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| {
            raw.split(';')
                .filter_map(|part| part.trim().split_once('='))
                .find_map(|(key, value)| (key == DEVICE_COOKIE).then_some(value.trim()))
        })
        .and_then(|cookie| remote.authenticate(cookie, ""))
        .filter(|device| device.is_guest())
        .and_then(|device| device.learner)
        .unwrap_or_default()
}

pub async fn detail(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    Path((id, lid)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let learner = learner_from_request(&headers, &remote);
    let (progress, changed) = state.mark_lesson_opened(&id, &lid, &learner)?;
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
    let concepts = super::lesson_detail::concepts(&course_dir, &lid, &detail.meta);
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
    Ok(Json(detail))
}
