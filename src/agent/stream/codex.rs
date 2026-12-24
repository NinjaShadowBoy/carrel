//! Codex `exec --json` output.

use super::event::{
    add_opt, as_i64, decode_json_line, error_message_from_value, parse_checklist, push_detail,
    push_log,
};
use super::text::{clip, extract_json, first_line, nonempty_preview, short_path, strip_prefixes};
use super::{ActivityDetail, Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

pub(super) struct CodexPendingItem {
    target: Option<String>,
    summary: String,
    started_at: Instant,
}

#[derive(Default)]
pub(super) struct CodexParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    last_text: String,
    error: Option<String>,
    done: bool,
    session: String,
    usage: Usage,
    pending_usage: Option<Usage>,
    tool_ids: HashSet<String>,
    pending_items: HashMap<String, CodexPendingItem>,
}

impl CodexParser {
    pub(super) fn new(strip: Vec<String>) -> Self {
        Self {
            strip,
            ..Self::default()
        }
    }
}

impl Parser for CodexParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "thread.started" => {
                if let Some(tid) = ev.get("thread_id").and_then(Value::as_str) {
                    self.session = tid.to_owned();
                }
                push_log(&mut self.logs, "info", "Codex session started");
            }
            "turn.completed" => {
                self.done = true;
                if let Some(u) = ev.get("usage") {
                    let input = as_i64(u.get("input_tokens")).unwrap_or(0);
                    let cached = as_i64(u.get("cached_input_tokens")).unwrap_or(0);
                    let output = as_i64(u.get("output_tokens")).unwrap_or(0);
                    let cache_write = as_i64(u.get("cache_write_input_tokens")).unwrap_or(0);
                    let reasoning = as_i64(u.get("reasoning_output_tokens")).unwrap_or(0);
                    push_log(
                        &mut self.logs,
                        "info",
                        &format!("Finished ({input} input, {output} output tokens)"),
                    );
                    self.usage.input_tokens += (input - cached).max(0);
                    self.usage.output_tokens += output;
                    add_opt(&mut self.usage.cache_read_tokens, cached);
                    add_opt(&mut self.usage.cache_write_tokens, cache_write);
                    add_opt(&mut self.usage.cached_output, reasoning);
                    add_opt(&mut self.usage.turns, 1);
                    add_opt(&mut self.usage.llm_trips, 1);
                    self.pending_usage = Some(self.usage.clone());
                }
            }
            "turn.failed" => {
                let msg = error_message_from_value(ev.get("error"));
                let msg = if msg.is_empty() {
                    "turn failed".to_owned()
                } else {
                    msg
                };
                self.error = Some(format!("codex: {}", clip(&msg, 500)));
                push_log(&mut self.logs, "error", &clip(&msg, 500));
            }
            "error" => {
                let mut msg = ev
                    .get("message")
                    .and_then(Value::as_str)
                    .map(strip_ansi)
                    .unwrap_or_default();
                if msg.trim().is_empty() {
                    msg = error_message_from_value(ev.get("error"));
                }
                if msg.trim().is_empty() {
                    msg = "codex error".to_owned();
                }
                self.error = Some(format!("codex: {}", clip(&msg, 500)));
                push_log(&mut self.logs, "error", &clip(&msg, 500));
            }
            "item.started" | "item.completed" | "item.updated" => {
                let Some(it) = ev.get("item") else {
                    return;
                };
                let it_type = it.get("type").and_then(Value::as_str).unwrap_or("");
                let call_id = it
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let started = kind == "item.started";
                let completed = kind == "item.completed";
                let updated = kind == "item.updated";
                if matches!(
                    it_type,
                    "command_execution" | "mcp_tool_call" | "file_change" | "web_search"
                ) && !call_id.is_empty()
                    && self.tool_ids.insert(call_id.clone())
                {
                    add_opt(&mut self.usage.tool_calls, 1);
                }
                match it_type {
                    "reasoning" => {
                        if started && !call_id.is_empty() {
                            self.pending_items.insert(
                                call_id,
                                CodexPendingItem {
                                    target: None,
                                    summary: String::new(),
                                    started_at: Instant::now(),
                                },
                            );
                        } else if updated || completed {
                            let text = it
                                .get("text")
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                                .or_else(|| {
                                    it.get("summary").and_then(Value::as_array).map(|arr| {
                                        arr.iter()
                                            .filter_map(|v| {
                                                v.as_str().or_else(|| {
                                                    v.get("text").and_then(Value::as_str)
                                                })
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n")
                                    })
                                })
                                .unwrap_or_default();
                            let duration_ms = if completed && !call_id.is_empty() {
                                self.pending_items
                                    .remove(&call_id)
                                    .map(|p| p.started_at.elapsed().as_millis() as u64)
                            } else {
                                None
                            };
                            if !text.trim().is_empty() || duration_ms.is_some() {
                                push_detail(
                                    &mut self.logs,
                                    "thinking",
                                    &clip(&text, MAX_LOG_CHARS),
                                    ActivityDetail::Thinking {
                                        delta: updated,
                                        duration_ms,
                                    },
                                );
                            }
                        }
                    }
                    "todo_list" => {
                        if completed || updated {
                            let checklist =
                                parse_checklist(it.get("items").and_then(Value::as_array));
                            push_detail(
                                &mut self.logs,
                                "tool",
                                "Update plan",
                                ActivityDetail::Substep {
                                    label: "Update plan".to_owned(),
                                    checklist,
                                },
                            );
                        }
                    }
                    "agent_message" => {
                        if completed && let Some(text) = it.get("text").and_then(Value::as_str) {
                            self.last_text = text.to_owned();
                            push_detail(
                                &mut self.logs,
                                "text",
                                &clip(text, MAX_LOG_CHARS),
                                ActivityDetail::Text { delta: false },
                            );
                        }
                    }
                    "command_execution" => {
                        let cmd = it.get("command").and_then(Value::as_str).unwrap_or("");
                        let cleaned = strip_prefixes(cmd, &self.strip);
                        let target_str = clip(first_line(&cleaned), 120);
                        let summary = format!("Run {target_str}");
                        let target = (!target_str.is_empty()).then_some(target_str);
                        if started {
                            if !call_id.is_empty() {
                                self.pending_items.insert(
                                    call_id.clone(),
                                    CodexPendingItem {
                                        target: target.clone(),
                                        summary: summary.clone(),
                                        started_at: Instant::now(),
                                    },
                                );
                            }
                            push_detail(
                                &mut self.logs,
                                "tool",
                                &summary,
                                ActivityDetail::Tool {
                                    call_id,
                                    name: "Bash".to_owned(),
                                    phase: "start".to_owned(),
                                    target,
                                    exit_code: None,
                                    duration_ms: None,
                                    preview: None,
                                    parent_call_id: None,
                                },
                            );
                        } else if completed {
                            let pending = if !call_id.is_empty() {
                                self.pending_items.remove(&call_id)
                            } else {
                                None
                            };
                            let duration_ms = pending
                                .as_ref()
                                .map(|p| p.started_at.elapsed().as_millis() as u64);
                            let exit_code =
                                as_i64(it.get("exit_code")).and_then(|c| i32::try_from(c).ok());
                            let out = it
                                .get("aggregated_output")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let failed = it.get("status").and_then(Value::as_str) == Some("failed")
                                && exit_code.is_none_or(|c| c != 0)
                                || exit_code.is_some_and(|c| c != 0);
                            let (kind, text) = if failed {
                                (
                                    "error",
                                    format!("Command failed: {}", clip(first_line(out), 300)),
                                )
                            } else {
                                (
                                    "tool",
                                    pending.as_ref().map_or(summary, |p| p.summary.clone()),
                                )
                            };
                            push_detail(
                                &mut self.logs,
                                kind,
                                &text,
                                ActivityDetail::Tool {
                                    call_id,
                                    name: "Bash".to_owned(),
                                    phase: "end".to_owned(),
                                    target: pending.and_then(|p| p.target).or(target),
                                    exit_code,
                                    duration_ms,
                                    preview: nonempty_preview(out),
                                    parent_call_id: None,
                                },
                            );
                        }
                    }
                    "file_change" => {
                        if completed
                            && let Some(changes) = it.get("changes").and_then(Value::as_array)
                        {
                            for c in changes {
                                let (verb, action) =
                                    match c.get("kind").and_then(Value::as_str).unwrap_or("") {
                                        "add" => ("Write", "write"),
                                        "delete" => ("Delete", "delete"),
                                        _ => ("Edit", "edit"),
                                    };
                                let p = c.get("path").and_then(Value::as_str).unwrap_or("");
                                let sp = short_path(p);
                                push_detail(
                                    &mut self.logs,
                                    "tool",
                                    &format!("{verb} {sp}"),
                                    ActivityDetail::FileChanged {
                                        path: sp,
                                        action: action.to_owned(),
                                        target_ref: (!call_id.is_empty()).then(|| call_id.clone()),
                                    },
                                );
                            }
                        }
                    }
                    "mcp_tool_call" => {
                        let server = it.get("server").and_then(Value::as_str).unwrap_or("");
                        let tool = it.get("tool").and_then(Value::as_str).unwrap_or("");
                        let title = it
                            .get("arguments")
                            .and_then(|a| a.get("title"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let mut s = format!("{server}.{tool}");
                        if !title.is_empty() {
                            s.push(' ');
                            s.push_str(title);
                        }
                        let name = if server.is_empty() {
                            tool.to_owned()
                        } else {
                            format!("{server}.{tool}")
                        };
                        if started {
                            if !call_id.is_empty() {
                                self.pending_items.insert(
                                    call_id.clone(),
                                    CodexPendingItem {
                                        target: (!title.is_empty()).then(|| title.to_owned()),
                                        summary: clip(&s, 120),
                                        started_at: Instant::now(),
                                    },
                                );
                            }
                            push_detail(
                                &mut self.logs,
                                "tool",
                                &clip(&s, 120),
                                ActivityDetail::Tool {
                                    call_id,
                                    name,
                                    phase: "start".to_owned(),
                                    target: (!title.is_empty()).then(|| title.to_owned()),
                                    exit_code: None,
                                    duration_ms: None,
                                    preview: None,
                                    parent_call_id: None,
                                },
                            );
                        } else if completed {
                            let pending = if !call_id.is_empty() {
                                self.pending_items.remove(&call_id)
                            } else {
                                None
                            };
                            let duration_ms = pending
                                .as_ref()
                                .map(|p| p.started_at.elapsed().as_millis() as u64);
                            let msg = error_message_from_value(it.get("error"));
                            let is_err = !msg.is_empty();
                            let result_preview = if is_err {
                                nonempty_preview(&msg)
                            } else {
                                it.get("result")
                                    .map(|r| match r {
                                        Value::String(text) => text.clone(),
                                        other => other.to_string(),
                                    })
                                    .and_then(|s| nonempty_preview(&s))
                            };
                            let (kind, text) = if is_err {
                                ("error", clip(&msg, 300))
                            } else {
                                ("tool", pending.map_or_else(|| clip(&s, 120), |p| p.summary))
                            };
                            push_detail(
                                &mut self.logs,
                                kind,
                                &text,
                                ActivityDetail::Tool {
                                    call_id,
                                    name,
                                    phase: "end".to_owned(),
                                    target: (!title.is_empty()).then(|| title.to_owned()),
                                    exit_code: is_err.then_some(1),
                                    duration_ms,
                                    preview: result_preview,
                                    parent_call_id: None,
                                },
                            );
                        }
                    }
                    "web_search" => {
                        let q = it.get("query").and_then(Value::as_str).unwrap_or("");
                        if started && !call_id.is_empty() {
                            self.pending_items.insert(
                                call_id.clone(),
                                CodexPendingItem {
                                    target: (!q.is_empty()).then(|| clip(q, 100)),
                                    summary: format!("WebSearch {}", clip(q, 100)),
                                    started_at: Instant::now(),
                                },
                            );
                            push_detail(
                                &mut self.logs,
                                "tool",
                                &format!("WebSearch {}", clip(q, 100)),
                                ActivityDetail::Tool {
                                    call_id,
                                    name: "WebSearch".to_owned(),
                                    phase: "start".to_owned(),
                                    target: (!q.is_empty()).then(|| clip(q, 100)),
                                    exit_code: None,
                                    duration_ms: None,
                                    preview: None,
                                    parent_call_id: None,
                                },
                            );
                        } else if completed && !q.is_empty() {
                            let duration_ms = (!call_id.is_empty())
                                .then(|| self.pending_items.remove(&call_id))
                                .flatten()
                                .map(|p| p.started_at.elapsed().as_millis() as u64);
                            push_detail(
                                &mut self.logs,
                                "tool",
                                &format!("WebSearch {}", clip(q, 100)),
                                ActivityDetail::Tool {
                                    call_id,
                                    name: "WebSearch".to_owned(),
                                    phase: "end".to_owned(),
                                    target: Some(clip(q, 100)),
                                    exit_code: None,
                                    duration_ms,
                                    preview: None,
                                    parent_call_id: None,
                                },
                            );
                        }
                    }
                    "error" if completed => {
                        let msg = it.get("message").and_then(Value::as_str).unwrap_or("");
                        push_log(
                            &mut self.logs,
                            "info",
                            &format!("Codex: {}", clip(first_line(msg), 300)),
                        );
                    }
                    _ => {}
                }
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
        let trimmed = self.last_text.trim().to_owned();
        let structured = extract_json(&trimmed);
        let error = if self.error.is_none() && !self.done {
            Some("codex ended without completing its turn".to_owned())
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
