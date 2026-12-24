//! OpenCode and Kilo `--format json` output.

use super::event::{
    add_opt, as_f64, as_i64, decode_json_line, error_message_from_value, parse_checklist,
    push_detail, push_log,
};
use super::text::{clip, extract_json, nonempty_preview, short_path};
use super::tool::{opencode_tool_summary, tool_target};
use super::{ActivityDetail, Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::detect::provider_name;
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

pub(super) struct OpenCodeParser {
    name: String,
    strip: Vec<String>,
    logs: Vec<Log>,
    step: String,
    final_text: String,
    finished: bool,
    error: Option<String>,
    session: String,
    model: String,
    usage: Usage,
    pending_usage: Option<Usage>,
    call_ids_counted: HashSet<String>,
    call_phases_emitted: HashSet<(String, String)>,
}

impl OpenCodeParser {
    pub(super) fn new(name: &str, strip: Vec<String>) -> Self {
        Self {
            name: name.to_owned(),
            strip,
            logs: Vec::new(),
            step: String::new(),
            final_text: String::new(),
            finished: false,
            error: None,
            session: String::new(),
            model: String::new(),
            usage: Usage::default(),
            pending_usage: None,
            call_ids_counted: HashSet::new(),
            call_phases_emitted: HashSet::new(),
        }
    }
}

pub(super) fn opencode_duration_ms(part: Option<&Value>, state: Option<&Value>) -> Option<u64> {
    let time = state
        .and_then(|s| s.get("time"))
        .or_else(|| part.and_then(|p| p.get("time")))?;
    let start = as_i64(time.get("start"))?;
    let end = as_i64(time.get("end"))?;
    (end >= start).then_some((end - start) as u64)
}

impl Parser for OpenCodeParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        if let Some(sid) = ev
            .get("sessionID")
            .or_else(|| ev.get("session_id"))
            .and_then(Value::as_str)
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
        let part = ev.get("part");
        match kind {
            "step_start" => {
                self.step.clear();
            }
            "reasoning" => {
                if let Some(text) = part
                    .and_then(|p| p.get("text"))
                    .or_else(|| ev.get("text"))
                    .and_then(Value::as_str)
                    && !text.trim().is_empty()
                {
                    let duration_ms = opencode_duration_ms(part, None);
                    push_detail(
                        &mut self.logs,
                        "thinking",
                        &clip(text, MAX_LOG_CHARS),
                        ActivityDetail::Thinking {
                            delta: false,
                            duration_ms,
                        },
                    );
                }
            }
            "text" => {
                if let Some(text) = part
                    .and_then(|p| p.get("text"))
                    .or_else(|| ev.get("text"))
                    .and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.step.push_str(text);
                    push_detail(
                        &mut self.logs,
                        "text",
                        &clip(text, MAX_LOG_CHARS),
                        ActivityDetail::Text { delta: false },
                    );
                }
            }
            "tool_use" => {
                let tool = part
                    .and_then(|p| p.get("tool"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let state = part.and_then(|p| p.get("state"));
                let call_id = part
                    .and_then(|p| p.get("callID").or_else(|| p.get("id")))
                    .or_else(|| ev.get("callID"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let status = state
                    .and_then(|s| s.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let phase = match status {
                    "pending" | "running" => "start",
                    "completed" | "error" => "end",
                    _ => "end",
                };
                if call_id.is_empty() || self.call_ids_counted.insert(call_id.clone()) {
                    add_opt(&mut self.usage.tool_calls, 1);
                }
                if !call_id.is_empty()
                    && !self
                        .call_phases_emitted
                        .insert((call_id.clone(), phase.to_owned()))
                {
                    return;
                }
                let input = state.and_then(|s| s.get("input"));
                let summary = opencode_tool_summary(tool, input, &self.strip);
                let target = tool_target(tool, input, &self.strip);
                let duration_ms = opencode_duration_ms(part, state);
                let is_err = status == "error";
                let err_str = state
                    .and_then(|s| s.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let preview_raw = if is_err && !err_str.is_empty() {
                    Some(strip_ansi(err_str))
                } else {
                    state
                        .and_then(|s| {
                            s.get("metadata")
                                .and_then(|m| m.get("diff"))
                                .or_else(|| s.get("output"))
                        })
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                };
                let preview = preview_raw.as_deref().and_then(nonempty_preview);
                if tool == "todowrite"
                    && let Some(checklist) = parse_checklist(
                        input.and_then(|v| v.get("todos")).and_then(Value::as_array),
                    )
                {
                    push_detail(
                        &mut self.logs,
                        "tool",
                        &summary,
                        ActivityDetail::Substep {
                            label: summary.clone(),
                            checklist: Some(checklist),
                        },
                    );
                } else {
                    let text = if is_err && !err_str.is_empty() {
                        clip(&format!("{tool} failed: {}", strip_ansi(err_str)), 300)
                    } else {
                        summary.clone()
                    };
                    let log_kind = if is_err { "info" } else { "tool" };
                    push_detail(
                        &mut self.logs,
                        log_kind,
                        &text,
                        ActivityDetail::Tool {
                            call_id: call_id.clone(),
                            name: tool.to_owned(),
                            phase: phase.to_owned(),
                            target: target.clone(),
                            exit_code: is_err.then_some(1),
                            duration_ms,
                            preview,
                            parent_call_id: None,
                        },
                    );
                }
                // Emit FileChanged for patch files or completed write/edit tools.
                if phase == "end" && !is_err {
                    let files = state
                        .and_then(|s| s.get("metadata"))
                        .and_then(|m| m.get("files"))
                        .or_else(|| part.and_then(|p| p.get("files")))
                        .and_then(Value::as_array);
                    if let Some(files) = files {
                        for f in files {
                            let path_str = f
                                .as_str()
                                .or_else(|| f.get("filePath").and_then(Value::as_str))
                                .or_else(|| f.get("path").and_then(Value::as_str))
                                .unwrap_or("");
                            if !path_str.is_empty() {
                                let sp = short_path(path_str);
                                push_detail(
                                    &mut self.logs,
                                    "info",
                                    &format!("Edit {sp}"),
                                    ActivityDetail::FileChanged {
                                        path: sp,
                                        action: "patch".to_owned(),
                                        target_ref: (!call_id.is_empty()).then(|| call_id.clone()),
                                    },
                                );
                            }
                        }
                    } else if matches!(tool, "write" | "edit" | "multiedit" | "patch")
                        && let Some(path) = target
                    {
                        let action = if tool == "write" { "write" } else { "edit" };
                        push_detail(
                            &mut self.logs,
                            "info",
                            &summary,
                            ActivityDetail::FileChanged {
                                path,
                                action: action.to_owned(),
                                target_ref: (!call_id.is_empty()).then_some(call_id),
                            },
                        );
                    }
                }
            }
            "step_finish" => {
                let t = self.step.trim();
                if !t.is_empty() {
                    self.final_text = t.to_owned();
                }
                let tokens = part
                    .and_then(|p| p.get("tokens"))
                    .or_else(|| ev.get("tokens"));
                let cost = part
                    .and_then(|p| p.get("cost"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                if tokens.is_some() || cost != 0.0 {
                    if let Some(tok) = tokens {
                        self.usage.input_tokens += as_i64(tok.get("input")).unwrap_or(0);
                        self.usage.output_tokens += as_i64(tok.get("output")).unwrap_or(0);
                        add_opt(
                            &mut self.usage.cache_read_tokens,
                            as_i64(tok.get("cache").and_then(|c| c.get("read"))).unwrap_or(0),
                        );
                        add_opt(
                            &mut self.usage.cache_write_tokens,
                            as_i64(tok.get("cache").and_then(|c| c.get("write"))).unwrap_or(0),
                        );
                        add_opt(
                            &mut self.usage.cached_output,
                            as_i64(tok.get("reasoning")).unwrap_or(0),
                        );
                    }
                    if cost != 0.0 {
                        self.usage.cost_usd = Some(self.usage.cost_usd.unwrap_or(0.0) + cost);
                    }
                    add_opt(&mut self.usage.turns, 1);
                    add_opt(&mut self.usage.llm_trips, 1);
                    self.pending_usage = Some(self.usage.clone());
                }
                if let Some(reason) = part.and_then(|p| p.get("reason")).and_then(Value::as_str)
                    && matches!(reason, "stop" | "length")
                {
                    self.finished = true;
                }
            }
            "usage" => {
                if let Some(u) = ev.get("usage") {
                    self.usage.input_tokens += as_i64(u.get("input_tokens")).unwrap_or(0);
                    self.usage.output_tokens += as_i64(u.get("output_tokens")).unwrap_or(0);
                    if let Some(c) = as_f64(u.get("cost_usd")) {
                        self.usage.cost_usd = Some(self.usage.cost_usd.unwrap_or(0.0) + c);
                    }
                    self.pending_usage = Some(self.usage.clone());
                }
            }
            "error" => {
                let mut msg = error_message_from_value(ev.get("error"));
                if msg.is_empty() {
                    msg = error_message_from_value(Some(&ev));
                }
                if msg.is_empty() {
                    msg = format!("{} error", provider_name(&self.name));
                }
                self.error = Some(format!("{}: {}", self.name, clip(&msg, 500)));
                push_log(&mut self.logs, "error", &clip(&msg, 500));
            }
            _ => {}
        }
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn take_usage(&mut self) -> Option<Usage> {
        self.pending_usage.take().filter(|u| !u.is_empty())
    }

    fn finish(self: Box<Self>) -> StreamResult {
        let mut text = self.final_text;
        let step_trimmed = self.step.trim();
        if !step_trimmed.is_empty() && !self.finished {
            text = step_trimmed.to_owned();
        }
        let structured = extract_json(&text);
        let error = if self.error.is_some() {
            self.error
        } else if text.is_empty() && !self.finished {
            Some(format!("{} ended without an answer", self.name))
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
