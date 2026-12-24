//! Claude Code `stream-json` output.

use super::event::{
    PendingTool, add_opt, as_f64, as_i64, decode_json_line, parse_checklist, push_detail, push_log,
    tool_result_text,
};
use super::text::{clip, extract_json, first_line, nonempty_preview};
use super::tool::{tool_summary, tool_target};
use super::{ActivityDetail, Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

pub(super) enum ClaudeBlock {
    Thinking { started_at: Instant },
    Text,
    ToolUse,
    Other,
}

#[derive(Default)]
pub(super) struct ClaudeParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    last_text: String,
    result: String,
    has_result: bool,
    structured: Option<Value>,
    tool_so: Option<Value>,
    error: Option<String>,
    model: String,
    session: String,
    usage: Option<Usage>,
    pending_usage: Option<Usage>,
    live_usage: Usage,
    usage_by_model: BTreeMap<String, Usage>,
    tool_calls: i64,
    pending_tools: HashMap<String, PendingTool>,
    active_blocks: HashMap<usize, ClaudeBlock>,
    streamed_text_in_turn: bool,
    streamed_thinking_in_turn: bool,
    stream_text_buf: String,
}

impl ClaudeParser {
    pub(super) fn new(strip: Vec<String>) -> Self {
        Self {
            strip,
            ..Self::default()
        }
    }
}

