//! `POST /api/chat/turn` — streaming assistant relay with tool allowlisting,
//! primary OpenAI-compatible HTTP SSE streaming, and isolated CLI fallback.

use crate::{
    agent::{
        http::{ChatStreamEvent, HttpConfig, active_config, stream_chat_http},
        prompt::{chat_schema, chat_system_prompt},
        run::Spec,
        stream::{ActivityDetail, extract_json},
    },
    api::ApiError,
    app::{AppState, ChatBackend},
    config::Config,
    procutil::CancelToken,
};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{convert::Infallible, path::PathBuf, time::Duration};
use tokio::sync::mpsc;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

const CHAT_BODY_LIMIT: usize = 64 * 1024;
const CHAT_TIMEOUT: Duration = Duration::from_secs(120);
const CLI_PROVIDERS: &[&str] = &[
    "claude",
    "codex",
    "antigravity",
    "copilot",
    "cursor",
    "kiro",
    "cline",
    "opencode",
    "kilo",
];

/// Exact server-side allowlist of client-executable chat tools.
pub const ALLOWED_TOOLS: &[&str] = &[
    "navigate",
    "inspect_app",
    "inspect_course",
    "search_course",
    "inspect_usage",
    "inspect_jobs",
    "update_settings",
    "set_lesson_state",
    "set_file_role",
    "create_course",
    "update_course",
    "manage_syllabus",
    "manage_study_items",
    "start_exam",
    "run_ai_job",
    "delete_entity",
    "ui_control",
];

pub fn is_allowed_tool(name: &str) -> bool {
    ALLOWED_TOOLS.contains(&name)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/chat/turn", post(turn))
        .layer(DefaultBodyLimit::max(CHAT_BODY_LIMIT))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ChatToolCall {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ChatToolCall>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ChatToolDef {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: Value,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ChatTurnRequest {
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub context: Value,
    #[serde(default)]
    pub tools: Vec<ChatToolDef>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

enum ChatTarget {
    Http(HttpConfig),
    Cli { provider: String, bin: PathBuf },
}

fn sse_frame(event: &str, data: &Value) -> Bytes {
    let payload = serde_json::to_string(data).unwrap_or_else(|_| "{}".to_owned());
    Bytes::from(format!("event: {event}\ndata: {payload}\n\n"))
}

fn send_event(tx: &mpsc::Sender<Bytes>, event: &str, data: &Value) -> bool {
    tx.blocking_send(sse_frame(event, data)).is_ok()
}

fn send_stream_event(tx: &mpsc::Sender<Bytes>, event: ChatStreamEvent) -> bool {
    match event {
        ChatStreamEvent::Thinking {
            text,
            delta,
            duration_ms,
        } => {
            if text.is_empty() && duration_ms.is_none() {
                true
            } else {
                send_event(
                    tx,
                    "thinking",
                    &json!({ "text": text, "delta": delta, "duration_ms": duration_ms }),
                )
            }
        }
        ChatStreamEvent::Activity { kind, text, phase } => send_event(
            tx,
            "activity",
            &json!({ "kind": kind, "text": text, "phase": phase }),
        ),
        ChatStreamEvent::Delta(text) => {
            if text.is_empty() {
                true
            } else {
                send_event(tx, "delta", &json!({ "text": text }))
            }
        }
        ChatStreamEvent::ToolCall {
            id,
            name,
            arguments,
        } => {
            if !is_allowed_tool(&name) {
                tracing::warn!(tool = %name, "dropped disallowed chat tool call");
                return true;
            }
            let args = if arguments.is_object() {
                arguments
            } else {
                json!({})
            };
            send_event(
                tx,
                "tool_call",
                &json!({ "id": id, "name": name, "arguments": args }),
            )
        }
        ChatStreamEvent::Usage {
            input_tokens,
            output_tokens,
            cache_read_tokens,
        } => send_event(
            tx,
            "usage",
            &json!({
                "input_tokens": input_tokens,
                "output_tokens": output_tokens,
                "cache_read_tokens": cache_read_tokens,
            }),
        ),
    }
}

fn build_system_prompt(context: &Value) -> String {
    let base = chat_system_prompt();
    let ctx_json = serde_json::to_string_pretty(context).unwrap_or_else(|_| "{}".to_owned());
    format!("{base}\n\n<carrel_context>\n{ctx_json}\n</carrel_context>")
}

fn build_openai_messages(system_prompt: &str, messages: &[ChatMessage]) -> Vec<Value> {
    let mut out = Vec::with_capacity(messages.len() + 1);
    out.push(json!({ "role": "system", "content": system_prompt }));
    for msg in messages {
        match msg.role.as_str() {
            "user" => {
                out.push(json!({
                    "role": "user",
                    "content": msg.content.as_deref().unwrap_or(""),
                }));
            }
            "assistant" => {
                let mut obj = serde_json::Map::new();
                obj.insert("role".into(), Value::String("assistant".into()));
                if let Some(content) = &msg.content {
                    obj.insert("content".into(), Value::String(content.clone()));
                }
                if let Some(calls) = &msg.tool_calls {
                    let formatted: Vec<Value> = calls
                        .iter()
                        .filter(|tc| is_allowed_tool(&tc.name))
                        .map(|tc| {
                            let args_str = serde_json::to_string(&tc.arguments)
                                .unwrap_or_else(|_| "{}".to_owned());
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": args_str,
                                }
                            })
                        })
                        .collect();
                    if !formatted.is_empty() {
                        obj.insert("tool_calls".into(), Value::Array(formatted));
                    }
                }
                out.push(Value::Object(obj));
            }
            "tool" => {
                let mut obj = serde_json::Map::new();
                obj.insert("role".into(), Value::String("tool".into()));
                obj.insert(
                    "tool_call_id".into(),
                    Value::String(msg.tool_call_id.clone().unwrap_or_default()),
                );
                if let Some(name) = &msg.name {
                    obj.insert("name".into(), Value::String(name.clone()));
                }
                obj.insert(
                    "content".into(),
                    Value::String(msg.content.clone().unwrap_or_default()),
                );
                out.push(Value::Object(obj));
            }
            _ => {}
        }
    }
    out
}

fn build_openai_tools(tools: &[ChatToolDef]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            let params = if t.parameters.is_object() {
                t.parameters.clone()
            } else {
                json!({ "type": "object", "properties": {} })
            };
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": params,
                }
            })
        })
        .collect()
}

