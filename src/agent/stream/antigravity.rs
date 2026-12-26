//! Antigravity `stream-json` output.

use super::event::{add_opt, as_f64, as_i64, decode_json_line, error_message_from_value, push_log};
use super::text::{clip, extract_json};
use super::tool::{tool_summary, tool_target};
use super::{ActivityDetail, Log, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default)]
pub(super) struct AgyStepUsage {
    input: i64,
    output: i64,
    cache_read: i64,
    cache_write: i64,
    cached_output: i64,
}

#[derive(Default)]
pub(super) struct AntigravityParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    last_text: String,
    result: String,
    has_result: bool,
    structured: Option<Value>,
    error: Option<String>,
    session: String,
    usage: Usage,
    step_usage: HashMap<i64, AgyStepUsage>,
    tool_steps: HashSet<i64>,
}

impl AntigravityParser {
    pub(super) fn new(strip: Vec<String>) -> Self {
        Self {
            strip,
            ..Self::default()
        }
    }
}

impl AntigravityParser {
    fn set_step_usage(&mut self, step: i64, u: &Value) {
        let read = as_i64(u.get("cache_read_input_tokens")).unwrap_or(0)
            + as_i64(u.get("cached_input_tokens")).unwrap_or(0);
        let cached = as_i64(u.get("reasoning_output_tokens")).unwrap_or(0)
            + as_i64(u.get("cached_output_tokens")).unwrap_or(0);
        self.step_usage.insert(
            step,
            AgyStepUsage {
                input: as_i64(u.get("input_tokens")).unwrap_or(0),
                output: as_i64(u.get("output_tokens")).unwrap_or(0),
                cache_read: read,
                cache_write: as_i64(u.get("cache_write_input_tokens")).unwrap_or(0),
                cached_output: cached,
            },
        );
        self.usage.input_tokens = 0;
        self.usage.output_tokens = 0;
        self.usage.cache_read_tokens = None;
        self.usage.cache_write_tokens = None;
        self.usage.cached_output = None;
        for s in self.step_usage.values() {
            self.usage.input_tokens += s.input;
            self.usage.output_tokens += s.output;
            add_opt(&mut self.usage.cache_read_tokens, s.cache_read);
            add_opt(&mut self.usage.cache_write_tokens, s.cache_write);
            add_opt(&mut self.usage.cached_output, s.cached_output);
        }
    }
}

