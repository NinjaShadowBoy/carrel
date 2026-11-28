use crate::{
    api::{
        ApiError,
        event_hub::EventHub,
        http_util::{self, DEVICE_COOKIE},
        listener::RequestTrust,
    },
    app::AppState,
    fsutil,
    remote::RemoteState,
};
use axum::{
    extract::{Extension, Path, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// A paired guest studies with their own progress; the PC owner is `""`.
/// Callers without a trusted peer pass an empty IP and keep the last one.
pub(crate) fn learner_from_request(
    headers: &HeaderMap,
    remote: &RemoteState,
    client_ip: &str,
) -> String {
    http_util::cookie_value(headers, DEVICE_COOKIE)
        .and_then(|cookie| remote.authenticate(&cookie, client_ip))
        .filter(|device| device.is_guest())
        .and_then(|device| device.learner)
        .unwrap_or_default()
}

pub(crate) fn request_learner(
    headers: &HeaderMap,
    remote: &RemoteState,
    trust: Option<&Extension<RequestTrust>>,
) -> String {
    let client_ip = trust.map_or("", |Extension(trust)| trust.client_ip.as_str());
    learner_from_request(headers, remote, client_ip)
}

pub async fn detail(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let learner = request_learner(&headers, &remote, trust.as_ref());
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
        .lesson_detail(&id, &lid, &learner)?
        .ok_or(ApiError::NotFound("unknown lesson"))?;
    let course_dir = fsutil::safe_join(std::path::Path::new(&state.library_root_display()), &id)?;
    let concepts =
        super::lesson_detail::concepts_for_learner(&course_dir, &id, &lid, &detail.meta, &learner);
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
    let lesson_dir = fsutil::safe_join(&course_dir.join("study").join("lessons"), &lid)?;
    Ok(super::json_with_etag(
        detail,
        &super::lifecycle_routes::lesson_etag(&lesson_dir),
    ))
}
