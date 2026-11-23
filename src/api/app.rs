use crate::app::AppState;
use crate::config::Config;
use axum::body::Bytes;
use axum::{Json, extract::State, response::IntoResponse};

pub async fn info(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.info())
}

pub async fn put_settings(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<crate::model::AppInfo>, crate::api::ApiError> {
    Config::update_settings(&body).map_err(|e| crate::api::ApiError::BadRequest(e.to_string()))?;
    Ok(Json(state.info()))
}