fn resolve_target(
    backend: &ChatBackend,
    requested: Option<&str>,
) -> Result<ChatTarget, (StatusCode, String)> {
    let http_cfg = backend.http_config.clone().unwrap_or_else(active_config);
    let requested = requested.map(str::trim).filter(|s| !s.is_empty());

    if let Some(req) = requested {
        if req == "http" {
            if !http_cfg.is_configured() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "HTTP provider endpoint is not configured".to_owned(),
                ));
            }
            return Ok(ChatTarget::Http(http_cfg));
        }
        if CLI_PROVIDERS.contains(&req) {
            let Some(bin) = (backend.cli_finder)(req) else {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("{req} CLI is not installed"),
                ));
            };
            return Ok(ChatTarget::Cli {
                provider: req.to_owned(),
                bin,
            });
        }
        return Err((
            StatusCode::BAD_REQUEST,
            format!("unknown chat provider: {req}"),
        ));
    }

    if http_cfg.is_configured() {
        return Ok(ChatTarget::Http(http_cfg));
    }

    let settings = Config::load().settings;
    if let Some(preferred) = settings
        .get("provider")
        .and_then(Value::as_str)
        .filter(|p| CLI_PROVIDERS.contains(p))
        && let Some(bin) = (backend.cli_finder)(preferred)
    {
        return Ok(ChatTarget::Cli {
            provider: preferred.to_owned(),
            bin,
        });
    }

    for &id in CLI_PROVIDERS {
        if let Some(bin) = (backend.cli_finder)(id) {
            return Ok(ChatTarget::Cli {
                provider: id.to_owned(),
                bin,
            });
        }
    }

    Err((
        StatusCode::SERVICE_UNAVAILABLE,
        "No AI provider is configured or installed".to_owned(),
    ))
}

fn build_cli_prompt(
    provider: &str,
    system_prompt: &str,
    tools: &[ChatToolDef],
    messages: &[ChatMessage],
) -> String {
    let tools_json = serde_json::to_string_pretty(tools).unwrap_or_else(|_| "[]".to_owned());
    let history_json = serde_json::to_string_pretty(messages).unwrap_or_else(|_| "[]".to_owned());
    let mut prompt = String::new();
    if provider != "claude" {
        prompt.push_str(system_prompt);
        prompt.push_str("\n\n");
    }
    prompt.push_str("## Allowed tools\n\n");
    prompt.push_str(&tools_json);
    prompt.push_str("\n\n## Conversation\n\n");
    prompt.push_str(&history_json);
    prompt.push_str(
        "\n\nRespond ONLY with a JSON object matching {\"reply\": string, \"tool_calls\": [{\"id\": string, \"name\": string, \"arguments\": object}]}. Use only tool names listed under Allowed tools.",
    );
    prompt
}

