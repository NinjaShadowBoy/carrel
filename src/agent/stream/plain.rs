//! CLIs that answer in plain text: Kiro, Aider, Goose, Crush, Amp and others.

use super::event::{add_opt, push_log};
use super::text::{clip, extract_json};
use super::{Log, MAX_LOG_CHARS, Parser, StreamResult, Usage};
use crate::agent::fallback::strip_ansi;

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
