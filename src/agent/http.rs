//! Direct OpenAI-compatible streaming HTTP runner (`POST /chat/completions`).
//! Uses `ureq` (already a crate dependency) with zero extra crates.

use super::run::{Result as RunResult, Spec};
use super::stream::{ActivityDetail, Log, Usage, extract_json};
use crate::config::Config;
use crate::procutil::CancelToken;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpConfig {
    pub endpoint: String,
    pub api_key: String,
    pub model: String,
}

impl HttpConfig {
    pub fn is_configured(&self) -> bool {
        !self.endpoint.is_empty()
    }
}

fn non_empty_str(settings: &Value, key: &str, env_key: &str) -> String {
    if let Some(val) = settings
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return val.to_owned();
    }
    std::env::var(env_key)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

/// Resolve OpenAI-compatible HTTP configuration from settings with env fallbacks.
pub fn resolve_config(settings: &Value) -> HttpConfig {
    HttpConfig {
        endpoint: non_empty_str(settings, "http_endpoint", "CARREL_HTTP_URL"),
        api_key: non_empty_str(settings, "http_api_key", "CARREL_HTTP_API_KEY"),
        model: non_empty_str(settings, "http_model", "CARREL_HTTP_MODEL"),
    }
}

/// Resolve directly from the active config file plus environment variables.
pub fn active_config() -> HttpConfig {
    resolve_config(&Config::load().settings)
}

/// Normalize a base endpoint (e.g. `http://127.0.0.1:11434/v1`) to `/chat/completions`.
pub fn chat_completions_url(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

/// Scrub any occurrence of the configured API key from diagnostic strings.
pub fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_owned();
    }
    text.replace(secret, "[REDACTED]")
}

fn schema_note(schema: &str) -> String {
    let compact = serde_json::from_str::<Value>(schema)
        .ok()
        .and_then(|v| serde_json::to_string(&v).ok())
        .unwrap_or_else(|| schema.trim().to_owned());
    format!(
        "\n\n## Output format\n\nReply with only a JSON object that matches this JSON schema, with no extra text and no code fence:\n\n{compact}\n"
    )
}

fn build_body(spec: &Spec, model: &str, with_schema: bool) -> Value {
    let mut messages = Vec::with_capacity(2);
    if !spec.system_prompt.trim().is_empty() {
        messages.push(json!({
            "role": "system",
            "content": spec.system_prompt,
        }));
    }
    let mut user_content = spec.prompt.clone();
    let has_schema = !spec.schema.trim().is_empty();
    if has_schema && !with_schema {
        user_content.push_str(&schema_note(&spec.schema));
    }
    messages.push(json!({
        "role": "user",
        "content": user_content,
    }));
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if has_schema
        && with_schema
        && let Ok(parsed_schema) = serde_json::from_str::<Value>(&spec.schema)
    {
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": {
                "name": "carrel_response",
                "schema": parsed_schema,
            },
        });
    }
    body
}

fn rejects_json_schema(status: u16, body: &str) -> bool {
    if !matches!(status, 400 | 422) {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("response_format")
        || lower.contains("json_schema")
        || (lower.contains("schema") && lower.contains("not support"))
        || (lower.contains("schema") && lower.contains("unsupported"))
}

fn parse_usage(u: &Value) -> Usage {
    let get_i64 = |v: Option<&Value>| {
        v.and_then(Value::as_i64).or_else(|| {
            v.and_then(Value::as_u64)
                .and_then(|n| i64::try_from(n).ok())
        })
    };
    let input = get_i64(u.get("prompt_tokens"))
        .or_else(|| get_i64(u.get("input_tokens")))
        .unwrap_or(0);
    let output = get_i64(u.get("completion_tokens"))
        .or_else(|| get_i64(u.get("output_tokens")))
        .unwrap_or(0);
    let cached = get_i64(
        u.get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens")),
    )
    .or_else(|| get_i64(u.get("cached_tokens")));
    let reasoning = get_i64(
        u.get("completion_tokens_details")
            .and_then(|d| d.get("reasoning_tokens")),
    );
    Usage {
        input_tokens: input.saturating_sub(cached.unwrap_or(0)).max(0),
        output_tokens: output,
        cache_read_tokens: cached,
        cached_output: reasoning,
        turns: Some(1),
        llm_trips: Some(1),
        ..Usage::default()
    }
}

fn check_stop(cancel: Option<&CancelToken>, deadline: Instant) -> Result<(), String> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err("cancelled".to_owned());
    }
    if Instant::now() >= deadline {
        return Err("http timed out".to_owned());
    }
    Ok(())
}