struct CliFallbackArgs {
    provider: String,
    bin: PathBuf,
    model: String,
    system_prompt: String,
    tools: Vec<ChatToolDef>,
    messages: Vec<ChatMessage>,
    cancel: CancelToken,
}

fn run_cli_fallback(
    backend: &ChatBackend,
    args: CliFallbackArgs,
    tx: &mpsc::Sender<Bytes>,
) -> Result<(), String> {
    let CliFallbackArgs {
        provider,
        bin,
        model,
        system_prompt,
        tools,
        messages,
        cancel,
    } = args;
    // CRITICAL SECURITY INVARIANT: isolate CLI execution in fresh empty tempdirs
    // so prompt-injected course text can never read or write the library folder.
    let empty_course_dir = tempfile::Builder::new()
        .prefix("carrel-chat-iso-")
        .tempdir()
        .map_err(|e| format!("failed to create isolated directory: {e}"))?;
    let empty_work_dir = tempfile::Builder::new()
        .prefix("carrel-chat-work-")
        .tempdir()
        .map_err(|e| format!("failed to create isolated work directory: {e}"))?;

    let tools_note = serde_json::to_string(&tools).unwrap_or_else(|_| "[]".to_owned());
    let cli_system = format!("{system_prompt}\n\nAllowed tools (JSON): {tools_note}");
    let prompt = build_cli_prompt(&provider, &system_prompt, &tools, &messages);
    let spec = Spec {
        provider,
        bin,
        model,
        prompt,
        course_dir: empty_course_dir.path().to_path_buf(),
        study_dir: empty_course_dir.path().to_path_buf(),
        work_dir: empty_work_dir.path().to_path_buf(),
        no_tools: true,
        schema: chat_schema(),
        system_prompt: cli_system,
        timeout: Some(CHAT_TIMEOUT),
        cancel: Some(cancel),
        ..Spec::default()
    };

    let mut on_log = |entry: crate::agent::stream::Log| match entry.detail {
        Some(ActivityDetail::Thinking { delta, duration_ms }) => {
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Thinking {
                    text: entry.text,
                    delta,
                    duration_ms,
                },
            );
        }
        Some(ActivityDetail::Text { .. }) => {
            // Raw CLI output is structured JSON; emit clean reply once parsed below.
        }
        Some(ActivityDetail::Substep { label, .. }) => {
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Activity {
                    kind: "substep".to_owned(),
                    text: label,
                    phase: "info".to_owned(),
                },
            );
        }
        Some(ActivityDetail::Failover {
            from_provider,
            to_provider,
            to_model,
            reason,
        }) => {
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Activity {
                    kind: "failover".to_owned(),
                    text: format!("{from_provider} → {to_provider}/{to_model}: {reason}"),
                    phase: "info".to_owned(),
                },
            );
        }
        Some(ActivityDetail::Tool {
            name,
            phase,
            target,
            ..
        }) => {
            let text = match target {
                Some(t) if !t.is_empty() => format!("{name} {t}"),
                _ => name,
            };
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Activity {
                    kind: "tool".to_owned(),
                    text,
                    phase,
                },
            );
        }
        Some(ActivityDetail::FileChanged { path, action, .. }) => {
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Activity {
                    kind: "file".to_owned(),
                    text: format!("{action} {path}"),
                    phase: "info".to_owned(),
                },
            );
        }
        None if entry.kind == "thinking" => {
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Thinking {
                    text: entry.text,
                    delta: false,
                    duration_ms: None,
                },
            );
        }
        None if !entry.text.trim().is_empty() && entry.kind != "text" => {
            let _ = send_stream_event(
                tx,
                ChatStreamEvent::Activity {
                    kind: entry.kind,
                    text: entry.text,
                    phase: "info".to_owned(),
                },
            );
        }
        None => {}
    };
    let mut on_usage = |u: crate::agent::stream::Usage| {
        let _ = send_stream_event(
            tx,
            ChatStreamEvent::Usage {
                input_tokens: u.input_tokens,
                output_tokens: u.output_tokens,
                cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
            },
        );
    };
    let result = backend
        .cli_runner
        .run_with_usage(spec, &mut on_log, &mut on_usage)?;

    let structured = result.structured.or_else(|| extract_json(&result.text));
    if let Some(obj) = structured.as_ref().and_then(Value::as_object) {
        if let Some(reply) = obj.get("reply").and_then(Value::as_str)
            && !reply.is_empty()
            && !send_stream_event(tx, ChatStreamEvent::Delta(reply.to_owned()))
        {
            return Ok(());
        }
        if let Some(calls) = obj.get("tool_calls").and_then(Value::as_array) {
            for (idx, tc) in calls.iter().enumerate() {
                let Some(name) = tc.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| format!("call-{idx}"), str::to_owned);
                let arguments = tc
                    .get("arguments")
                    .filter(|v| v.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !send_stream_event(
                    tx,
                    ChatStreamEvent::ToolCall {
                        id,
                        name: name.to_owned(),
                        arguments,
                    },
                ) {
                    return Ok(());
                }
            }
        }
    } else if !result.text.is_empty() && !send_stream_event(tx, ChatStreamEvent::Delta(result.text))
    {
        return Ok(());
    }

    if let Some(u) = result.usage {
        let _ = send_stream_event(
            tx,
            ChatStreamEvent::Usage {
                input_tokens: u.input_tokens,
                output_tokens: u.output_tokens,
                cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
            },
        );
    }
    Ok(())
}

