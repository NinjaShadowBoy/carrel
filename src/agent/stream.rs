//! Per-provider CLI stream parsers, ported from Go's `agent/stream.go` and
//! `agent/stream_more.go`.

use super::detect::provider_name;
use super::fallback::strip_ansi;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const MAX_LOG_CHARS: usize = 2000;

#[derive(Clone, Debug)]
pub struct Log {
    pub kind: String,
    pub text: String,
}

impl Log {
    pub fn new(kind: &str, text: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            text: clip(text, MAX_LOG_CHARS),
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
    fn finish(self: Box<Self>) -> StreamResult;
}

fn clip(text: &str, max: usize) -> String {
    crate::fsutil::clip_text(text, max)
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
    usage_by_model: BTreeMap<String, Usage>,
    tool_calls: i64,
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
            "rate_limit_event" => {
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
                let sub = ev
                    .get("parent_tool_use_id")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty());
                if let Some(items) = ev
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for item in items {
                        let ctype = item.get("type").and_then(Value::as_str).unwrap_or("");
                        match ctype {
                            "text" => {
                                if let Some(text) = item.get("text").and_then(Value::as_str) {
                                    if !sub {
                                        self.last_text = text.to_owned();
                                    }
                                    push_log(&mut self.logs, "text", &clip(text, MAX_LOG_CHARS));
                                }
                            }
                            "tool_use" => {
                                let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                                if name == "StructuredOutput" {
                                    self.tool_so = item.get("input").cloned();
                                    push_log(&mut self.logs, "info", "Structured output returned");
                                    continue;
                                }
                                self.tool_calls += 1;
                                push_log(
                                    &mut self.logs,
                                    "tool",
                                    &tool_summary(name, item.get("input"), &self.strip),
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
            "user" => {
                if let Some(items) = ev
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for item in items {
                        if item.get("type").and_then(Value::as_str) == Some("tool_result")
                            && item.get("is_error").and_then(Value::as_bool) == Some(true)
                        {
                            let raw = match item.get("content") {
                                Some(Value::String(s)) => s.clone(),
                                Some(Value::Array(arr)) => arr
                                    .iter()
                                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                                    .collect::<String>(),
                                Some(other) => other.to_string(),
                                None => String::new(),
                            };
                            push_log(&mut self.logs, "error", &clip(first_line(&raw), 300));
                        }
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
                    self.usage = Some(total);
                } else if let Some(u) = ev.get("usage") {
                    let trips = u
                        .get("iterations")
                        .and_then(Value::as_array)
                        .map(|a| a.len() as i64)
                        .filter(|&n| n > 0)
                        .unwrap_or(num_turns);
                    self.usage = Some(Usage {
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
                    });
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

#[derive(Default)]
struct CodexParser {
    strip: Vec<String>,
    logs: Vec<Log>,
    last_text: String,
    error: Option<String>,
    done: bool,
    session: String,
    usage: Usage,
    tool_ids: HashSet<String>,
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
                let started = kind == "item.started";
                let completed = kind == "item.completed";
                if matches!(
                    it_type,
                    "command_execution" | "mcp_tool_call" | "file_change" | "web_search"
                ) && let Some(id) = it.get("id").and_then(Value::as_str)
                    && self.tool_ids.insert(id.to_owned())
                {
                    add_opt(&mut self.usage.tool_calls, 1);
                }
                match it_type {
                    "agent_message" => {
                        if completed && let Some(text) = it.get("text").and_then(Value::as_str) {
                            self.last_text = text.to_owned();
                            push_log(&mut self.logs, "text", &clip(text, MAX_LOG_CHARS));
                        }
                    }
                    "command_execution" => {
                        if started {
                            let cmd = it.get("command").and_then(Value::as_str).unwrap_or("");
                            let cleaned = strip_prefixes(cmd, &self.strip);
                            push_log(
                                &mut self.logs,
                                "tool",
                                &format!("Run {}", clip(first_line(&cleaned), 120)),
                            );
                        } else if completed
                            && it.get("status").and_then(Value::as_str) == Some("failed")
                            && as_i64(it.get("exit_code")).is_none_or(|c| c < 0)
                        {
                            let out = it
                                .get("aggregated_output")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            push_log(
                                &mut self.logs,
                                "error",
                                &format!("Command failed: {}", clip(first_line(out), 300)),
                            );
                        }
                    }
                    "file_change" => {
                        if completed
                            && let Some(changes) = it.get("changes").and_then(Value::as_array)
                        {
                            for c in changes {
                                let verb = match c.get("kind").and_then(Value::as_str).unwrap_or("")
                                {
                                    "add" => "Write",
                                    "delete" => "Delete",
                                    _ => "Edit",
                                };
                                let p = c.get("path").and_then(Value::as_str).unwrap_or("");
                                push_log(
                                    &mut self.logs,
                                    "tool",
                                    &format!("{verb} {}", short_path(p)),
                                );
                            }
                        }
                    }
                    "mcp_tool_call" => {
                        if started {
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
                            push_log(&mut self.logs, "tool", &clip(&s, 120));
                        } else if completed {
                            let msg = error_message_from_value(it.get("error"));
                            if !msg.is_empty() {
                                push_log(&mut self.logs, "error", &clip(&msg, 300));
                            }
                        }
                    }
                    "web_search" => {
                        if completed
                            && let Some(q) = it.get("query").and_then(Value::as_str)
                            && !q.is_empty()
                        {
                            push_log(
                                &mut self.logs,
                                "tool",
                                &format!("WebSearch {}", clip(q, 100)),
                            );
                        }
                    }
                    "error" => {
                        if completed {
                            let msg = it.get("message").and_then(Value::as_str).unwrap_or("");
                            push_log(
                                &mut self.logs,
                                "info",
                                &format!("Codex: {}", clip(first_line(msg), 300)),
                            );
                        }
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

// ---------------------------------------------------------------- Antigravity

#[derive(Clone, Copy, Default)]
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
                    "agent_response" => {
                        if let Some(delta) = su.get("text_delta").and_then(Value::as_str)
                            && !delta.is_empty()
                        {
                            self.last_text.push_str(delta);
                            push_log(&mut self.logs, "text", &clip(delta, MAX_LOG_CHARS));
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
                        push_log(
                            &mut self.logs,
                            "tool",
                            &tool_summary(name, params, &self.strip),
                        );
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

// ---------------------------------------------------------------- OpenCode / Kilo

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
        }
    }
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
            "text" => {
                if let Some(text) = part
                    .and_then(|p| p.get("text"))
                    .or_else(|| ev.get("text"))
                    .and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.step.push_str(text);
                    push_log(&mut self.logs, "text", &clip(text, MAX_LOG_CHARS));
                }
            }
            "tool_use" => {
                add_opt(&mut self.usage.tool_calls, 1);
                let tool = part
                    .and_then(|p| p.get("tool"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let state = part.and_then(|p| p.get("state"));
                push_log(
                    &mut self.logs,
                    "tool",
                    &opencode_tool_summary(tool, state.and_then(|s| s.get("input")), &self.strip),
                );
                if state.and_then(|s| s.get("status")).and_then(Value::as_str) == Some("error")
                    && let Some(err) = state.and_then(|s| s.get("error")).and_then(Value::as_str)
                    && !err.is_empty()
                {
                    push_log(
                        &mut self.logs,
                        "info",
                        &clip(&format!("{tool} failed: {}", strip_ansi(err)), 300),
                    );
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
                        if ct.is_empty() || ct == "text" {
                            if let Some(t) = c.get("text").and_then(Value::as_str) {
                                sb.push_str(t);
                            }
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
        other => Box::new(OpenCodeParser::new(other, strip)),
    }
}

#[cfg(test)]
mod tests {
    use super::{Parser, extract_json, parser};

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

        // Nested error.data.message (OpenCode/Kilo format) and ANSI stripping.
        let mut err_p = parser("kilo");
        err_p.line(r#"{"type":"error","error":{"name":"AuthError","data":{"message":"\u001b[91mYou need to sign in to use this model.\u001b[0m"}}}"#);
        let err = Parser::finish(err_p).error.unwrap();
        assert!(
            err.contains("You need to sign in to use this model."),
            "{err}"
        );
        assert!(!err.contains('\x1b'), "ANSI codes must be stripped: {err}");
    }

    #[test]
    fn antigravity_stream_extracts_response_deltas_session_and_missing_result() {
        let mut p = parser("antigravity");
        p.line(r#"{"event":"init","conversation_id":"c123"}"#);
        p.line(r#"{"event":"step_update","step_update":{"conversation_id":"c123","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"ready"}}"#);
        p.line(r#"{"event":"result","result":{"conversation_id":"c123","status":"SUCCESS","response":"ready","num_turns":1,"duration_seconds":1.5}}"#);
        let result = Parser::finish(p);
        assert_eq!(result.text, "ready");
        assert_eq!(result.session, "c123");
        assert!(result.error.is_none());

        // No result event (e.g. auth required on stderr) reports an error instead of silent empty text.
        let empty = parser("antigravity");
        let res = Parser::finish(empty);
        assert_eq!(
            res.error.as_deref(),
            Some("antigravity ended without a result")
        );
    }

    #[test]
    fn copilot_stream_extracts_content_session_model_and_errors() {
        let mut p = parser("copilot");
        p.line(r#"{"type":"session.tools_updated","data":{"model":"gpt-4.1"}}"#);
        p.line(r#"{"type":"assistant.message","data":{"content":"ready"}}"#);
        p.line(r#"{"type":"result","sessionId":"5e93143d","exitCode":0}"#);
        let result = Parser::finish(p);
        assert_eq!(result.text, "ready");
        assert_eq!(result.session, "5e93143d");
        assert_eq!(result.model, "gpt-4.1");
        assert!(result.error.is_none());

        let mut err_p = parser("copilot");
        err_p.line(r#"{"type":"session.error","data":{"message":"Model not available"}}"#);
        err_p.line(r#"{"type":"result","sessionId":"s","exitCode":1}"#);
        assert!(
            Parser::finish(err_p)
                .error
                .unwrap()
                .contains("Model not available")
        );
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
}