/// Entry point wired from `RealRunner` and `RealProbe::test("http")`.
pub fn run_http(
    spec: Spec,
    emit: &mut dyn FnMut(Log),
    emit_usage: &mut dyn FnMut(Usage),
) -> Result<RunResult, String> {
    let cfg = active_config();
    run_http_with_config(spec, &cfg, emit, emit_usage)
}

/// Run an OpenAI-compatible streaming completion against an explicit `HttpConfig`.
pub fn run_http_with_config(
    spec: Spec,
    cfg: &HttpConfig,
    emit: &mut dyn FnMut(Log),
    emit_usage: &mut dyn FnMut(Usage),
) -> Result<RunResult, String> {
    if cfg.endpoint.trim().is_empty() {
        return Err("HTTP endpoint is not configured".to_owned());
    }
    if !spec.no_tools {
        return Err("HTTP provider only supports single-shot no_tools jobs".to_owned());
    }
    let model = if !spec.model.trim().is_empty() {
        spec.model.trim().to_owned()
    } else if !cfg.model.trim().is_empty() {
        cfg.model.trim().to_owned()
    } else {
        "default".to_owned()
    };
    let timeout = spec.timeout.unwrap_or(DEFAULT_HTTP_TIMEOUT);
    let deadline = Instant::now() + timeout;
    let cancel = spec.cancel.as_ref();
    check_stop(cancel, deadline)?;

    let url = chat_completions_url(&cfg.endpoint);
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10).min(timeout)))
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build(),
    );

    emit(Log::new(
        "info",
        &redact_secret(
            &format!("Connecting to HTTP endpoint (model {model})"),
            &cfg.api_key,
        ),
    ));

    let send_once = |with_schema: bool| -> Result<ureq::http::Response<ureq::Body>, String> {
        let mut req = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream, application/json")
            .header("User-Agent", "carrel");
        if !cfg.api_key.is_empty() {
            req = req.header("Authorization", &format!("Bearer {}", cfg.api_key));
        }
        let body = build_body(&spec, &model, with_schema);
        req.send_json(body)
            .map_err(|err| redact_secret(&format!("HTTP request failed: {err}"), &cfg.api_key))
    };

    let has_schema = !spec.schema.trim().is_empty();
    let mut resp = send_once(has_schema)?;
    let mut status = resp.status().as_u16();
    if has_schema && matches!(status, 400 | 422) {
        let err_body = resp.body_mut().read_to_string().unwrap_or_default();
        if rejects_json_schema(status, &err_body) {
            check_stop(cancel, deadline)?;
            emit(Log::new(
                "info",
                "Endpoint rejected json_schema response_format; retrying with prompt schema",
            ));
            resp = send_once(false)?;
            status = resp.status().as_u16();
        } else {
            return Err(redact_secret(
                &format!(
                    "HTTP {status}: {}",
                    super::stream::clip_bytes(err_body.trim(), 500)
                ),
                &cfg.api_key,
            ));
        }
    }
    if !(200..300).contains(&status) {
        let err_body = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(redact_secret(
            &format!(
                "HTTP {status}: {}",
                super::stream::clip_bytes(err_body.trim(), 500)
            ),
            &cfg.api_key,
        ));
    }

    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let started_at = Instant::now();
    let mut full_text = String::new();
    let mut resolved_model = model.clone();
    let mut usage: Option<Usage> = None;

    if content_type.contains("application/json") && !content_type.contains("text/event-stream") {
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|err| redact_secret(&format!("HTTP read failed: {err}"), &cfg.api_key))?;
        let val: Value = serde_json::from_str(&body)
            .map_err(|err| redact_secret(&format!("HTTP invalid JSON: {err}"), &cfg.api_key))?;
        if let Some(m) = val.get("model").and_then(Value::as_str)
            && !m.is_empty()
        {
            resolved_model = m.to_owned();
        }
        if let Some(text) = val
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
        {
            full_text = text.to_owned();
            emit(Log::delta(
                "text",
                text,
                ActivityDetail::Text { delta: true },
            ));
        }
        if let Some(u) = val.get("usage").filter(|u| u.is_object()) {
            let mut parsed = parse_usage(u);
            parsed.duration_ms = Some(started_at.elapsed().as_millis() as i64);
            emit_usage(parsed.clone());
            usage = Some(parsed);
        }
    } else {
        let reader = BufReader::new(resp.into_body().into_reader());
        let (tx, rx) = mpsc::sync_channel::<Result<String, String>>(64);
        std::thread::spawn(move || {
            for line in reader.lines() {
                match line {
                    Ok(text) => {
                        if tx.send(Ok(text)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err.to_string()));
                        break;
                    }
                }
            }
        });
        loop {
            check_stop(cancel, deadline)?;
            let line = match rx.recv_timeout(POLL_INTERVAL) {
                Ok(Ok(line)) => line,
                Ok(Err(err)) => {
                    return Err(redact_secret(
                        &format!("HTTP stream error: {err}"),
                        &cfg.api_key,
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(':') {
                continue;
            }
            let Some(data) = trimmed.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                break;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(m) = chunk.get("model").and_then(Value::as_str)
                && !m.is_empty()
            {
                resolved_model = m.to_owned();
            }
            if let Some(delta) = chunk
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("delta"))
            {
                if let Some(reasoning) = delta
                    .get("reasoning_content")
                    .or_else(|| delta.get("reasoning"))
                    .and_then(Value::as_str)
                    && !reasoning.is_empty()
                {
                    emit(Log::delta(
                        "thinking",
                        reasoning,
                        ActivityDetail::Thinking {
                            delta: true,
                            duration_ms: None,
                        },
                    ));
                }
                if let Some(content) = delta.get("content").and_then(Value::as_str)
                    && !content.is_empty()
                {
                    full_text.push_str(content);
                    emit(Log::delta(
                        "text",
                        content,
                        ActivityDetail::Text { delta: true },
                    ));
                }
            }
            if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
                let mut parsed = parse_usage(u);
                parsed.duration_ms = Some(started_at.elapsed().as_millis() as i64);
                emit_usage(parsed.clone());
                usage = Some(parsed);
            }
        }
    }

    let trimmed = full_text.trim().to_owned();
    let structured = if has_schema {
        extract_json(&trimmed)
    } else {
        None
    };
    Ok(RunResult {
        text: trimmed,
        structured,
        session: String::new(),
        model: resolved_model,
        usage,
        usage_by_model: std::collections::BTreeMap::new(),
    })
}