impl Parser for AntigravityParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        if let Some(cid) = ev.get("conversation_id").and_then(Value::as_str)
            && !cid.is_empty()
        {
            self.session = cid.to_owned();
        }
        let kind = ev.get("event").and_then(Value::as_str).unwrap_or("");
        match kind {
            "init" => {
                push_log(&mut self.logs, "info", "Antigravity session started");
            }
            "step_update" => {
                let Some(su) = ev.get("step_update") else {
                    return;
                };
                if let Some(cid) = su.get("conversation_id").and_then(Value::as_str)
                    && !cid.is_empty()
                {
                    self.session = cid.to_owned();
                }
                let step_index = as_i64(su.get("step_index")).unwrap_or(0);
                if let Some(u) = su.get("usage") {
                    self.set_step_usage(step_index, u);
                }
                let step_type = su.get("step_type").and_then(Value::as_str).unwrap_or("");
                let state = su.get("state").and_then(Value::as_str).unwrap_or("");
                if step_type == "tool" && state == "ACTIVE" && self.tool_steps.insert(step_index) {
                    add_opt(&mut self.usage.tool_calls, 1);
                }
                match step_type {
                    "thinking" | "thought" => {
                        if let Some(delta) = su
                            .get("text_delta")
                            .or_else(|| su.get("text"))
                            .and_then(Value::as_str)
                            && !delta.is_empty()
                        {
                            self.logs.push(Log::delta(
                                "thinking",
                                delta,
                                ActivityDetail::Thinking {
                                    delta: true,
                                    duration_ms: None,
                                },
                            ));
                        }
                    }
                    "agent_response" => {
                        if let Some(delta) = su.get("text_delta").and_then(Value::as_str)
                            && !delta.is_empty()
                        {
                            self.last_text.push_str(delta);
                            self.logs.push(Log::delta(
                                "text",
                                delta,
                                ActivityDetail::Text { delta: true },
                            ));
                        }
                    }
                    "tool" if state == "ACTIVE" => {
                        let tool_info = su.get("tool_info");
                        let info_name = tool_info
                            .and_then(|v| v.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let name = if !info_name.is_empty() {
                            info_name
                        } else {
                            su.get("tool_name").and_then(Value::as_str).unwrap_or("")
                        };
                        let params = tool_info.and_then(|v| v.get("parameters"));
                        let summary = tool_summary(name, params, &self.strip);
                        self.logs.push(Log::with_detail(
                            "tool",
                            &summary,
                            ActivityDetail::Tool {
                                call_id: format!("agy-{step_index}"),
                                name: name.to_owned(),
                                phase: "start".to_owned(),
                                target: tool_target(name, params, &self.strip),
                                exit_code: None,
                                duration_ms: None,
                                preview: None,
                                parent_call_id: None,
                            },
                        ));
                    }
                    _ => {}
                }
            }
            "result" => {
                if let Some(res) = ev.get("result") {
                    self.has_result = true;
                    if let Some(resp) = res.get("response").and_then(Value::as_str) {
                        self.result = resp.to_owned();
                    }
                    if let Some(so) = res.get("structured_output")
                        && !so.is_null()
                    {
                        self.structured = Some(so.clone());
                    }
                    if let Some(cid) = res.get("conversation_id").and_then(Value::as_str)
                        && !cid.is_empty()
                    {
                        self.session = cid.to_owned();
                    }
                    let num_turns = as_i64(res.get("num_turns")).unwrap_or(0);
                    let duration_sec = as_f64(res.get("duration_seconds")).unwrap_or(0.0);
                    if !self.usage.is_empty() {
                        self.usage.turns = (num_turns > 0).then_some(num_turns);
                        let trips = (self.step_usage.len() as i64).max(num_turns);
                        self.usage.llm_trips = (trips > 0).then_some(trips);
                        let dms = (duration_sec * 1000.0) as i64;
                        self.usage.duration_ms = (dms > 0).then_some(dms);
                    }
                    let status = res.get("status").and_then(Value::as_str).unwrap_or("");
                    if !status.is_empty() && status != "SUCCESS" {
                        let msg = res
                            .get("error")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .or_else(|| {
                                res.get("response")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                            })
                            .unwrap_or(status);
                        let cleaned = strip_ansi(msg);
                        self.error = Some(format!("antigravity: {}", clip(&cleaned, 500)));
                        push_log(&mut self.logs, "error", &clip(&cleaned, 500));
                    } else {
                        push_log(
                            &mut self.logs,
                            "info",
                            &format!("Finished in {num_turns} turns, {duration_sec:.0} s"),
                        );
                    }
                }
            }
            "error" => {
                let msg = error_message_from_value(ev.get("error"));
                let msg = if msg.is_empty() {
                    "antigravity error".to_owned()
                } else {
                    msg
                };
                self.error = Some(format!("antigravity: {}", clip(&msg, 500)));
                push_log(&mut self.logs, "error", &clip(&msg, 500));
            }
            _ => {}
        }
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn take_usage(&mut self) -> Option<Usage> {
        (!self.usage.is_empty()).then(|| self.usage.clone())
    }

    fn finish(self: Box<Self>) -> StreamResult {
        let text = if !self.has_result || self.result.is_empty() {
            self.last_text
        } else {
            self.result
        };
        let trimmed = text.trim().to_owned();
        let structured = self.structured.or_else(|| extract_json(&trimmed));
        let error = if !self.has_result && self.error.is_none() {
            Some("antigravity ended without a result".to_owned())
        } else {
            self.error
        };
        StreamResult {
            text: trimmed,
            structured,
            session: self.session,
            model: String::new(),
            usage: (!self.usage.is_empty()).then_some(self.usage),
            usage_by_model: BTreeMap::new(),
            error,
        }
    }
}
