use super::types::Attempt;
use serde_json::json;

pub fn build_summary(attempts: &[Attempt]) -> serde_json::Value {
    json!({
        "attempts": attempts,
        "total_attempts": attempts.len(),
        "total": attempts.len(),
    })
}