#[cfg(feature = "assistant")]
mod relay {
    use super::*;
    /// Events emitted live by `stream_chat_http` during a chat turn.
    #[derive(Clone, Debug, PartialEq)]
    pub enum ChatStreamEvent {
        Thinking {
            text: String,
            delta: bool,
            duration_ms: Option<u64>,
        },
        Activity {
            kind: String,
            text: String,
            phase: String,
        },
        Delta(String),
        ToolCall {
            id: String,
            name: String,
            arguments: Value,
        },
        Usage {
            input_tokens: i64,
            output_tokens: i64,
            cache_read_tokens: i64,
        },
    }

    #[derive(Default)]
    struct ToolCallAccum {
        id: String,
        name: String,
        args: String,
    }

    fn flush_tool_calls(
        pending: &mut std::collections::BTreeMap<usize, ToolCallAccum>,
        emit: &mut dyn FnMut(ChatStreamEvent) -> bool,
    ) -> bool {
        let items = std::mem::take(pending);
        for (idx, acc) in items {
            if acc.name.is_empty() {
                continue;
            }
            let id = if acc.id.is_empty() {
                format!("call-{idx}")
            } else {
                acc.id
            };
            let arguments = if acc.args.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str::<Value>(&acc.args)
                    .ok()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}))
            };
            if !emit(ChatStreamEvent::ToolCall {
                id,
                name: acc.name,
                arguments,
            }) {
                return false;
            }
        }
        true
    }

    /// Stream an OpenAI-compatible chat turn with function calling (`tools`).
    /// Returning `false` from `emit` cancels the stream immediately.
    pub fn stream_chat_http(
        cfg: &HttpConfig,
        model_override: &str,
        messages: Vec<Value>,
        tools: Vec<Value>,
        timeout: Duration,
        cancel: Option<&CancelToken>,
        emit: &mut dyn FnMut(ChatStreamEvent) -> bool,
    ) -> Result<(), String> {
        if cfg.endpoint.trim().is_empty() {
            return Err("HTTP endpoint is not configured".to_owned());
        }
        let model = if !model_override.trim().is_empty() {
            model_override.trim().to_owned()
        } else if !cfg.model.trim().is_empty() {
            cfg.model.trim().to_owned()
        } else {
            "default".to_owned()
        };
        let deadline = Instant::now() + timeout;
        check_stop(cancel, deadline)?;

        let url = chat_completions_url(&cfg.endpoint);
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(10).min(timeout)))
                .timeout_global(Some(timeout))
                .http_status_as_error(false)
                .build(),
        );

        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true },
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools);
        }

        let mut req = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream, application/json")
            .header("User-Agent", "carrel");
        if !cfg.api_key.is_empty() {
            req = req.header("Authorization", &format!("Bearer {}", cfg.api_key));
        }
        let mut resp = req
            .send_json(body)
            .map_err(|err| redact_secret(&format!("HTTP request failed: {err}"), &cfg.api_key))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let err_body = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(redact_secret(
                &format!(
                    "HTTP {status}: {}",
                    crate::agent::stream::clip_bytes(err_body.trim(), 500)
                ),
                &cfg.api_key,
            ));
        }

        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        if content_type.contains("application/json") && !content_type.contains("text/event-stream")
        {
            let raw = resp
                .body_mut()
                .read_to_string()
                .map_err(|err| redact_secret(&format!("HTTP read failed: {err}"), &cfg.api_key))?;
            let val: Value = serde_json::from_str(&raw)
                .map_err(|err| redact_secret(&format!("HTTP invalid JSON: {err}"), &cfg.api_key))?;
            if let Some(msg) = val
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("message"))
            {
                if let Some(text) = msg.get("content").and_then(Value::as_str)
                    && !text.is_empty()
                    && !emit(ChatStreamEvent::Delta(text.to_owned()))
                {
                    return Ok(());
                }
                if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                    for (idx, tc) in calls.iter().enumerate() {
                        let Some(name) = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        let id = tc
                            .get("id")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map_or_else(|| format!("call-{idx}"), str::to_owned);
                        let arguments = match tc.get("function").and_then(|f| f.get("arguments")) {
                            Some(Value::String(s)) => serde_json::from_str::<Value>(s)
                                .ok()
                                .filter(Value::is_object)
                                .unwrap_or_else(|| json!({})),
                            Some(v) if v.is_object() => v.clone(),
                            _ => json!({}),
                        };
                        if !emit(ChatStreamEvent::ToolCall {
                            id,
                            name: name.to_owned(),
                            arguments,
                        }) {
                            return Ok(());
                        }
                    }
                }
            }
            if let Some(u) = val.get("usage").filter(|u| u.is_object()) {
                let parsed = parse_usage(u);
                let _ = emit(ChatStreamEvent::Usage {
                    input_tokens: parsed.input_tokens,
                    output_tokens: parsed.output_tokens,
                    cache_read_tokens: parsed.cache_read_tokens.unwrap_or(0),
                });
            }
            return Ok(());
        }

        let reader = BufReader::new(resp.into_body().into_reader());
        let (tx, rx) = mpsc::sync_channel::<Result<String, String>>(64);
        std::thread::spawn(move || {
            for line in reader.lines() {
                match line {
                    Ok(text) => {
                        if tx.send(Ok(text)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err.to_string()));
                        break;
                    }
                }
            }
        });

        let mut pending_calls: std::collections::BTreeMap<usize, ToolCallAccum> =
            std::collections::BTreeMap::new();
        loop {
            check_stop(cancel, deadline)?;
            let line = match rx.recv_timeout(POLL_INTERVAL) {
                Ok(Ok(line)) => line,
                Ok(Err(err)) => {
                    return Err(redact_secret(
                        &format!("HTTP stream error: {err}"),
                        &cfg.api_key,
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(':') {
                continue;
            }
            let Some(data) = trimmed.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                break;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(choice) = chunk.get("choices").and_then(|c| c.get(0)) {
                if let Some(delta) = choice.get("delta") {
                    if let Some(reasoning) = delta
                        .get("reasoning_content")
                        .or_else(|| delta.get("reasoning"))
                        .and_then(Value::as_str)
                        && !reasoning.is_empty()
                        && !emit(ChatStreamEvent::Thinking {
                            text: reasoning.to_owned(),
                            delta: true,
                            duration_ms: None,
                        })
                    {
                        return Ok(());
                    }
                    if let Some(content) = delta.get("content").and_then(Value::as_str)
                        && !content.is_empty()
                        && !emit(ChatStreamEvent::Delta(content.to_owned()))
                    {
                        return Ok(());
                    }
                    if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                        for tc in calls {
                            let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                            let entry = pending_calls.entry(idx).or_default();
                            if let Some(id) = tc.get("id").and_then(Value::as_str)
                                && !id.is_empty()
                            {
                                entry.id = id.to_owned();
                            }
                            if let Some(func) = tc.get("function") {
                                if let Some(name) = func.get("name").and_then(Value::as_str)
                                    && !name.is_empty()
                                {
                                    entry.name.push_str(name);
                                }
                                if let Some(args) = func.get("arguments").and_then(Value::as_str)
                                    && !args.is_empty()
                                {
                                    entry.args.push_str(args);
                                }
                            }
                        }
                    }
                }
                if choice
                    .get("finish_reason")
                    .is_some_and(|r| r.as_str().is_some_and(|s| !s.is_empty()))
                    && !pending_calls.is_empty()
                    && !flush_tool_calls(&mut pending_calls, emit)
                {
                    return Ok(());
                }
            }
            if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
                let parsed = parse_usage(u);
                if !emit(ChatStreamEvent::Usage {
                    input_tokens: parsed.input_tokens,
                    output_tokens: parsed.output_tokens,
                    cache_read_tokens: parsed.cache_read_tokens.unwrap_or(0),
                }) {
                    return Ok(());
                }
            }
        }
        if !pending_calls.is_empty() {
            let _ = flush_tool_calls(&mut pending_calls, emit);
        }
        Ok(())
    }
}
#[cfg(feature = "assistant")]
pub use relay::{ChatStreamEvent, stream_chat_http};
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut header_end = None;
        let mut content_len = 0usize;
        loop {
            let n = stream.read(&mut tmp).unwrap();
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none()
                && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
            {
                let end = pos + 4;
                header_end = Some(end);
                let headers = String::from_utf8_lossy(&buf[..pos]);
                for line in headers.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            if let Some(end) = header_end
                && buf.len() >= end + content_len
            {
                break;
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[test]
    fn streams_reasoning_text_usage_and_redacts_api_key() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen_req = Arc::new(Mutex::new(String::new()));
        let seen_req_srv = Arc::clone(&seen_req);
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            *seen_req_srv.lock().unwrap() = read_http_request(&mut stream);
            let sse = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Connection: close\r\n\r\n",
                ": keepalive\n\n",
                "data: {\"model\":\"qwen-local\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Step 1 \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"reasoning\":\"Step 2\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"ok\\\":\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"true}\"}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":10,\"prompt_tokens_details\":{\"cached_tokens\":12}}}\n\n",
                "data: [DONE]\n\n"
            );
            stream.write_all(sse.as_bytes()).unwrap();
            stream.flush().unwrap();
        });

        let secret = "sk-super-secret-test-key";
        let cfg = HttpConfig {
            endpoint: format!("http://{addr}/v1"),
            api_key: secret.to_owned(),
            model: "fallback-model".to_owned(),
        };
        let spec = Spec {
            provider: "http".to_owned(),
            prompt: "Return ok".to_owned(),
            system_prompt: "You are concise".to_owned(),
            schema: r#"{"type":"object","properties":{"ok":{"type":"boolean"}}}"#.to_owned(),
            no_tools: true,
            timeout: Some(Duration::from_secs(5)),
            ..Spec::default()
        };
        let mut logs = Vec::new();
        let mut usages = Vec::new();
        let res = run_http_with_config(spec, &cfg, &mut |l| logs.push(l), &mut |u| usages.push(u))
            .unwrap();
        server.join().unwrap();

        let req = seen_req.lock().unwrap().clone();
        assert!(req.contains("POST /v1/chat/completions "));
        assert!(
            req.contains(&format!("Authorization: Bearer {secret}"))
                || req
                    .to_ascii_lowercase()
                    .contains(&format!("authorization: bearer {secret}"))
        );
        assert!(req.contains("\"response_format\""));
        assert!(
            req.contains("\"include_usage\":true") || req.contains("\"include_usage\": true"),
            "unexpected request body: {req}"
        );

        assert_eq!(res.model, "qwen-local");
        assert_eq!(res.text, r#"{"ok":true}"#);
        assert_eq!(res.structured.unwrap()["ok"], true);
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].input_tokens, 38);
        assert_eq!(usages[0].output_tokens, 10);
        assert_eq!(usages[0].cache_read_tokens, Some(12));

        assert!(logs.iter().any(|l| matches!(
            l.detail,
            Some(ActivityDetail::Thinking { delta: true, .. })
        ) && l.text == "Step 1 "));
        assert!(logs.iter().any(|l| matches!(
            l.detail,
            Some(ActivityDetail::Thinking { delta: true, .. })
        ) && l.text == "Step 2"));
        assert!(
            logs.iter()
                .any(|l| matches!(l.detail, Some(ActivityDetail::Text { delta: true })))
        );
        assert!(logs.iter().all(|l| !l.text.contains(secret)));
    }

    #[test]
    fn falls_back_when_endpoint_rejects_json_schema() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let attempts = Arc::new(Mutex::new(Vec::new()));
        let attempts_srv = Arc::clone(&attempts);
        let server = std::thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = read_http_request(&mut stream);
                attempts_srv.lock().unwrap().push(req);
                if idx == 0 {
                    let body = r#"{"error":"response_format json_schema unsupported"}"#;
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else {
                    let sse = concat!(
                        "HTTP/1.1 200 OK\r\n",
                        "Content-Type: text/event-stream\r\n",
                        "Connection: close\r\n\r\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"v\\\":42}\"}}]}\n\n",
                        "data: [DONE]\n\n"
                    );
                    stream.write_all(sse.as_bytes()).unwrap();
                }
                stream.flush().unwrap();
            }
        });

        let cfg = HttpConfig {
            endpoint: format!("http://{addr}/v1"),
            api_key: String::new(),
            model: "local".to_owned(),
        };
        let spec = Spec {
            provider: "http".to_owned(),
            prompt: "Return v".to_owned(),
            schema: r#"{"type":"object"}"#.to_owned(),
            no_tools: true,
            timeout: Some(Duration::from_secs(5)),
            ..Spec::default()
        };
        let res = run_http_with_config(spec, &cfg, &mut |_| {}, &mut |_| {}).unwrap();
        server.join().unwrap();

        let recorded = attempts.lock().unwrap();
        assert_eq!(recorded.len(), 2);
        assert!(recorded[0].contains("\"response_format\""));
        assert!(!recorded[1].contains("\"response_format\""));
        assert_eq!(res.structured.unwrap()["v"], 42);
    }

    #[test]
    fn respects_cancel_token_mid_stream() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cancel = CancelToken::default();
        let cancel_srv = cancel.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut stream);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            stream.flush().unwrap();
            std::thread::sleep(Duration::from_millis(80));
            cancel_srv.cancel();
            std::thread::sleep(Duration::from_millis(300));
        });

        let cfg = HttpConfig {
            endpoint: format!("http://{addr}/v1"),
            api_key: String::new(),
            model: "local".to_owned(),
        };
        let spec = Spec {
            provider: "http".to_owned(),
            prompt: "hang".to_owned(),
            no_tools: true,
            timeout: Some(Duration::from_secs(5)),
            cancel: Some(cancel),
            ..Spec::default()
        };
        let started = Instant::now();
        let err = run_http_with_config(spec, &cfg, &mut |_| {}, &mut |_| {}).unwrap_err();
        assert_eq!(err, "cancelled");
        assert!(started.elapsed() < Duration::from_secs(2));
        let _ = server.join();
    }

    #[test]
    fn error_messages_redact_secret_and_reject_tools() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let secret = "sk-do-not-leak-me";
        let body = format!("unauthorized token {secret}");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut stream);
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        let cfg = HttpConfig {
            endpoint: format!("http://{addr}/v1"),
            api_key: secret.to_owned(),
            model: "local".to_owned(),
        };
        let err = run_http_with_config(
            Spec {
                provider: "http".to_owned(),
                no_tools: true,
                timeout: Some(Duration::from_secs(5)),
                ..Spec::default()
            },
            &cfg,
            &mut |_| {},
            &mut |_| {},
        )
        .unwrap_err();
        server.join().unwrap();
        assert!(!err.contains(secret), "secret leaked: {err}");
        assert!(err.contains("[REDACTED]"));

        let tool_err = run_http_with_config(
            Spec {
                provider: "http".to_owned(),
                no_tools: false,
                ..Spec::default()
            },
            &cfg,
            &mut |_| {},
            &mut |_| {},
        )
        .unwrap_err();
        assert!(tool_err.contains("no_tools"));
    }
}