impl ClaudeParser {
    fn handle_stream_event(&mut self, ev: &Value) {
        let Some(inner) = ev.get("event") else {
            return;
        };
        let parent_call_id = ev
            .get("parent_tool_use_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let etype = inner.get("type").and_then(Value::as_str).unwrap_or("");
        match etype {
            "message_start" => {
                self.streamed_text_in_turn = false;
                self.streamed_thinking_in_turn = false;
                self.stream_text_buf.clear();
                self.active_blocks.clear();
                if let Some(u) = inner.get("message").and_then(|m| m.get("usage")) {
                    self.live_usage.input_tokens += as_i64(u.get("input_tokens")).unwrap_or(0);
                    add_opt(
                        &mut self.live_usage.cache_read_tokens,
                        as_i64(u.get("cache_read_input_tokens")).unwrap_or(0),
                    );
                    add_opt(
                        &mut self.live_usage.cache_write_tokens,
                        as_i64(u.get("cache_creation_input_tokens")).unwrap_or(0),
                    );
                    self.pending_usage = Some(self.live_usage.clone());
                }
            }
            "content_block_start" => {
                let idx = inner.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let cb = inner.get("content_block");
                let btype = cb
                    .and_then(|b| b.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match btype {
                    "thinking" => {
                        self.active_blocks.insert(
                            idx,
                            ClaudeBlock::Thinking {
                                started_at: Instant::now(),
                            },
                        );
                    }
                    "text" => {
                        self.active_blocks.insert(idx, ClaudeBlock::Text);
                    }
                    "tool_use" => {
                        self.active_blocks.insert(idx, ClaudeBlock::ToolUse);
                    }
                    _ => {
                        self.active_blocks.insert(idx, ClaudeBlock::Other);
                    }
                }
            }
            "content_block_delta" => {
                let Some(delta) = inner.get("delta") else {
                    return;
                };
                match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                    "thinking_delta" => {
                        if let Some(chunk) = delta.get("thinking").and_then(Value::as_str)
                            && !chunk.is_empty()
                        {
                            self.streamed_thinking_in_turn = true;
                            self.logs.push(Log::delta(
                                "thinking",
                                chunk,
                                ActivityDetail::Thinking {
                                    delta: true,
                                    duration_ms: None,
                                },
                            ));
                        }
                    }
                    "text_delta" => {
                        if let Some(chunk) = delta.get("text").and_then(Value::as_str)
                            && !chunk.is_empty()
                        {
                            self.streamed_text_in_turn = true;
                            if parent_call_id.is_none() {
                                self.stream_text_buf.push_str(chunk);
                                self.last_text = self.stream_text_buf.clone();
                            }
                            self.logs.push(Log::delta(
                                "text",
                                chunk,
                                ActivityDetail::Text { delta: true },
                            ));
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let idx = inner.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(ClaudeBlock::Thinking { started_at }) = self.active_blocks.remove(&idx)
                    && self.streamed_thinking_in_turn
                {
                    let duration_ms = started_at.elapsed().as_millis() as u64;
                    push_detail(
                        &mut self.logs,
                        "thinking",
                        "",
                        ActivityDetail::Thinking {
                            delta: false,
                            duration_ms: Some(duration_ms),
                        },
                    );
                }
            }
            "message_delta" => {
                if let Some(u) = inner.get("usage") {
                    if let Some(out) = as_i64(u.get("output_tokens")) {
                        self.live_usage.output_tokens += out;
                    }
                    if let Some(inp) = as_i64(u.get("input_tokens")) {
                        self.live_usage.input_tokens += inp;
                    }
                    add_opt(
                        &mut self.live_usage.cache_read_tokens,
                        as_i64(u.get("cache_read_input_tokens")).unwrap_or(0),
                    );
                    if !self.live_usage.is_empty() {
                        self.pending_usage = Some(self.live_usage.clone());
                    }
                }
            }
            _ => {}
        }
    }
}

impl Parser for ClaudeParser {
    fn line(&mut self, line: &str) {
        let Some(ev) = decode_json_line(line, &mut self.logs) else {
            return;
        };
        let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "system" => {
                if ev.get("subtype").and_then(Value::as_str) == Some("init") {
                    if let Some(m) = ev.get("model").and_then(Value::as_str) {
                        self.model = m.to_owned();
                    }
                    if let Some(s) = ev.get("session_id").and_then(Value::as_str) {
                        self.session = s.to_owned();
                    }
                    if !self.model.is_empty() {
                        push_log(
                            &mut self.logs,
                            "info",
                            &format!("Claude session started ({})", self.model),
                        );
                    } else {
                        push_log(&mut self.logs, "info", "Claude session started");
                    }
                }
            }
            "stream_event" => {
                self.handle_stream_event(&ev);
            }
            "rate_limit_event" => {
                #[cfg(feature = "quotas")]
                if let Some(info) = ev.get("rate_limit_info") {
                    crate::agent::quota::observe_claude(info);
                }
                if let Some(status) = ev
                    .get("rate_limit_info")
                    .and_then(|v| v.get("status"))
                    .and_then(Value::as_str)
                    && !status.is_empty()
                    && status != "allowed"
                    && status != "allowed_warning"
                {
                    push_log(&mut self.logs, "error", &format!("Rate limit: {status}"));
                }
            }
            "assistant" => {
                let parent_call_id = ev
                    .get("parent_tool_use_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let sub = parent_call_id.is_some();
                if let Some(items) = ev
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for item in items {
                        let ctype = item.get("type").and_then(Value::as_str).unwrap_or("");
                        match ctype {
                            "thinking" => {
                                if !self.streamed_thinking_in_turn
                                    && let Some(text) = item.get("thinking").and_then(Value::as_str)
                                    && !text.trim().is_empty()
                                {
                                    push_detail(
                                        &mut self.logs,
                                        "thinking",
                                        &clip(text, MAX_LOG_CHARS),
                                        ActivityDetail::Thinking {
                                            delta: false,
                                            duration_ms: None,
                                        },
                                    );
                                }
                            }
                            "text" => {
                                if let Some(text) = item.get("text").and_then(Value::as_str) {
                                    if !sub {
                                        self.last_text = text.to_owned();
                                    }
                                    if !self.streamed_text_in_turn {
                                        push_detail(
                                            &mut self.logs,
                                            "text",
                                            &clip(text, MAX_LOG_CHARS),
                                            ActivityDetail::Text { delta: false },
                                        );
                                    }
                                }
                            }
                            "tool_use" => {
                                let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                                if name == "StructuredOutput" {
                                    self.tool_so = item.get("input").cloned();
                                    push_log(&mut self.logs, "info", "Structured output returned");
                                    continue;
                                }
                                let call_id = item
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                let input = item.get("input");
                                let summary = tool_summary(name, input, &self.strip);
                                let target = tool_target(name, input, &self.strip);
                                self.tool_calls += 1;
                                if !call_id.is_empty() {
                                    self.pending_tools.insert(
                                        call_id.clone(),
                                        PendingTool {
                                            name: name.to_owned(),
                                            target: target.clone(),
                                            summary: summary.clone(),
                                            started_at: Instant::now(),
                                            parent_call_id: parent_call_id.clone(),
                                        },
                                    );
                                }
                                if name == "TodoWrite" {
                                    let checklist = parse_checklist(
                                        input
                                            .and_then(|v| v.get("todos"))
                                            .and_then(Value::as_array),
                                    );
                                    push_detail(
                                        &mut self.logs,
                                        "tool",
                                        &summary,
                                        ActivityDetail::Substep {
                                            label: summary.clone(),
                                            checklist,
                                        },
                                    );
                                } else {
                                    push_detail(
                                        &mut self.logs,
                                        "tool",
                                        &summary,
                                        ActivityDetail::Tool {
                                            call_id: call_id.clone(),
                                            name: name.to_owned(),
                                            phase: "start".to_owned(),
                                            target: target.clone(),
                                            exit_code: None,
                                            duration_ms: None,
                                            preview: None,
                                            parent_call_id: parent_call_id.clone(),
                                        },
                                    );
                                    if matches!(
                                        name,
                                        "Write" | "Edit" | "MultiEdit" | "NotebookEdit"
                                    ) && let Some(path) = target
                                    {
                                        let action = if name == "Write" { "write" } else { "edit" };
                                        push_detail(
                                            &mut self.logs,
                                            "info",
                                            &summary,
                                            ActivityDetail::FileChanged {
                                                path,
                                                action: action.to_owned(),
                                                target_ref: (!call_id.is_empty())
                                                    .then_some(call_id),
                                            },
                                        );
                                    }
                                    continue;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                self.streamed_text_in_turn = false;
                self.streamed_thinking_in_turn = false;
                self.stream_text_buf.clear();
            }
            "user" => {
                if let Some(items) = ev
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for item in items {
                        if item.get("type").and_then(Value::as_str) != Some("tool_result") {
                            continue;
                        }
                        let call_id = item
                            .get("tool_use_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let pending = if !call_id.is_empty() {
                            self.pending_tools.remove(&call_id)
                        } else {
                            None
                        };
                        let is_error = item.get("is_error").and_then(Value::as_bool) == Some(true);
                        let raw = tool_result_text(item);
                        let preview = nonempty_preview(&raw);
                        let duration_ms = pending
                            .as_ref()
                            .map(|p| p.started_at.elapsed().as_millis() as u64);
                        let (name, target, summary, parent_call_id) = match pending {
                            Some(p) => (p.name, p.target, p.summary, p.parent_call_id),
                            None => (String::new(), None, String::new(), None),
                        };
                        let (kind, text) = if is_error {
                            ("error", clip(first_line(&raw), 300))
                        } else {
                            ("tool", summary)
                        };
                        push_detail(
                            &mut self.logs,
                            kind,
                            &text,
                            ActivityDetail::Tool {
                                call_id,
                                name,
                                phase: "end".to_owned(),
                                target,
                                exit_code: is_error.then_some(1),
                                duration_ms,
                                preview,
                                parent_call_id,
                            },
                        );
                    }
                }
            }
            "result" => {
                self.has_result = true;
                if let Some(r) = ev.get("result").and_then(Value::as_str) {
                    self.result = r.to_owned();
                }
                if let Some(so) = ev.get("structured_output")
                    && !so.is_null()
                {
                    self.structured = Some(so.clone());
                }
                let num_turns = as_i64(ev.get("num_turns")).unwrap_or(0);
                let duration_ms = as_i64(ev.get("duration_ms")).unwrap_or(0);
                let total_cost = as_f64(ev.get("total_cost_usd"));

                if let Some(model_map) = ev.get("modelUsage").and_then(Value::as_object)
                    && !model_map.is_empty()
                {
                    let mut total = Usage {
                        turns: (num_turns > 0).then_some(num_turns),
                        cost_usd: total_cost,
                        tool_calls: (self.tool_calls > 0).then_some(self.tool_calls),
                        duration_ms: (duration_ms > 0).then_some(duration_ms),
                        ..Usage::default()
                    };
                    for (name, m) in model_map {
                        if self.model.is_empty() {
                            self.model = name.clone();
                        }
                        let mut mu = Usage {
                            input_tokens: as_i64(m.get("inputTokens")).unwrap_or(0),
                            output_tokens: as_i64(m.get("outputTokens")).unwrap_or(0),
                            cache_read_tokens: as_i64(m.get("cacheReadInputTokens")),
                            cache_write_tokens: as_i64(m.get("cacheCreationInputTokens")),
                            cached_output: as_i64(m.get("thinkingTokens")),
                            turns: (num_turns > 0).then_some(num_turns),
                            cost_usd: as_f64(m.get("costUSD")),
                            ..Usage::default()
                        };
                        total.input_tokens += mu.input_tokens;
                        total.output_tokens += mu.output_tokens;
                        add_opt(
                            &mut total.cache_read_tokens,
                            mu.cache_read_tokens.unwrap_or(0),
                        );
                        add_opt(
                            &mut total.cache_write_tokens,
                            mu.cache_write_tokens.unwrap_or(0),
                        );
                        add_opt(&mut total.cached_output, mu.cached_output.unwrap_or(0));
                        if mu.cache_read_tokens == Some(0) {
                            mu.cache_read_tokens = None;
                        }
                        if mu.cache_write_tokens == Some(0) {
                            mu.cache_write_tokens = None;
                        }
                        if mu.cached_output == Some(0) {
                            mu.cached_output = None;
                        }
                        self.usage_by_model.insert(name.clone(), mu);
                    }
                    let trips = ev
                        .get("usage")
                        .and_then(|u| u.get("iterations"))
                        .and_then(Value::as_array)
                        .map(|a| a.len() as i64)
                        .filter(|&n| n > 0)
                        .unwrap_or(num_turns);
                    if trips > 0 {
                        total.llm_trips = Some(trips);
                    }
                    self.usage = Some(total.clone());
                    self.pending_usage = Some(total);
                } else if let Some(u) = ev.get("usage") {
                    let trips = u
                        .get("iterations")
                        .and_then(Value::as_array)
                        .map(|a| a.len() as i64)
                        .filter(|&n| n > 0)
                        .unwrap_or(num_turns);
                    let parsed = Usage {
                        input_tokens: as_i64(u.get("input_tokens")).unwrap_or(0),
                        output_tokens: as_i64(u.get("output_tokens")).unwrap_or(0),
                        cache_read_tokens: as_i64(u.get("cache_read_input_tokens")),
                        cache_write_tokens: as_i64(u.get("cache_creation_input_tokens")),
                        cached_output: as_i64(
                            u.get("output_tokens_details")
                                .and_then(|d| d.get("thinking_tokens")),
                        ),
                        turns: (num_turns > 0).then_some(num_turns),
                        llm_trips: (trips > 0).then_some(trips),
                        tool_calls: (self.tool_calls > 0).then_some(self.tool_calls),
                        duration_ms: (duration_ms > 0).then_some(duration_ms),
                        cost_usd: total_cost,
                        cost_estimated: None,
                    };
                    self.pending_usage = Some(parsed.clone());
                    self.usage = Some(parsed);
                }

                if let Some(denials) = ev.get("permission_denials").and_then(Value::as_array) {
                    for d in denials {
                        let tname = d.get("tool_name").and_then(Value::as_str).unwrap_or("");
                        push_log(
                            &mut self.logs,
                            "error",
                            &format!(
                                "Permission denied: {}",
                                tool_summary(tname, d.get("tool_input"), &self.strip)
                            ),
                        );
                    }
                }
                let is_err = ev.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                let subtype = ev.get("subtype").and_then(Value::as_str).unwrap_or("");
                if is_err || (!subtype.is_empty() && subtype != "success") {
                    let mut msg = self.result.clone();
                    if msg.is_empty()
                        && let Some(errors) = ev.get("errors").and_then(Value::as_array)
                    {
                        msg = errors
                            .iter()
                            .map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_owned))
                            .collect::<Vec<_>>()
                            .join("; ");
                    }
                    if msg.is_empty() {
                        msg = subtype.to_owned();
                    }
                    let cleaned = strip_ansi(&msg);
                    self.error = Some(format!("claude: {}", clip(&cleaned, 500)));
                } else {
                    push_log(
                        &mut self.logs,
                        "info",
                        &format!(
                            "Finished in {num_turns} turns, {:.0} s",
                            duration_ms as f64 / 1000.0
                        ),
                    );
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
        let text = if !self.has_result || self.result.is_empty() {
            self.last_text
        } else {
            self.result
        };
        let trimmed = text.trim().to_owned();
        let structured = self
            .structured
            .or(self.tool_so)
            .or_else(|| extract_json(&trimmed));
        let error = if !self.has_result && self.error.is_none() {
            Some("claude ended without a result".to_owned())
        } else {
            self.error
        };
        StreamResult {
            text: trimmed,
            structured,
            session: self.session,
            model: self.model,
            usage: self.usage.filter(|u| !u.is_empty()),
            usage_by_model: self.usage_by_model,
            error,
        }
    }
}
