use crate::{api::ApiError, app::AppState};
use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};

pub async fn detail(
    State(state): State<AppState>,
    Path((id, lid)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    state
        .lesson_detail(&id, &lid)?
        .map(Json)
        .ok_or(ApiError::NotFound("unknown lesson"))
}
