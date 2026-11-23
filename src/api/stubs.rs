use axum::Json;
use serde_json::{Value, json};

// Placeholder only: the Vue app calls this at boot, but package imports are not ported yet.
pub async fn imports_pending() -> Json<Value> {
    Json(json!([]))
}