fn sse_response(rx: mpsc::Receiver<Bytes>) -> Response {
    let stream = ReceiverStream::new(rx).map(Ok::<Bytes, Infallible>);
    let mut response = Body::from_stream(stream).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

pub async fn turn(
    State(state): State<AppState>,
    payload: Result<Json<ChatTurnRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(req) = payload.map_err(|err| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::TooLarge("chat request exceeds 64 KiB limit".to_owned())
        } else {
            ApiError::BadRequest(err.body_text())
        }
    })?;

    for msg in &req.messages {
        if !matches!(msg.role.as_str(), "user" | "assistant" | "tool") {
            return Err(ApiError::BadRequest(format!(
                "invalid message role: {}",
                msg.role
            )));
        }
    }

    let allowed_tools: Vec<ChatToolDef> = req
        .tools
        .into_iter()
        .filter(|t| {
            let ok = is_allowed_tool(&t.name);
            if !ok {
                tracing::debug!(tool = %t.name, "filtered disallowed chat tool definition");
            }
            ok
        })
        .collect();
    let system_prompt = build_system_prompt(&req.context);
    let model = req.model.unwrap_or_default();
    let backend = state.chat_backend();

    let (tx, rx) = mpsc::channel::<Bytes>(64);
    let target = match resolve_target(&backend, req.provider.as_deref()) {
        Ok(target) => target,
        Err((StatusCode::BAD_REQUEST, msg)) => return Err(ApiError::BadRequest(msg)),
        Err((_, msg)) => {
            let _ = tx
                .send(sse_frame("error", &json!({ "message": msg })))
                .await;
            return Ok(sse_response(rx));
        }
    };

    let messages = req.messages;
    tokio::task::spawn_blocking(move || {
        let cancel = CancelToken::default();
        let outcome = match target {
            ChatTarget::Http(cfg) => {
                let oai_messages = build_openai_messages(&system_prompt, &messages);
                let oai_tools = build_openai_tools(&allowed_tools);
                stream_chat_http(
                    &cfg,
                    &model,
                    oai_messages,
                    oai_tools,
                    CHAT_TIMEOUT,
                    Some(&cancel),
                    &mut |event| {
                        let ok = send_stream_event(&tx, event);
                        if !ok {
                            cancel.cancel();
                        }
                        ok
                    },
                )
            }
            ChatTarget::Cli { provider, bin } => run_cli_fallback(
                &backend,
                CliFallbackArgs {
                    provider,
                    bin,
                    model,
                    system_prompt,
                    tools: allowed_tools,
                    messages,
                    cancel,
                },
                &tx,
            ),
        };
        match outcome {
            Ok(()) => {
                let _ = send_event(&tx, "done", &json!({}));
            }
            Err(err) => {
                tracing::warn!(error = %err, "chat turn failed");
                let _ = send_event(&tx, "error", &json!({ "message": err }));
            }
        }
    });

    Ok(sse_response(rx))
}
