//! Helpers for reading provider JSON events and recording log entries.

use super::text::clip;
use super::{ActivityDetail, ChecklistItem, Log};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::time::Instant;

pub(super) fn parse_checklist(items: Option<&Vec<Value>>) -> Option<Vec<ChecklistItem>> {
    let arr = items?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let text = item
            .get("content")
            .or_else(|| item.get("text"))
            .or_else(|| item.get("activeForm"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            continue;
        }
        let status = match item.get("status").and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => s.trim().to_owned(),
            _ => match item.get("completed").and_then(Value::as_bool) {
                Some(true) => "completed".to_owned(),
                _ => "pending".to_owned(),
            },
        };
        out.push(ChecklistItem {
            text: clip(text, 240),
            status,
        });
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn as_i64(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_i64).or_else(|| {
        value
            .and_then(Value::as_u64)
            .and_then(|n| i64::try_from(n).ok())
    })
}

pub(super) fn as_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

pub(super) fn add_opt(slot: &mut Option<i64>, delta: i64) {
    if delta != 0 {
        *slot = Some(slot.unwrap_or(0) + delta);
    }
}

pub(super) fn push_log(logs: &mut Vec<Log>, kind: &str, text: &str) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        logs.push(Log::new(kind, trimmed));
    }
}

pub(super) fn push_detail(logs: &mut Vec<Log>, kind: &str, text: &str, detail: ActivityDetail) {
    logs.push(Log::with_detail(kind, text.trim(), detail));
}

pub(super) fn decode_json_line(line: &str, logs: &mut Vec<Log>) -> Option<Value> {
    match serde_json::from_str::<Value>(line) {
        Ok(value) => Some(value),
        Err(_) => {
            let cleaned = strip_ansi(line);
            let trimmed = cleaned.trim();
            if !trimmed.is_empty() {
                push_log(logs, "info", &clip(trimmed, 300));
            }
            None
        }
    }
}

pub(super) fn error_message_from_value(value: Option<&Value>) -> String {
    let Some(val) = value else {
        return String::new();
    };
    match val {
        Value::String(s) => strip_ansi(s).trim().to_owned(),
        Value::Object(map) => {
            if let Some(msg) = map
                .get("data")
                .and_then(|d| d.get("message"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return strip_ansi(msg).trim().to_owned();
            }
            if let Some(msg) = map
                .get("message")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return strip_ansi(msg).trim().to_owned();
            }
            if let Some(err) = map.get("error") {
                let nested = error_message_from_value(Some(err));
                if !nested.is_empty() {
                    return nested;
                }
            }
            if let Some(name) = map
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return strip_ansi(name).trim().to_owned();
            }
            if let Some(kind) = map
                .get("type")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return strip_ansi(kind).trim().to_owned();
            }
            String::new()
        }
        _ => String::new(),
    }
}

pub(super) struct PendingTool {
    pub(super) name: String,
    pub(super) target: Option<String>,
    pub(super) summary: String,
    pub(super) started_at: Instant,
    pub(super) parent_call_id: Option<String>,
}

pub(super) fn tool_result_text(item: &Value) -> String {
    match item.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}
