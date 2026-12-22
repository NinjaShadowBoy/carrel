//! Per-provider CLI stream parsers, ported from Go's `agent/stream.go` and
//! `agent/stream_more.go`.

use super::detect::provider_name;
use super::fallback::strip_ansi;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

pub const MAX_LOG_CHARS: usize = 2000;
pub const MAX_PREVIEW_BYTES: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub text: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "activity", rename_all = "snake_case")]
pub enum ActivityDetail {
    Thinking {
        delta: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    Text {
        delta: bool,
    },
    Tool {
        call_id: String,
        name: String,
        phase: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_call_id: Option<String>,
    },
    FileChanged {
        path: String,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_ref: Option<String>,
    },
    Substep {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checklist: Option<Vec<ChecklistItem>>,
    },
    Failover {
        from_provider: String,
        to_provider: String,
        to_model: String,
        reason: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub elapsed_ms: u64,
}

impl ActivityDetail {
    /// Enforce the <= 2048 byte preview cap on tool entries.
    pub fn clamp_preview(&mut self) {
        if let Self::Tool {
            preview: Some(text),
            ..
        } = self
            && text.len() > MAX_PREVIEW_BYTES
        {
            *text = clip_bytes(text, MAX_PREVIEW_BYTES);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Log {
    pub kind: String,
    pub text: String,
    pub detail: Option<ActivityDetail>,
}

impl Log {
    pub fn new(kind: &str, text: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            text: clip(text, MAX_LOG_CHARS),
            detail: None,
        }
    }

    pub fn with_detail(kind: &str, text: &str, mut detail: ActivityDetail) -> Self {
        detail.clamp_preview();
        Self {
            kind: kind.to_owned(),
            text: clip(text, MAX_LOG_CHARS),
            detail: Some(detail),
        }
    }

    /// Preserve exact whitespace for streaming deltas (`delta: true`).
    pub fn delta(kind: &str, text: &str, detail: ActivityDetail) -> Self {
        Self {
            kind: kind.to_owned(),
            text: clip_bytes(text, MAX_PREVIEW_BYTES),
            detail: Some(detail),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    pub cached_output: Option<i64>,
    pub turns: Option<i64>,
    pub llm_trips: Option<i64>,
    pub tool_calls: Option<i64>,
    pub duration_ms: Option<i64>,
    pub cost_usd: Option<f64>,
    pub cost_estimated: Option<bool>,
}

impl Usage {
    fn is_empty(&self) -> bool {
        self.input_tokens == 0
            && self.output_tokens == 0
            && self.cache_read_tokens.unwrap_or(0) == 0
            && self.cache_write_tokens.unwrap_or(0) == 0
            && self.cached_output.unwrap_or(0) == 0
            && self.turns.unwrap_or(0) == 0
            && self.llm_trips.unwrap_or(0) == 0
            && self.tool_calls.unwrap_or(0) == 0
            && self.duration_ms.unwrap_or(0) == 0
            && self.cost_usd.unwrap_or(0.0) == 0.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct StreamResult {
    pub text: String,
    pub structured: Option<Value>,
    pub session: String,
    pub model: String,
    pub usage: Option<Usage>,
    pub usage_by_model: BTreeMap<String, Usage>,
    pub error: Option<String>,
}

pub trait Parser {
    fn line(&mut self, line: &str);
    fn take_logs(&mut self) -> Vec<Log>;
    fn take_usage(&mut self) -> Option<Usage> {
        None
    }
    fn finish(self: Box<Self>) -> StreamResult;
}

fn clip(text: &str, max: usize) -> String {
    crate::fsutil::clip_text(text, max)
}

/// Truncate `text` to at most `max_bytes` UTF-8 bytes without splitting a char.
pub fn clip_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let ellipsis = "…";
    if max_bytes < ellipsis.len() {
        let mut end = 0;
        for (idx, ch) in text.char_indices() {
            let next = idx + ch.len_utf8();
            if next > max_bytes {
                break;
            }
            end = next;
        }
        return text[..end].to_owned();
    }
    let budget = max_bytes - ellipsis.len();
    let mut end = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > budget {
            break;
        }
        end = next;
    }
    let mut out = String::with_capacity(end + ellipsis.len());
    out.push_str(&text[..end]);
    out.push_str(ellipsis);
    out
}

pub fn clip_preview(text: &str) -> String {
    clip_bytes(text.trim(), MAX_PREVIEW_BYTES)
}

fn nonempty_preview(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| clip_bytes(trimmed, MAX_PREVIEW_BYTES))
}

fn parse_checklist(items: Option<&Vec<Value>>) -> Option<Vec<ChecklistItem>> {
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

fn tool_target(name: &str, input: Option<&Value>, strip: &[String]) -> Option<String> {
    let str_field = |k: &str| -> &str {
        input
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let raw = match name {
        "Read" | "read" => base_name(
            [
                str_field("file_path"),
                str_field("path"),
                str_field("filePath"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or(""),
        )
        .to_owned(),
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "write" | "edit" | "multiedit"
        | "patch" => {
            let p = [
                str_field("file_path"),
                str_field("notebook_path"),
                str_field("path"),
                str_field("filePath"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
            short_path(p)
        }
        "Glob" | "glob" => str_field("pattern").to_owned(),
        "Grep" | "grep" => [str_field("pattern"), str_field("query")]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned(),
        "Bash" | "PowerShell" | "bash" => {
            let cmd = strip_prefixes(str_field("command"), strip);
            clip(first_line(&cmd), 120)
        }
        "WebSearch" | "websearch" => clip(str_field("query"), 100),
        "WebFetch" | "webfetch" => clip(
            [str_field("url"), str_field("Url")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or(""),
            120,
        ),
        "Task" | "Agent" | "task" => clip(str_field("description"), 80),
        _ => String::new(),
    };
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn first_line(text: &str) -> &str {
    let trimmed = text.trim();
    match trimmed.find('\n') {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    }
}

fn base_name(path: &str) -> &str {
    if path.is_empty() {
        return "";
    }
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn short_path(path: &str) -> String {
    let norm = path.replace('\\', "/");
    if let Some(idx) = norm.rfind("/study/") {
        return norm[idx + "/study/".len()..].to_owned();
    }
    let parts: Vec<&str> = norm.split('/').collect();
    if parts.len() > 2 {
        parts[parts.len() - 2..].join("/")
    } else {
        norm
    }
}

fn strip_prefixes(text: &str, prefixes: &[String]) -> String {
    let mut out = text.to_owned();
    for p in prefixes {
        if p.is_empty() {
            continue;
        }
        let slash = p.replace('\\', "/");
        for form in [p.as_str(), slash.as_str()] {
            out = out.replace(&format!("{form}\\"), "");
            out = out.replace(&format!("{form}/"), "");
        }
    }
    out
}

fn as_i64(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_i64).or_else(|| {
        value
            .and_then(Value::as_u64)
            .and_then(|n| i64::try_from(n).ok())
    })
}

fn as_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

fn add_opt(slot: &mut Option<i64>, delta: i64) {
    if delta != 0 {
        *slot = Some(slot.unwrap_or(0) + delta);
    }
}

fn push_log(logs: &mut Vec<Log>, kind: &str, text: &str) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        logs.push(Log::new(kind, trimmed));
    }
}

fn push_detail(logs: &mut Vec<Log>, kind: &str, text: &str, detail: ActivityDetail) {
    logs.push(Log::with_detail(kind, text.trim(), detail));
}

fn decode_json_line(line: &str, logs: &mut Vec<Log>) -> Option<Value> {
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

/// Finds a JSON object or array in a model's final message: the whole text,
/// a fenced block, or the outermost `{...}` braces. Matches Go's `ExtractJSON`.
pub fn extract_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let try_parse = |candidate: &str| -> Option<Value> {
        let s = candidate.trim();
        if s.starts_with(['{', '[']) {
            serde_json::from_str::<Value>(s).ok()
        } else {
            None
        }
    };
    if let Some(val) = try_parse(trimmed) {
        return Some(val);
    }
    if let Some(start) = trimmed.find("```") {
        let mut rest = &trimmed[start + 3..];
        if let Some(nl) = rest.find('\n') {
            rest = &rest[nl + 1..];
        }
        if let Some(end) = rest.find("```")
            && let Some(val) = try_parse(&rest[..end])
        {
            return Some(val);
        }
    }
    if let (Some(i), Some(k)) = (trimmed.find('{'), trimmed.rfind('}'))
        && k > i
    {
        return try_parse(&trimmed[i..=k]);
    }
    None
}

fn error_message_from_value(value: Option<&Value>) -> String {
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

fn tool_summary(name: &str, input: Option<&Value>, strip: &[String]) -> String {
    let str_field = |k: &str| -> &str {
        input
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    match name {
        "Read" => {
            let mut s = format!("Read {}", base_name(str_field("file_path")));
            let pg = str_field("pages");
            if !pg.is_empty() {
                s.push_str(&format!(" (pages {pg})"));
            }
            s
        }
        "view_file" | "read_file" => {
            let p = [
                str_field("AbsolutePath"),
                str_field("Path"),
                str_field("file_path"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
            format!("Read {}", base_name(p))
        }
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let p = [str_field("file_path"), str_field("notebook_path")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            format!("{name} {}", short_path(p))
        }
        "write_to_file" => format!("Write {}", short_path(str_field("TargetFile"))),
        "replace_file_content" | "multi_replace_file_content" | "sed_file" => {
            format!("Edit {}", short_path(str_field("TargetFile")))
        }
        "Glob" => format!("Glob {}", str_field("pattern")),
        "find_by_name" => format!("Find {}", clip(str_field("name"), 80)),
        "Grep" | "grep_search" => {
            let q = [str_field("pattern"), str_field("query")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            format!("Grep {}", clip(q, 80))
        }
        "Bash" | "PowerShell" => {
            let cmd = strip_prefixes(str_field("command"), strip);
            format!("Run {}", clip(first_line(&cmd), 120))
        }
        "run_command" => {
            let cmd = strip_prefixes(str_field("CommandLine"), strip);
            format!("Run {}", clip(first_line(&cmd), 120))
        }
        "WebSearch" | "search_web" => format!("WebSearch {}", clip(str_field("query"), 100)),
        "WebFetch" | "read_url_content" => {
            let u = [str_field("url"), str_field("Url")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            format!("WebFetch {}", clip(u, 120))
        }
        "TodoWrite" => "Update plan".to_owned(),
        "Task" | "Agent" => format!("Subagent: {}", clip(str_field("description"), 80)),
        _ => name.to_owned(),
    }
}

fn opencode_tool_summary(name: &str, input: Option<&Value>, strip: &[String]) -> String {
    let mut mapped = input
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(p) = mapped.get("path").cloned() {
        mapped.insert("file_path".to_owned(), p);
    }
    if let Some(p) = mapped.get("filePath").cloned() {
        mapped.insert("file_path".to_owned(), p);
    }
    let val = Value::Object(mapped);
    match name {
        "read" => tool_summary("Read", Some(&val), strip),
        "write" => tool_summary("Write", Some(&val), strip),
        "edit" | "patch" | "multiedit" => tool_summary("Edit", Some(&val), strip),
        "bash" => tool_summary("Bash", Some(&val), strip),
        "glob" => tool_summary("Glob", Some(&val), strip),
        "grep" => tool_summary("Grep", Some(&val), strip),
        "webfetch" => tool_summary("WebFetch", Some(&val), strip),
        "websearch" => tool_summary("WebSearch", Some(&val), strip),
        "todowrite" | "todoread" => "Update plan".to_owned(),
        "task" => tool_summary("Task", Some(&val), strip),
        "list" => {
            let p = val.get("file_path").and_then(Value::as_str).unwrap_or("");
            format!("List {}", short_path(p))
        }
        _ => name.to_owned(),
    }
}

// ---------------------------------------------------------------- Claude

struct PendingTool {
    name: String,
    target: Option<String>,
    summary: String,
    started_at: Instant,
    parent_call_id: Option<String>,
}

enum ClaudeBlock {
    Thinking { started_at: Instant },
    Text,
    ToolUse,
    Other,
}

#[derive(Default)]
struct ClaudeParser {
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

fn tool_result_text(item: &Value) -> String {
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
                    super::quota::observe_claude(info);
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

// ---------------------------------------------------------------- Codex

struct CodexPendingItem {
    target: Option<String>,
    summary: String,
    started_at: Instant,
}

#[derive(Default)]
struct CodexParser {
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

// ---------------------------------------------------------------- OpenCode

struct OpenCodeParser {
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
    fn new(name: &str, strip: Vec<String>) -> Self {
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

fn opencode_duration_ms(part: Option<&Value>, state: Option<&Value>) -> Option<u64> {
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

#[derive(Default)]
struct AgyStepUsage {
    input: i64,
    output: i64,
    cache_read: i64,
    cache_write: i64,
    cached_output: i64,
}

#[derive(Default)]
struct AntigravityParser {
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

// ---------------------------------------------------------------- Copilot

#[derive(Default)]
struct CopilotParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    final_text: String,
    error: Option<String>,
    session: String,
    model: String,
    usage: Usage,
}

fn copilot_tool_name(name: &str) -> &str {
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

// ---------------------------------------------------------------- Cursor

#[derive(Default)]
struct CursorParser {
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

fn cursor_tool_name(key: &str) -> String {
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

// ---------------------------------------------------------------- Cline

#[derive(Default)]
struct ClineParser {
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

fn cline_tool_name(name: &str) -> &str {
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

// ---------------------------------------------------------------- Kiro

/// Kiro answers in plain text, one paragraph per line, with ANSI codes and
/// `"Using tool: ..."` lines mixed in.
#[derive(Default)]
pub struct KiroParser {
    logs: Vec<Log>,
    text: String,
    usage: Usage,
}

impl Parser for KiroParser {
    fn line(&mut self, line: &str) {
        let cleaned = strip_ansi(line);
        let mut line = cleaned.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        if let Some(idx) = trimmed.find("Using tool:") {
            add_opt(&mut self.usage.tool_calls, 1);
            let tool = trimmed[idx + "Using tool:".len()..].trim();
            push_log(&mut self.logs, "tool", &clip(tool, 200));
            return;
        }
        if self.text.is_empty() {
            line = trimmed.strip_prefix("> ").unwrap_or(trimmed);
            if line.is_empty() {
                return;
            }
        }
        self.text.push_str(line);
        self.text.push('\n');
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn finish(mut self: Box<Self>) -> StreamResult {
        let trimmed = self.text.trim().to_owned();
        if trimmed.is_empty() {
            return StreamResult {
                error: Some("kiro ended without an answer".to_owned()),
                usage: (!self.usage.is_empty()).then_some(self.usage),
                ..StreamResult::default()
            };
        }
        push_log(&mut self.logs, "text", &clip(&trimmed, MAX_LOG_CHARS));
        let structured = extract_json(&trimmed);
        StreamResult {
            text: trimmed,
            structured,
            usage: (!self.usage.is_empty()).then_some(self.usage),
            ..StreamResult::default()
        }
    }
}

// ------------------------------------------------- Plain text / JSON agents

/// Plain-text CLI output (Aider, Goose, Crush, Amp): accumulates stdout and
/// extracts a trailing JSON object for structured jobs.
#[derive(Default)]
pub struct PlainTextParser {
    logs: Vec<Log>,
    text: String,
}

impl Parser for PlainTextParser {
    fn line(&mut self, line: &str) {
        self.text.push_str(&strip_ansi(line));
        self.text.push('\n');
    }

    fn take_logs(&mut self) -> Vec<Log> {
        std::mem::take(&mut self.logs)
    }

    fn finish(mut self: Box<Self>) -> StreamResult {
        let trimmed = self.text.trim().to_owned();
        if trimmed.is_empty() {
            return StreamResult {
                error: Some("the CLI ended without an answer".to_owned()),
                ..StreamResult::default()
            };
        }
        push_log(&mut self.logs, "text", &clip(&trimmed, MAX_LOG_CHARS));
        StreamResult {
            structured: extract_json(&trimmed),
            text: trimmed,
            ..StreamResult::default()
        }
    }
}

#[derive(Default)]
struct JsonAgentState {
    logs: Vec<Log>,
    text: String,
    session: String,
    model: String,
    usage: Usage,
    error: Option<String>,
}

fn json_number(value: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_i64))
}

fn parse_usage(value: &Value) -> Usage {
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

fn add_usage_values(target: &mut Usage, usage: &Usage) {
    target.input_tokens += usage.input_tokens;
    target.output_tokens += usage.output_tokens;
    if let Some(tokens) = usage.cache_read_tokens {
        *target.cache_read_tokens.get_or_insert(0) += tokens;
    }
    if let Some(tokens) = usage.cache_write_tokens {
        *target.cache_write_tokens.get_or_insert(0) += tokens;
    }
}

fn absorb_usage(target: &mut Usage, value: &Value) {
    add_usage_values(target, &parse_usage(value));
}

/// Fold one Qwen/Grok JSON event into the running answer state.
fn apply_json_event(value: &Value, state: &mut JsonAgentState) {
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
    fn new(label: &'static str) -> Self {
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

pub fn parser(provider: &str) -> Box<dyn Parser> {
    parser_with_strip(provider, Vec::new())
}

pub fn parser_with_strip(provider: &str, strip: Vec<String>) -> Box<dyn Parser> {
    match provider {
        "claude" => Box::new(ClaudeParser {
            strip,
            ..ClaudeParser::default()
        }),
        "codex" => Box::new(CodexParser {
            strip,
            ..CodexParser::default()
        }),
        "antigravity" => Box::new(AntigravityParser {
            strip,
            ..AntigravityParser::default()
        }),
        "opencode" => Box::new(OpenCodeParser::new("opencode", strip)),
        "kilo" => Box::new(OpenCodeParser::new("kilo", strip)),
        "copilot" => Box::new(CopilotParser {
            strip,
            ..CopilotParser::default()
        }),
        "cursor" => Box::new(CursorParser {
            strip,
            ..CursorParser::default()
        }),
        "cline" => Box::new(ClineParser {
            strip,
            ..ClineParser::default()
        }),
        "kiro" => Box::new(KiroParser::default()),
        "qwen" => Box::new(JsonAgentParser::new("qwen")),
        "grok" => Box::new(JsonAgentParser::new("grok")),
        "aider" | "goose" | "crush" | "amp" | "deepseek" | "hermes" | "pi" => {
            Box::new(PlainTextParser::default())
        }
        other => Box::new(OpenCodeParser::new(other, strip)),
    }
}

#[cfg(test)]
mod tests {
    use super::{Parser, extract_json, parser};

    #[test]
    fn qwen_result_errors_array_surfaces_real_message() {
        let mut p = parser("qwen");
        p.line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Model 'qmodel_latest' is disabled."]}"#);
        let result = Parser::finish(p);
        assert_eq!(
            result.error.as_deref(),
            Some("Model 'qmodel_latest' is disabled.")
        );
    }

    #[test]
    fn grok_json_object_yields_text_and_session() {
        let mut p = parser("grok");
        p.line(r#"{"text":"The answer","stopReason":"EndTurn","sessionId":"g-1"}"#);
        let result = Parser::finish(p);
        assert_eq!(result.text, "The answer");
        assert_eq!(result.session, "g-1");
        assert!(result.error.is_none());
    }

    #[test]
    fn qwen_message_array_keeps_final_result_session_and_usage() {
        let mut p = parser("qwen");
        p.line(r#"[
            {"type":"system","subtype":"session_start","session_id":"q-1","model":"qwen3-coder-plus"},
            {"type":"assistant","session_id":"q-1","message":{"model":"qwen3-coder-plus","content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"draft"}]}},
            {"type":"result","session_id":"q-1","is_error":false,"result":"final answer","usage":{"input_tokens":20,"output_tokens":7}}
        ]"#);
        let result = Parser::finish(p);
        assert_eq!(result.text, "final answer");
        assert_eq!(result.session, "q-1");
        assert_eq!(result.model, "qwen3-coder-plus");
        let usage = result.usage.unwrap();
        assert_eq!(usage.input_tokens, 20);
        assert_eq!(usage.output_tokens, 7);
    }

    #[test]
    fn qwen_error_result_is_reported() {
        let mut p = parser("qwen");
        p.line(r#"{"type":"result","is_error":true,"result":"boom"}"#);
        let result = Parser::finish(p);
        assert_eq!(result.error.as_deref(), Some("boom"));
    }

    #[test]
    fn plain_text_agent_output_is_trimmed_and_structured() {
        let mut p = parser("aider");
        p.line("\u{1b}[32mApplied edit\u{1b}[0m to src/main.rs");
        p.line(r#"{"answer":"ok"}"#);
        let result = Parser::finish(p);
        assert!(result.text.contains("Applied edit to src/main.rs"));
        assert!(!result.text.contains('\x1b'));
        assert_eq!(result.structured, Some(serde_json::json!({"answer": "ok"})));

        let empty = Parser::finish(parser("crush"));
        assert!(empty.error.is_some());
    }

    #[test]
    fn opencode_events_yield_text_session_usage_and_errors() {
        let mut p = parser("opencode");
        p.line(r#"{"type":"step_start","sessionID":"s-1"}"#);
        p.line(r#"{"type":"text","part":{"text":"Bonjour"},"model":"m-1"}"#);
        p.line(r#"{"type":"step_finish","part":{"reason":"stop","tokens":{"input":12,"output":3},"cost":0.01}}"#);
        let result = Parser::finish(p);
        assert_eq!(result.text, "Bonjour");
        assert_eq!(result.session, "s-1");
        assert_eq!(result.model, "m-1");
        assert_eq!(result.usage.unwrap().input_tokens, 12);
        assert!(result.error.is_none());

        // Nested error.data.message (OpenCode format) and ANSI stripping.
        let mut err_p = parser("opencode");
        err_p.line(r#"{"type":"error","error":{"name":"AuthError","data":{"message":"\u001b[91mYou need to sign in to use this model.\u001b[0m"}}}"#);
        let err = Parser::finish(err_p).error.unwrap();
        assert!(
            err.contains("You need to sign in to use this model."),
            "{err}"
        );
        assert!(!err.contains('\x1b'), "ANSI codes must be stripped: {err}");
    }

    #[test]
    fn codex_stream_extracts_message_thread_id_usage_and_turn_failed() {
        let mut p = parser("codex");
        p.line(r#"{"type":"thread.started","thread_id":"thr-1"}"#);
        p.line(
            r#"{"type":"item.completed","item":{"id":"i1","type":"agent_message","text":"ready"}}"#,
        );
        p.line(r#"{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":20,"output_tokens":5}}"#);
        let result = Parser::finish(p);
        assert_eq!(result.text, "ready");
        assert_eq!(result.session, "thr-1");
        let usage = result.usage.unwrap();
        assert_eq!(usage.input_tokens, 80);
        assert_eq!(usage.cache_read_tokens, Some(20));
        assert!(result.error.is_none());

        let mut fail_p = parser("codex");
        fail_p.line(r#"{"type":"turn.failed","error":{"message":"usage limit reached"}}"#);
        assert!(
            Parser::finish(fail_p)
                .error
                .unwrap()
                .contains("usage limit reached")
        );

        let mut cmd_p = parser("codex");
        cmd_p.line(r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","status":"failed","exit_code":1,"aggregated_output":"boom"}}"#);
        let logs = cmd_p.take_logs();
        assert!(
            logs.iter()
                .any(|l| l.kind == "error" && l.text.contains("Command failed: boom")),
            "expected error log for positive non-zero exit_code, got {logs:?}"
        );
    }

    #[test]
    fn claude_structured_and_errors_are_captured() {
        let mut p = parser("claude");
        p.line(
            r#"{"type":"result","subtype":"success","result":"{\"ok\":true}","is_error":false}"#,
        );
        let result = Parser::finish(p);
        assert_eq!(result.structured.unwrap()["ok"], true);
        assert!(result.error.is_none());

        let mut err_p = parser("claude");
        err_p.line(r#"{"type":"result","subtype":"error_max_turns","is_error":true,"result":""}"#);
        assert!(
            Parser::finish(err_p)
                .error
                .unwrap()
                .contains("error_max_turns")
        );
    }

    #[test]
    fn extract_json_handles_raw_fenced_and_inline() {
        assert_eq!(extract_json(r#"{"a":1}"#).unwrap()["a"], 1);
        assert_eq!(extract_json("```json\n{\"a\":2}\n```").unwrap()["a"], 2);
        assert_eq!(
            extract_json("Result: {\"a\":{\"b\":3}} ok").unwrap()["a"]["b"],
            3
        );
        assert!(extract_json("no json here").is_none());
    }

    #[test]
    fn claude_partial_stream_dedups_and_pairs_tool_results() {
        use super::{ActivityDetail, MAX_PREVIEW_BYTES};
        let mut p = parser("claude");
        p.line(r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":4}}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Plan "}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"next"}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"text"}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello "}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"world"}}}"#);
        p.line(r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":7}}}"#);
        let live_usage = p
            .take_usage()
            .expect("expected live usage from stream_event");
        assert_eq!(live_usage.input_tokens, 10);
        assert_eq!(live_usage.output_tokens, 7);
        assert_eq!(live_usage.cache_read_tokens, Some(4));

        // Final assistant message repeats thinking + text; dedup must skip duplicates.
        p.line(r#"{"type":"assistant","parent_tool_use_id":"parent-1","message":{"content":[{"type":"thinking","thinking":"Plan next"},{"type":"text","text":"Hello world"},{"type":"tool_use","id":"tu-1","name":"Write","input":{"file_path":"/c/study/lessons/01/lesson.md"}},{"type":"tool_use","id":"tu-2","name":"TodoWrite","input":{"todos":[{"content":"Write intro","status":"completed"},{"content":"Add diagram","status":"in_progress"}]}}]}}"#);
        let big = "x".repeat(4000);
        p.line(&format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"tu-1","is_error":false,"content":"{big}"}},{{"type":"tool_result","tool_use_id":"tu-2","is_error":true,"content":"todo failed"}}]}}}}"#
        ));
        let logs = p.take_logs();

        let text_deltas: Vec<&str> = logs
            .iter()
            .filter(|l| matches!(l.detail, Some(ActivityDetail::Text { delta: true })))
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(text_deltas, vec!["Hello ", "world"]);
        assert!(
            logs.iter()
                .all(|l| !matches!(l.detail, Some(ActivityDetail::Text { delta: false }))),
            "assistant text should not double-emit after stream_event"
        );
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Thinking {
                delta: false,
                duration_ms: Some(_)
            })
        )));
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::FileChanged { action, target_ref: Some(r), .. })
            if action == "write" && r == "tu-1"
        )));
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Substep { checklist: Some(items), .. })
            if items.len() == 2 && items[0].status == "completed" && items[1].status == "in_progress"
        )));
        let end_ok = logs
            .iter()
            .find(|l| {
                matches!(
                    &l.detail,
                    Some(ActivityDetail::Tool { call_id, phase, .. })
                    if call_id == "tu-1" && phase == "end"
                )
            })
            .expect("paired success tool_result");
        if let Some(ActivityDetail::Tool {
            duration_ms,
            preview,
            exit_code,
            parent_call_id,
            ..
        }) = &end_ok.detail
        {
            assert!(duration_ms.is_some());
            assert_eq!(*exit_code, None);
            assert_eq!(parent_call_id.as_deref(), Some("parent-1"));
            assert!(preview.as_deref().unwrap().len() <= MAX_PREVIEW_BYTES);
        }
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Tool { call_id, phase, exit_code: Some(1), .. })
            if call_id == "tu-2" && phase == "end"
        )));
    }

    #[test]
    fn codex_parses_reasoning_todos_file_changes_and_live_usage() {
        use super::{ActivityDetail, MAX_PREVIEW_BYTES};
        let mut p = parser("codex");
        p.line(r#"{"type":"item.started","item":{"id":"r1","type":"reasoning"}}"#);
        p.line(r#"{"type":"item.completed","item":{"id":"r1","type":"reasoning","text":"Checking files"}}"#);
        p.line(r#"{"type":"item.completed","item":{"id":"t1","type":"todo_list","items":[{"text":"Parse","completed":true},{"text":"Verify","completed":false}]}}"#);
        p.line(r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"cargo test"}}"#);
        let big = "a".repeat(3500);
        p.line(&format!(
            r#"{{"type":"item.completed","item":{{"id":"c1","type":"command_execution","command":"cargo test","status":"failed","exit_code":2,"aggregated_output":"{big}"}}}}"#
        ));
        p.line(r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","changes":[{"kind":"add","path":"/x/study/a.md"}]}}"#);
        p.line(r#"{"type":"turn.completed","usage":{"input_tokens":50,"cached_input_tokens":10,"output_tokens":12}}"#);

        let logs = p.take_logs();
        let live_usage = p.take_usage().expect("expected codex live usage");
        assert_eq!(live_usage.input_tokens, 40);
        assert_eq!(live_usage.output_tokens, 12);
        assert_eq!(live_usage.cache_read_tokens, Some(10));

        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Thinking {
                delta: false,
                duration_ms: Some(_)
            })
        ) && l.text == "Checking files"));
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Substep { checklist: Some(items), .. })
            if items.len() == 2 && items[0].status == "completed" && items[1].status == "pending"
        )));
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Tool { call_id, phase, .. })
            if call_id == "c1" && phase == "start"
        )));
        let end = logs
            .iter()
            .find(|l| {
                matches!(
                    &l.detail,
                    Some(ActivityDetail::Tool { call_id, phase, .. })
                    if call_id == "c1" && phase == "end"
                )
            })
            .expect("command end event");
        if let Some(ActivityDetail::Tool {
            exit_code,
            duration_ms,
            preview,
            ..
        }) = &end.detail
        {
            assert_eq!(*exit_code, Some(2));
            assert!(duration_ms.is_some());
            assert!(preview.as_deref().unwrap().len() <= MAX_PREVIEW_BYTES);
        }
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::FileChanged { action, path, .. })
            if action == "write" && path == "a.md"
        )));
    }

    #[test]
    fn opencode_dedups_calls_tracks_times_reasoning_patches_and_usage() {
        use super::{ActivityDetail, MAX_PREVIEW_BYTES};
        let mut p = parser("opencode");
        p.line(r#"{"type":"step_start","sessionID":"s-9"}"#);
        p.line(r#"{"type":"reasoning","part":{"text":"Thinking hard","time":{"start":100,"end":350}}}"#);
        p.line(r#"{"type":"tool_use","part":{"callID":"call-1","tool":"patch","state":{"status":"running","time":{"start":1000}}}}"#);
        let big_diff = "+".repeat(3000);
        p.line(&format!(
            r#"{{"type":"tool_use","part":{{"callID":"call-1","tool":"patch","state":{{"status":"completed","time":{{"start":1000,"end":1420}},"metadata":{{"diff":"{big_diff}","files":["/repo/study/ch1.md"]}}}}}}}}"#
        ));
        // Duplicate completed event for same callID must be ignored.
        p.line(r#"{"type":"tool_use","part":{"callID":"call-1","tool":"patch","state":{"status":"completed","time":{"start":1000,"end":1420}}}}"#);
        p.line(r#"{"type":"step_finish","part":{"reason":"stop","tokens":{"input":20,"output":5,"cache":{"read":8}}}}"#);

        let logs = p.take_logs();
        let usage = p.take_usage().expect("expected opencode step usage");
        assert_eq!(usage.input_tokens, 20);
        assert_eq!(usage.output_tokens, 5);
        assert_eq!(usage.cache_read_tokens, Some(8));
        assert_eq!(usage.tool_calls, Some(1));

        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::Thinking {
                delta: false,
                duration_ms: Some(250)
            })
        )));
        let ends: Vec<_> = logs
            .iter()
            .filter(|l| {
                matches!(
                    &l.detail,
                    Some(ActivityDetail::Tool { call_id, phase, .. })
                    if call_id == "call-1" && phase == "end"
                )
            })
            .collect();
        assert_eq!(ends.len(), 1, "duplicate callID end must be deduped");
        if let Some(ActivityDetail::Tool {
            duration_ms,
            preview,
            ..
        }) = &ends[0].detail
        {
            assert_eq!(*duration_ms, Some(420));
            assert!(preview.as_deref().unwrap().len() <= MAX_PREVIEW_BYTES);
        }
        assert!(logs.iter().any(|l| matches!(
            &l.detail,
            Some(ActivityDetail::FileChanged { action, path, target_ref: Some(r) })
            if action == "patch" && path == "ch1.md" && r == "call-1"
        )));
    }

    #[test]
    fn parser_dispatch_families_are_correct() {
        // Kilo shares the OpenCode parser.
        let mut kilo = parser("kilo");
        kilo.line(r#"{"type":"step_start","sessionID":"s-1"}"#);
        kilo.line(r#"{"type":"text","part":{"text":"hello"}}"#);
        let kilo = Parser::finish(kilo);
        assert_eq!(kilo.text, "hello");
        assert_eq!(kilo.session, "s-1");

        // Unknown ids fall back to the OpenCode parser.
        let mut unknown = parser("not-a-real-provider");
        unknown.line(r#"{"type":"text","part":{"text":"fallback"}}"#);
        assert_eq!(Parser::finish(unknown).text, "fallback");

        // Every plain-text adapter reports an empty run and strips ANSI.
        for id in ["aider", "goose", "crush", "amp", "deepseek", "hermes", "pi"] {
            let empty = Parser::finish(parser(id));
            assert!(empty.error.is_some(), "{id} should report empty output");
            let mut p = parser(id);
            p.line("\u{1b}[31mred\u{1b}[0m");
            assert_eq!(Parser::finish(p).text, "red", "{id}");
        }

        for id in ["qwen", "grok"] {
            let empty = Parser::finish(parser(id));
            assert!(
                empty.error.as_deref().is_some_and(|m| m.contains(id)),
                "{id} should label its empty error"
            );
        }
    }

    #[test]
    fn json_agent_edge_cases() {
        // User-role messages never become the answer.
        let mut p = parser("qwen");
        p.line(r#"{"type":"message","role":"user","content":"ignore me"}"#);
        p.line(r#"{"type":"message","role":"assistant","content":"keep me"}"#);
        assert_eq!(Parser::finish(p).text, "keep me");

        // A null error is not fatal; a real error object is.
        let mut null_error = parser("grok");
        null_error.line(r#"{"text":"fine","error":null}"#);
        let null_error = Parser::finish(null_error);
        assert_eq!(null_error.text, "fine");
        assert!(null_error.error.is_none());

        let mut errored = parser("grok");
        errored.line(r#"{"error":{"message":"boom"}}"#);
        assert_eq!(Parser::finish(errored).error.as_deref(), Some("boom"));

        // Non-JSON lines mixed with events survive as text.
        let mut mixed = parser("qwen");
        mixed.line("plain note");
        mixed.line(r#"{"type":"result","result":"done"}"#);
        assert!(Parser::finish(mixed).text.contains("done"));
    }

    #[test]
    fn parse_usage_maps_provider_aliases() {
        let usage = super::parse_usage(&serde_json::json!({
            "prompt_tokens": 11,
            "completion_tokens": 4,
            "cached_tokens": 3,
            "cache_creation_input_tokens": 2
        }));
        assert_eq!(usage.input_tokens, 11);
        assert_eq!(usage.output_tokens, 4);
        assert_eq!(usage.cache_read_tokens, Some(3));
        assert_eq!(usage.cache_write_tokens, Some(2));
    }
}
