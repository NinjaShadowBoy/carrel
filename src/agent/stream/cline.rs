//! Cline `--json` output.

use super::event::{add_opt, as_i64, decode_json_line, error_message_from_value, push_log};
use super::text::{clip, extract_json};
use super::tool::opencode_tool_summary;
use super::{Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct ClineParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    cur: String,
    last: String,
    result: String,
    done: bool,
    error: Option<String>,
    session: String,
    model: String,
    usage: Usage,
}

impl ClineParser {
    pub(super) fn new(strip: Vec<String>) -> Self {
        Self {
            strip,
            ..Self::default()
        }
    }
}

pub(super) fn cline_tool_name(name: &str) -> &str {
    match name {
        "read_file" | "read_files" => "read",
        "write_to_file" | "write_file" => "write",
        "replace_in_file" | "edit_file" | "apply_patch" => "edit",
        "execute_command" | "run_commands" | "bash" => "bash",
        "search_files" | "grep" => "grep",
        "list_files" => "list",
        "glob" => "glob",
        "web_fetch" | "fetch_web_content" => "webfetch",
        "web_search" => "websearch",
        other => other,
    }
}

impl ClineParser {
    fn fail(&mut self, msg: &str) {
        let cleaned = strip_ansi(msg);
        let msg = if cleaned.trim().is_empty() {
            "Cline error"
        } else {
            cleaned.trim()
        };
        if self.error.is_none() {
            self.error = Some(format!("cline: {}", clip(msg, 500)));
            push_log(&mut self.logs, "error", &clip(msg, 500));
        }
    }
}

impl Parser for ClineParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        if let Some(sid) = ev.get("sessionId").and_then(Value::as_str)
            && !sid.is_empty()
        {
            self.session = sid.to_owned();
        }
        if let Some(mid) = ev.get("modelId").and_then(Value::as_str)
            && !mid.is_empty()
        {
            self.model = mid.to_owned();
        }
        let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "agent_event" => {
                let Some(e) = ev.get("event") else {
                    return;
                };
                let et = e.get("type").and_then(Value::as_str).unwrap_or("");
                let ct = e.get("contentType").and_then(Value::as_str).unwrap_or("");
                match (et, ct) {
                    ("content_start", "text") => {
                        if let Some(t) = e.get("text").and_then(Value::as_str) {
                            self.cur.push_str(t);
                        }
                    }
                    ("content_end", "text") => {
                        let mut t = e
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned();
                        if t.is_empty() {
                            t = self.cur.trim().to_owned();
                        }
                        self.cur.clear();
                        if !t.is_empty() {
                            self.last = t.clone();
                            push_log(&mut self.logs, "text", &clip(&t, MAX_LOG_CHARS));
                        }
                    }
                    ("content_start", "tool") => {
                        add_opt(&mut self.usage.tool_calls, 1);
                        let tname = e.get("toolName").and_then(Value::as_str).unwrap_or("");
                        push_log(
                            &mut self.logs,
                            "tool",
                            &opencode_tool_summary(
                                cline_tool_name(tname),
                                e.get("input"),
                                &self.strip,
                            ),
                        );
                    }
                    ("content_end", "tool") => {
                        let msg = error_message_from_value(e.get("error"));
                        if !msg.is_empty() {
                            let tname = e.get("toolName").and_then(Value::as_str).unwrap_or("");
                            push_log(
                                &mut self.logs,
                                "info",
                                &clip(&format!("{tname} failed: {msg}"), 300),
                            );
                        }
                    }
                    ("error", _) => {
                        let mut msg = error_message_from_value(e.get("error"));
                        if msg.is_empty() {
                            msg = e
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                        }
                        self.fail(&msg);
                    }
                    _ => {}
                }
            }
            "run_result" => {
                self.done = true;
                if let Some(t) = ev.get("text").and_then(Value::as_str) {
                    self.result = t.trim().to_owned();
                }
                if let Some(iters) = as_i64(ev.get("iterations"))
                    && iters > 0
                {
                    self.usage.llm_trips = Some(iters);
                    self.usage.turns = Some(iters);
                }
                if ev.get("finishReason").and_then(Value::as_str) == Some("error") {
                    let msg = self.result.clone();
                    self.fail(&msg);
                }
            }
            "run_aborted" => {
                let m = ev.get("message").and_then(Value::as_str).unwrap_or("");
                self.fail(&format!("run aborted: {m}"));
            }
            "error" => {
                let m = ev.get("message").and_then(Value::as_str).unwrap_or("");
                self.fail(m);
            }
            _ => {}
        }
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn finish(self: Box<Self>) -> StreamResult {
        let mut text = self.last;
        let cur_trimmed = self.cur.trim();
        if !cur_trimmed.is_empty() {
            text = cur_trimmed.to_owned();
        }
        if text.is_empty() {
            text = self.result;
        }
        let structured = extract_json(&text);
        let error = if self.error.is_some() {
            self.error
        } else if !self.done && text.is_empty() {
            Some("cline ended without an answer".to_owned())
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
