//! GitHub Copilot CLI JSON output.

use super::event::{add_opt, as_i64, decode_json_line, error_message_from_value, push_log};
use super::text::{clip, extract_json};
use super::tool::opencode_tool_summary;
use super::{Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct CopilotParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    final_text: String,
    error: Option<String>,
    session: String,
    model: String,
    usage: Usage,
}

impl CopilotParser {
    pub(super) fn new(strip: Vec<String>) -> Self {
        Self {
            strip,
            ..Self::default()
        }
    }
}

pub(super) fn copilot_tool_name(name: &str) -> &str {
    match name {
        "view" => "read",
        "create" => "write",
        "edit" | "str_replace" => "edit",
        "bash" | "powershell" | "shell" => "bash",
        "glob" => "glob",
        "grep" | "rg" => "grep",
        "web_fetch" => "webfetch",
        "web_search" => "websearch",
        "update_todo" => "todowrite",
        other => other,
    }
}

impl Parser for CopilotParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        let data = ev.get("data");
        if let Some(sid) = ev
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                data.and_then(|d| d.get("sessionId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
        {
            self.session = sid.to_owned();
        }
        if let Some(m) = data
            .and_then(|d| d.get("model"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.model = m.to_owned();
        }
        let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "assistant.message" => {
                add_opt(&mut self.usage.llm_trips, 1);
                if let Some(content) = data.and_then(|d| d.get("content")).and_then(Value::as_str) {
                    let trimmed = content.trim();
                    if !trimmed.is_empty() {
                        self.final_text = trimmed.to_owned();
                        push_log(&mut self.logs, "text", &clip(trimmed, MAX_LOG_CHARS));
                    }
                }
            }
            "tool.execution_start" => {
                let tool = data
                    .and_then(|d| d.get("toolName"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let args = data.and_then(|d| d.get("arguments"));
                if tool == "report_intent" {
                    if let Some(intent) = args.and_then(|a| a.get("intent")).and_then(Value::as_str)
                    {
                        push_log(&mut self.logs, "info", intent);
                    }
                    return;
                }
                add_opt(&mut self.usage.tool_calls, 1);
                push_log(
                    &mut self.logs,
                    "tool",
                    &opencode_tool_summary(copilot_tool_name(tool), args, &self.strip),
                );
            }
            "result" => {
                if let Some(code) = as_i64(ev.get("exitCode"))
                    && code != 0
                    && self.error.is_none()
                {
                    self.error = Some(format!("copilot exited with code {code}"));
                }
            }
            other if other.ends_with("error") => {
                let mut msg = error_message_from_value(data);
                if msg.is_empty() {
                    msg = error_message_from_value(Some(&ev));
                }
                if msg.is_empty() {
                    msg = "Copilot error".to_owned();
                }
                self.error = Some(format!("copilot: {}", clip(&msg, 500)));
                push_log(&mut self.logs, "error", &clip(&msg, 500));
            }
            _ => {}
        }
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn finish(self: Box<Self>) -> StreamResult {
        let structured = extract_json(&self.final_text);
        let error = if self.error.is_some() {
            self.error
        } else if self.final_text.is_empty() {
            Some("copilot ended without an answer".to_owned())
        } else {
            None
        };
        StreamResult {
            text: self.final_text,
            structured,
            session: self.session,
            model: self.model,
            usage: (!self.usage.is_empty()).then_some(self.usage),
            usage_by_model: BTreeMap::new(),
            error,
        }
    }
}
