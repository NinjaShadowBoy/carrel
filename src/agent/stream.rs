//! Per-provider CLI stream parsers, ported from Go's `agent/stream.go` and
//! `agent/stream_more.go`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

mod antigravity;
mod claude;
mod cline;
mod codex;
mod copilot;
mod cursor;
mod event;
mod json_agent;
mod opencode;
mod plain;
mod text;
mod tool;

use antigravity::AntigravityParser;
use claude::ClaudeParser;
use cline::ClineParser;
use codex::CodexParser;
use copilot::CopilotParser;
use cursor::CursorParser;
pub use json_agent::JsonAgentParser;
use opencode::OpenCodeParser;
pub use plain::{KiroParser, PlainTextParser};
use text::clip;
pub use text::{clip_bytes, clip_preview, extract_json};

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

pub fn parser(provider: &str) -> Box<dyn Parser> {
    parser_with_strip(provider, Vec::new())
}

pub fn parser_with_strip(provider: &str, strip: Vec<String>) -> Box<dyn Parser> {
    match provider {
        "claude" => Box::new(ClaudeParser::new(strip)),
        "codex" => Box::new(CodexParser::new(strip)),
        "antigravity" => Box::new(AntigravityParser::new(strip)),
        "opencode" => Box::new(OpenCodeParser::new("opencode", strip)),
        "kilo" => Box::new(OpenCodeParser::new("kilo", strip)),
        "copilot" => Box::new(CopilotParser::new(strip)),
        "cursor" => Box::new(CursorParser::new(strip)),
        "cline" => Box::new(ClineParser::new(strip)),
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
mod tests;
