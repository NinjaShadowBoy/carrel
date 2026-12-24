//! Buffered JSON output from Qwen Code and Grok Build.

use super::event::push_log;
use super::text::{clip, extract_json};
use super::{Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;

#[derive(Default)]
pub(super) struct JsonAgentState {
    logs: Vec<Log>,
    text: String,
    session: String,
    model: String,
    usage: Usage,
    error: Option<String>,
}

pub(super) fn json_number(value: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_i64))
}

pub(super) fn parse_usage(value: &Value) -> Usage {
    Usage {
        input_tokens: json_number(value, &["input_tokens", "prompt_tokens", "prompt"]).unwrap_or(0),
        output_tokens: json_number(
            value,
            &[
                "output_tokens",
                "completion_tokens",
                "response",
                "candidates",
            ],
        )
        .unwrap_or(0),
        cache_read_tokens: json_number(
            value,
            &[
                "cache_read_input_tokens",
                "cached_tokens",
                "cached",
                "cache_read_tokens",
            ],
        ),
        cache_write_tokens: json_number(
            value,
            &["cache_creation_input_tokens", "cache_write_tokens"],
        ),
        ..Usage::default()
    }
}

pub(super) fn add_usage_values(target: &mut Usage, usage: &Usage) {
    target.input_tokens += usage.input_tokens;
    target.output_tokens += usage.output_tokens;
    if let Some(tokens) = usage.cache_read_tokens {
        *target.cache_read_tokens.get_or_insert(0) += tokens;
    }
    if let Some(tokens) = usage.cache_write_tokens {
        *target.cache_write_tokens.get_or_insert(0) += tokens;
    }
}

pub(super) fn absorb_usage(target: &mut Usage, value: &Value) {
    add_usage_values(target, &parse_usage(value));
}

/// Fold one Qwen/Grok JSON event into the running answer state.
pub(super) fn apply_json_event(value: &Value, state: &mut JsonAgentState) {
    if let Some(session) = value.get("session_id").and_then(Value::as_str) {
        state.session = session.to_owned();
    }
    if let Some(model) = value.get("model").and_then(Value::as_str) {
        state.model = model.to_owned();
    }
    match value.get("type").and_then(Value::as_str) {
        Some("assistant") => {
            let Some(message) = value.get("message") else {
                return;
            };
            if let Some(model) = message.get("model").and_then(Value::as_str) {
                state.model = model.to_owned();
            }
            if state.usage.is_empty()
                && let Some(usage) = message.get("usage")
            {
                absorb_usage(&mut state.usage, usage);
            }
            let Some(content) = message.get("content").and_then(Value::as_array) else {
                return;
            };
            for item in content {
                match item.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            state.text.push_str(text);
                        }
                    }
                    Some("tool_use") => {
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("tool");
                        push_log(&mut state.logs, "tool", &clip(name, 200));
                    }
                    _ => {}
                }
            }
        }
        Some("result") => {
            if let Some(result) = value.get("result").and_then(Value::as_str)
                && !result.trim().is_empty()
            {
                state.text = result.to_owned();
            }
            if let Some(usage) = value.get("usage") {
                let parsed = parse_usage(usage);
                if !parsed.is_empty() {
                    state.usage = parsed;
                }
            }
            if value.get("is_error").and_then(Value::as_bool) == Some(true) {
                let err_msg = value
                    .get("result")
                    .and_then(Value::as_str)
                    .filter(|message| !message.trim().is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        let items = value.get("errors").and_then(Value::as_array)?;
                        let parts: Vec<String> = items
                            .iter()
                            .filter_map(|item| {
                                item.as_str()
                                    .or_else(|| item.get("message").and_then(Value::as_str))
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_owned)
                            })
                            .collect();
                        (!parts.is_empty()).then(|| parts.join("; "))
                    })
                    .unwrap_or_else(|| "the CLI reported an error".to_owned());
                state.error = Some(err_msg);
            }
        }
        Some("message") => {
            let assistant = value
                .get("role")
                .and_then(Value::as_str)
                .is_none_or(|role| role == "assistant");
            if assistant && let Some(content) = value.get("content").and_then(Value::as_str) {
                state.text.push_str(content);
            }
        }
        Some("tool_use") => {
            let name = value.get("name").and_then(Value::as_str).unwrap_or("tool");
            push_log(&mut state.logs, "tool", &clip(name, 200));
        }
        Some("error") => {
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the CLI reported an error");
            state.error = Some(message.to_owned());
        }
        Some("init") => {}
        Some(_) => {}
        None => {
            // Single JSON result object (e.g. Grok `--output-format json`).
            if let Some(text) = value.get("text").and_then(Value::as_str) {
                state.text = text.to_owned();
            } else if let Some(response) = value.get("response").and_then(Value::as_str) {
                state.text = response.to_owned();
            }
            if let Some(session) = value.get("sessionId").and_then(Value::as_str) {
                state.session = session.to_owned();
            }
            if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("provider error");
                state.error = Some(message.to_owned());
            }
        }
    }
}

/// Buffered JSON output for Qwen Code (`--output-format json`) and Grok Build
/// (`--output-format json`): a single object, Qwen's message array, or
/// line-delimited stream-json events.
pub struct JsonAgentParser {
    label: &'static str,
    logs: Vec<Log>,
    raw: String,
}

impl JsonAgentParser {
    pub(super) fn new(label: &'static str) -> Self {
        Self {
            label,
            logs: Vec::new(),
            raw: String::new(),
        }
    }
}

impl Parser for JsonAgentParser {
    fn line(&mut self, line: &str) {
        let cleaned = strip_ansi(line);
        if cleaned.trim().is_empty() {
            return;
        }
        self.raw.push_str(&cleaned);
        self.raw.push('\n');
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn finish(mut self: Box<Self>) -> StreamResult {
        let raw = self.raw.trim().to_owned();
        let mut state = JsonAgentState::default();
        if raw.is_empty() {
            state.error = Some(format!("{} ended without output", self.label));
        } else if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            match value {
                Value::Array(items) => {
                    for item in &items {
                        apply_json_event(item, &mut state);
                    }
                }
                other => apply_json_event(&other, &mut state),
            }
        } else {
            for line in raw.lines() {
                match serde_json::from_str::<Value>(line) {
                    Ok(value) => apply_json_event(&value, &mut state),
                    Err(_) => {
                        state.text.push_str(line);
                        state.text.push('\n');
                    }
                }
            }
        }
        let text = state.text.trim().to_owned();
        if text.is_empty() && state.error.is_none() {
            state.error = Some(format!("{} ended without an answer", self.label));
        }
        if !text.is_empty() {
            push_log(&mut self.logs, "text", &clip(&text, MAX_LOG_CHARS));
        }
        self.logs.append(&mut state.logs);
        StreamResult {
            structured: extract_json(&text),
            text,
            session: state.session,
            model: state.model,
            usage: (!state.usage.is_empty()).then_some(state.usage),
            error: state.error,
            ..StreamResult::default()
        }
    }
}
