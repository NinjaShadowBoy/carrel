//! `GET /api/changelog` — version plus CHANGELOG markdown.

use crate::app::AppState;
use axum::{Json, extract::State};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Changelog {
    pub version: String,
    pub markdown: String,
}

pub async fn get(State(state): State<AppState>) -> Json<Changelog> {
    // shortcut: no embedded changelog asset in this crate yet; upgrade when the
    // frontend contract needs the real markdown.
    Json(Changelog {
        version: state.version.clone(),
        markdown: String::new(),
    })
}
