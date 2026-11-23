//! `GET /api/usage` — token/cost sums.

use super::jobs::JobUsage;
use axum::Json;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct UsageSummary {
    pub total: JobUsage,
    pub by_course: BTreeMap<String, JobUsage>,
    pub by_provider: BTreeMap<String, JobUsage>,
    pub by_type: BTreeMap<String, JobUsage>,
}

pub async fn summary() -> Json<UsageSummary> {
    // shortcut: zeroed until the in-process executor records usage; upgrade when
    // a provider-backed executor reports token counts.
    Json(UsageSummary {
        total: JobUsage::default(),
        by_course: BTreeMap::new(),
        by_provider: BTreeMap::new(),
        by_type: BTreeMap::new(),
    })
}
