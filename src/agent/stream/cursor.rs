//! Cursor agent `stream-json` output.

use super::event::{add_opt, as_i64, decode_json_line, push_log};
use super::text::{clip, extract_json};
use super::tool::opencode_tool_summary;
use super::{Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct CursorParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    last: String,
    result: String,
    done: bool,
    error: Option<String>,
    session: String,
    model: String,
    usage: Usage,
}

impl CursorParser {
    pub(super) fn new(strip: Vec<String>) -> Self {
        Self {
            strip,
            ..Self::default()
        }
    }
}

pub(super) fn cursor_tool_name(key: &str) -> String {
    match key {
        "readToolCall" => "read".to_owned(),
        "writeToolCall" => "write".to_owned(),
        "editToolCall" => "edit".to_owned(),
        "shellToolCall" => "bash".to_owned(),
        "grepToolCall" => "grep".to_owned(),
        "globToolCall" => "glob".to_owned(),
        "lsToolCall" => "list".to_owned(),
        "webSearchToolCall" => "websearch".to_owned(),
        "webFetchToolCall" => "webfetch".to_owned(),
        "todoToolCall" | "updateTodosToolCall" => "todowrite".to_owned(),
        other => other.trim_end_matches("ToolCall").to_owned(),
    }
}

impl Parser for CursorParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        if let Some(sid) = ev.get("session_id").and_then(Value::as_str)
            && !sid.is_empty()
        {
            self.session = sid.to_owned();
        }
        if let Some(m) = ev.get("model").and_then(Value::as_str)
            && !m.is_empty()
        {
            self.model = m.to_owned();
        }
        let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "assistant" => {
                add_opt(&mut self.usage.llm_trips, 1);
                let mut sb = String::new();
                if let Some(items) = ev
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for c in items {
                        let ct = c.get("type").and_then(Value::as_str).unwrap_or("");
                        if (ct.is_empty() || ct == "text")
                            && let Some(t) = c.get("text").and_then(Value::as_str)
                        {
                            sb.push_str(t);
                        }
                    }
                }
                let trimmed = sb.trim();
                if !trimmed.is_empty() {
                    self.last = trimmed.to_owned();
                    push_log(&mut self.logs, "text", &clip(trimmed, MAX_LOG_CHARS));
                }
            }
            "tool_call" => {
                if ev.get("subtype").and_then(Value::as_str) != Some("started") {
                    return;
                }
                add_opt(&mut self.usage.tool_calls, 1);
                if let Some(tc) = ev.get("tool_call").and_then(Value::as_object) {
                    for (key, raw) in tc {
                        if key != "function" && !key.ends_with("ToolCall") {
                            continue;
                        }
                        if key == "function" {
                            let name = raw.get("name").and_then(Value::as_str).unwrap_or("");
                            let args_val = match raw.get("arguments") {
                                Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok(),
                                other => other.cloned(),
                            };
                            push_log(
                                &mut self.logs,
                                "tool",
                                &opencode_tool_summary(name, args_val.as_ref(), &self.strip),
                            );
                        } else {
                            let name = cursor_tool_name(key);
                            push_log(
                                &mut self.logs,
                                "tool",
                                &opencode_tool_summary(&name, raw.get("args"), &self.strip),
                            );
                        }
                    }
                }
            }
            "result" => {
                self.done = true;
                if let Some(r) = ev.get("result").and_then(Value::as_str) {
                    self.result = r.trim().to_owned();
                }
                if let Some(dms) = as_i64(ev.get("duration_ms"))
                    && dms > 0
                {
                    self.usage.duration_ms = Some(dms);
                }
                let is_err = ev.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                let subtype = ev.get("subtype").and_then(Value::as_str).unwrap_or("");
                if is_err || (!subtype.is_empty() && subtype != "success") {
                    let msg = if self.result.is_empty() {
                        subtype.to_owned()
                    } else {
                        self.result.clone()
                    };
                    let cleaned = strip_ansi(&msg);
                    self.error = Some(format!("cursor: {}", clip(&cleaned, 500)));
                    push_log(&mut self.logs, "error", &clip(&cleaned, 500));
                }
            }
            _ => {}
        }
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn finish(self: Box<Self>) -> StreamResult {
        let text = if self.last.is_empty() {
            self.result
        } else {
            self.last
        };
        let structured = extract_json(&text);
        let error = if self.error.is_some() {
            self.error
        } else if !self.done && text.is_empty() {
            Some("cursor ended without an answer".to_owned())
        } else {
            None
        };
        StreamResult {
            text,
            structured,
            session: self.session,
            model: self.model,
            usage: (!self.usage.is_empty()).then_some(self.usage),
            usage_by_model: BTreeMap::new(),
            error,
        }
    }
}
