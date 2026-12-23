//! `POST /api/chat/turn` — streaming assistant relay with tool allowlisting,
//! primary OpenAI-compatible HTTP SSE streaming, and isolated CLI fallback.

use crate::{
    agent::{
        self,
        http::{ChatStreamEvent, HttpConfig, active_config, stream_chat_http},
        prompt::{chat_schema, chat_system_prompt},
        run::Spec,
        stream::{ActivityDetail, extract_json},
    },
    api::{ApiError, listener::ListenerMode},
    app::{ActiveChatGuard, AppState, ChatBackend, ChatSessionKey, ChatSessionStore},
    config::Config,
    fsutil,
    procutil::CancelToken,
    remote::DeviceInfo,
};
use axum::{
    Extension, Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path as AxumPath, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    convert::Infallible,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::sync::mpsc;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

const CHAT_BODY_LIMIT: usize = 64 * 1024;
const CHAT_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_SESSION_ID_LEN: usize = 128;
const MAX_OC_FREE_RETRIES: usize = 3;
/// Every provider with a native CLI adapter, derived from the registry
/// (`http` is the direct runner, handled separately).
fn cli_providers() -> impl Iterator<Item = &'static str> {
    crate::model::PROVIDER_IDS
        .iter()
        .copied()
        .filter(|id| *id != "http")
}

fn is_cli_provider(id: &str) -> bool {
    cli_providers().any(|provider| provider == id)
}

/// Only providers whose adapter both accepts a resume flag and round-trips a
/// session id may enter the resume path. Kiro, Aider, Goose, Crush, Amp,
/// DeepSeek, Hermes and Pi stay stateless so chat never sends a resume-only
/// prompt that loses history.
pub fn supports_cli_resume(provider: &str) -> bool {
    crate::model::RESUMABLE_CLI_PROVIDERS.contains(&provider)
}

/// Reject empty, oversized, flag-like (`-foo`), or shell-unsafe session ids.
pub fn is_valid_session_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_SESSION_ID_LEN
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn sanitize_dir_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "anon".to_owned()
    } else {
        cleaned
    }
}

struct ClientScope {
    owner_key: String,
    owner_dir: String,
    is_lan: bool,
}

fn client_scope(mode: Option<&ListenerMode>, device: Option<&DeviceInfo>) -> ClientScope {
    if matches!(mode, Some(ListenerMode::Lan))
        && let Some(dev) = device
    {
        return ClientScope {
            owner_key: format!("device:{}", dev.id),
            owner_dir: format!("dev-{}", sanitize_dir_segment(&dev.id)),
            is_lan: true,
        };
    }
    ClientScope {
        owner_key: "owner".to_owned(),
        owner_dir: "owner".to_owned(),
        is_lan: false,
    }
}

fn is_stale_session_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    // Never treat auth, rate-limit, network, timeout, or cancel errors as stale sessions.
    if lower.contains("unauthorized")
        || lower.contains("authentication")
        || lower.contains("api key")
        || lower.contains("rate limit")
        || lower.contains("quota")
        || lower.contains("429")
        || lower.contains("timeout")
        || lower.contains("timed out")
        || lower == "cancelled"
        || lower.contains("connection refused")
        || lower.contains("network")
    {
        return false;
    }
    [
        "session not found",
        "no such session",
        "unknown session",
        "invalid session",
        "session expired",
        "session does not exist",
        "conversation not found",
        "no such conversation",
        "thread not found",
        "cannot resume",
        "failed to resume",
        "could not resume",
        "unable to resume",
        "cannot change model",
        "different model",
        "model mismatch",
        "model cannot be changed",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn is_opencode_model_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    agent::fallback::is_free_model_limit(err)
        || lower.contains("unexpected server error")
        || lower.contains("model not found")
        || lower.contains("unknown model")
        || lower.contains("not available")
}

/// Remove stale per-thread isolated CLI runtime directories under
/// `<cfg_dir>/runtime/chat/` whose last modification time exceeds `max_age`.
/// Called only during startup recovery before any chat requests are served.
pub fn cleanup_stale_chat_dirs(cfg_dir: &Path, max_age: Duration) -> usize {
    let root = cfg_dir.join("runtime").join("chat");
    let Ok(owners) = fs::read_dir(&root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0usize;
    for owner_entry in owners.flatten() {
        let Ok(ft) = owner_entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let owner_path = owner_entry.path();
        let Ok(threads) = fs::read_dir(&owner_path) else {
            continue;
        };
        let mut remaining = 0usize;
        for thr_entry in threads.flatten() {
            let Ok(tft) = thr_entry.file_type() else {
                remaining += 1;
                continue;
            };
            if tft.is_symlink() || !tft.is_dir() {
                remaining += 1;
                continue;
            }
            let thr_path = thr_entry.path();
            let stale = fs::metadata(&thr_path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|mtime| now.duration_since(mtime).ok())
                .is_some_and(|age| age >= max_age);
            if stale && fs::remove_dir_all(&thr_path).is_ok() {
                removed += 1;
            } else {
                remaining += 1;
            }
        }
        if remaining == 0 {
            let _ = fs::remove_dir(&owner_path);
        }
    }
    removed
}

/// Exact server-side allowlist of client-executable chat tools.
pub const ALLOWED_TOOLS: &[&str] = &[
    "navigate",
    "inspect_app",
    "inspect_course",
    "search_course",
    #[cfg(feature = "analytics")]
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
        .route("/chat/threads/{id}", delete(delete_thread))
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
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub resume: bool,
    #[serde(default)]
    pub full_messages: Option<Vec<ChatMessage>>,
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
        if is_cli_provider(req) {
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
        .filter(|p| is_cli_provider(p))
        && let Some(bin) = (backend.cli_finder)(preferred)
    {
        return Ok(ChatTarget::Cli {
            provider: preferred.to_owned(),
            bin,
        });
    }

    for id in cli_providers() {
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
        "\n\nRespond ONLY with a JSON object matching {\"reply\": string, \"tool_calls\": [{\"id\": string, \"name\": string, \"arguments\": string}]}. Set arguments to a JSON-encoded object string, using \"{}\" for an empty object. Use only tool names listed under Allowed tools.",
    );
    prompt
}

fn build_cli_resume_prompt(context: &Value, messages: &[ChatMessage]) -> String {
    let ctx_json = serde_json::to_string(context).unwrap_or_else(|_| "{}".to_owned());
    let history_json = serde_json::to_string_pretty(messages).unwrap_or_else(|_| "[]".to_owned());
    format!(
        "<carrel_context>\n{ctx_json}\n</carrel_context>\n\n## New messages\n\n{history_json}\n\nRespond ONLY with a JSON object matching {{\"reply\": string, \"tool_calls\": [{{\"id\": string, \"name\": string, \"arguments\": string}}]}}. Set arguments to a JSON-encoded object string, using \"{{}}\" for an empty object. Use only previously allowed tools."
    )
}

enum CourseIsolation {
    Persistent(PathBuf),
    Temp(tempfile::TempDir),
}

impl CourseIsolation {
    fn path(&self) -> PathBuf {
        match self {
            Self::Persistent(p) => p.clone(),
            Self::Temp(t) => t.path().to_path_buf(),
        }
    }
}

fn prepare_thread_course_dir(
    runtime_root: &Path,
    owner_dir: &str,
    thread_id: &str,
) -> Result<PathBuf, String> {
    if !fsutil::valid_name(owner_dir) || !fsutil::valid_name(thread_id) {
        return Err("invalid chat runtime directory segment".to_owned());
    }
    let rel = format!("{owner_dir}/{thread_id}");
    let target = runtime_root.join(owner_dir).join(thread_id);
    fs::create_dir_all(&target)
        .map_err(|e| format!("failed to create isolated session directory: {e}"))?;
    fsutil::safe_join(runtime_root, &rel)
        .map_err(|e| format!("isolated session directory failed path check: {e}"))
}

struct CliFallbackArgs {
    provider: String,
    bin: PathBuf,
    model: String,
    system_prompt: String,
    context: Value,
    tools: Vec<ChatToolDef>,
    messages: Vec<ChatMessage>,
    full_messages: Option<Vec<ChatMessage>>,
    thread_id: Option<String>,
    owner_key: String,
    owner_dir: String,
    runtime_root: PathBuf,
    resume_session: Option<String>,
    sessions: Arc<ChatSessionStore>,
    cancel: CancelToken,
    _active_guard: Option<ActiveChatGuard>,
}

enum CliOutcome {
    Done {
        provider: Option<String>,
        session: Option<String>,
        resumed: bool,
    },
    SessionStale {
        provider: String,
        message: String,
    },
    Cancelled,
}

fn run_cli_fallback(
    backend: &ChatBackend,
    args: CliFallbackArgs,
    tx: &mpsc::Sender<Bytes>,
) -> Result<CliOutcome, String> {
    let CliFallbackArgs {
        provider,
        bin,
        mut model,
        system_prompt,
        context,
        tools,
        messages,
        full_messages,
        thread_id,
        owner_key,
        owner_dir,
        runtime_root,
        resume_session,
        sessions,
        cancel,
        _active_guard,
    } = args;

    // CRITICAL SECURITY INVARIANT: isolate CLI execution in empty directories
    // outside the library folder so prompt-injected text can never touch course files.
    let isolation = if let Some(ref tid) = thread_id
        && supports_cli_resume(&provider)
    {
        CourseIsolation::Persistent(prepare_thread_course_dir(&runtime_root, &owner_dir, tid)?)
    } else {
        let tmp = tempfile::Builder::new()
            .prefix("carrel-chat-iso-")
            .tempdir()
            .map_err(|e| format!("failed to create isolated directory: {e}"))?;
        CourseIsolation::Temp(tmp)
    };
    let course_dir = isolation.path();

    let session_key = thread_id.as_ref().map(|tid| ChatSessionKey {
        owner: owner_key.clone(),
        thread_id: tid.clone(),
        provider: provider.clone(),
    });
    let mut use_resume = resume_session.filter(|_| supports_cli_resume(&provider));
    let mut retried_stale = false;
    let mut oc_retries = 0usize;
    let mut tried_oc_free: HashSet<String> = HashSet::new();

    if provider == "opencode" && agent::opencode::is_free_model(&model) && bin.exists() {
        let live = agent::opencode::live_models("opencode", &bin);
        let missing = !live.is_empty() && !live.iter().any(|m| m == &model);
        let exhausted = agent::fallback::model_exhausted("opencode", &model);
        if missing || exhausted {
            tried_oc_free.insert(model.clone());
            if let Some(alt) = agent::opencode::next_free(&bin, "balanced", &tried_oc_free) {
                model = alt;
            }
        }
    }

    let result = loop {
        if cancel.is_cancelled() || tx.is_closed() {
            return Ok(CliOutcome::Cancelled);
        }
        // Always use a separate ephemeral work_dir per turn so prompt.md /
        // schema.json / last-message.txt never accumulate in the thread dir.
        let empty_work_dir = tempfile::Builder::new()
            .prefix("carrel-chat-work-")
            .tempdir()
            .map_err(|e| format!("failed to create isolated work directory: {e}"))?;

        let (prompt, cli_system, spec_session, is_resuming) = if let Some(ref sid) = use_resume {
            (
                build_cli_resume_prompt(&context, &messages),
                String::new(),
                sid.clone(),
                true,
            )
        } else {
            let history = if retried_stale {
                full_messages.as_deref().unwrap_or(&messages)
            } else {
                &messages
            };
            let tools_note = serde_json::to_string(&tools).unwrap_or_else(|_| "[]".to_owned());
            (
                build_cli_prompt(&provider, &system_prompt, &tools, history),
                format!("{system_prompt}\n\nAllowed tools (JSON): {tools_note}"),
                // Never pass a non-UUID session id when resume=false (claude uses --session-id).
                String::new(),
                false,
            )
        };

        let spec = Spec {
            provider: provider.clone(),
            bin: bin.clone(),
            model: model.clone(),
            prompt,
            course_dir: course_dir.clone(),
            study_dir: course_dir.clone(),
            work_dir: empty_work_dir.path().to_path_buf(),
            session: spec_session,
            resume: is_resuming,
            no_tools: true,
            schema: chat_schema(),
            system_prompt: cli_system,
            timeout: Some(CHAT_TIMEOUT),
            cancel: Some(cancel.clone()),
            ..Spec::default()
        };

        let cancel_log = cancel.clone();
        let mut on_log = |entry: crate::agent::stream::Log| {
            let ok = match entry.detail {
                Some(ActivityDetail::Thinking { delta, duration_ms }) => send_stream_event(
                    tx,
                    ChatStreamEvent::Thinking {
                        text: entry.text,
                        delta,
                        duration_ms,
                    },
                ),
                Some(ActivityDetail::Text { .. }) => {
                    // Raw CLI output is structured JSON; emit clean reply once parsed below.
                    true
                }
                Some(ActivityDetail::Substep { label, .. }) => send_stream_event(
                    tx,
                    ChatStreamEvent::Activity {
                        kind: "substep".to_owned(),
                        text: label,
                        phase: "info".to_owned(),
                    },
                ),
                Some(ActivityDetail::Failover {
                    from_provider,
                    to_provider,
                    to_model,
                    reason,
                }) => send_stream_event(
                    tx,
                    ChatStreamEvent::Activity {
                        kind: "failover".to_owned(),
                        text: format!("{from_provider} → {to_provider}/{to_model}: {reason}"),
                        phase: "info".to_owned(),
                    },
                ),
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
                    send_stream_event(
                        tx,
                        ChatStreamEvent::Activity {
                            kind: "tool".to_owned(),
                            text,
                            phase,
                        },
                    )
                }
                Some(ActivityDetail::FileChanged { path, action, .. }) => send_stream_event(
                    tx,
                    ChatStreamEvent::Activity {
                        kind: "file".to_owned(),
                        text: format!("{action} {path}"),
                        phase: "info".to_owned(),
                    },
                ),
                None if entry.kind == "thinking" => send_stream_event(
                    tx,
                    ChatStreamEvent::Thinking {
                        text: entry.text,
                        delta: false,
                        duration_ms: None,
                    },
                ),
                None if !entry.text.trim().is_empty() && entry.kind != "text" => send_stream_event(
                    tx,
                    ChatStreamEvent::Activity {
                        kind: entry.kind,
                        text: entry.text,
                        phase: "info".to_owned(),
                    },
                ),
                None => true,
            };
            if !ok {
                cancel_log.cancel();
            }
        };
        let cancel_usage = cancel.clone();
        let mut on_usage = |u: crate::agent::stream::Usage| {
            let ok = send_stream_event(
                tx,
                ChatStreamEvent::Usage {
                    input_tokens: u.input_tokens,
                    output_tokens: u.output_tokens,
                    cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
                },
            );
            if !ok {
                cancel_usage.cancel();
            }
        };

        match backend
            .cli_runner
            .run_with_usage(spec, &mut on_log, &mut on_usage)
        {
            Ok(res) => break (res, is_resuming),
            Err(err) => {
                if cancel.is_cancelled() || tx.is_closed() || err == "cancelled" {
                    if let Some(ref key) = session_key {
                        sessions.remove(key);
                    }
                    return Ok(CliOutcome::Cancelled);
                }
                if provider == "opencode"
                    && oc_retries < MAX_OC_FREE_RETRIES
                    && agent::opencode::is_free_model(&model)
                    && is_opencode_model_error(&err)
                    && bin.exists()
                {
                    agent::fallback::mark_model_exhausted("opencode", &model);
                    tried_oc_free.insert(model.clone());
                    if let Some(alt) = agent::opencode::next_free(&bin, "balanced", &tried_oc_free)
                    {
                        oc_retries += 1;
                        model = alt;
                        continue;
                    }
                }
                if is_resuming && is_stale_session_error(&err) {
                    if let Some(ref key) = session_key {
                        sessions.remove(key);
                    }
                    if !retried_stale && full_messages.as_ref().is_some_and(|m| !m.is_empty()) {
                        retried_stale = true;
                        use_resume = None;
                        let _ = send_stream_event(
                            tx,
                            ChatStreamEvent::Activity {
                                kind: "session".to_owned(),
                                text: format!(
                                    "Previous {provider} session expired; starting fresh"
                                ),
                                phase: "info".to_owned(),
                            },
                        );
                        continue;
                    }
                    return Ok(CliOutcome::SessionStale {
                        provider,
                        message: err,
                    });
                }
                if let Some(ref key) = session_key {
                    sessions.remove(key);
                }
                return Err(err);
            }
        }
    };

    let (result, was_resumed) = result;
    if cancel.is_cancelled() || tx.is_closed() {
        if let Some(ref key) = session_key {
            sessions.remove(key);
        }
        return Ok(CliOutcome::Cancelled);
    }

    let structured = result.structured.or_else(|| extract_json(&result.text));
    if let Some(obj) = structured.as_ref().and_then(Value::as_object) {
        if let Some(reply) = obj.get("reply").and_then(Value::as_str)
            && !reply.is_empty()
            && !send_stream_event(tx, ChatStreamEvent::Delta(reply.to_owned()))
        {
            cancel.cancel();
            return Ok(CliOutcome::Cancelled);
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
                let arguments = match tc.get("arguments") {
                    Some(Value::String(raw)) => match serde_json::from_str::<Value>(raw) {
                        Ok(object) if object.is_object() => object,
                        _ => continue,
                    },
                    // Some CLI versions ignore the requested output schema.
                    Some(object) if object.is_object() => object.clone(),
                    None => json!({}),
                    _ => continue,
                };
                if !send_stream_event(
                    tx,
                    ChatStreamEvent::ToolCall {
                        id,
                        name: name.to_owned(),
                        arguments,
                    },
                ) {
                    cancel.cancel();
                    return Ok(CliOutcome::Cancelled);
                }
            }
        }
    } else if !result.text.is_empty() && !send_stream_event(tx, ChatStreamEvent::Delta(result.text))
    {
        cancel.cancel();
        return Ok(CliOutcome::Cancelled);
    }

    if let Some(u) = result.usage
        && !send_stream_event(
            tx,
            ChatStreamEvent::Usage {
                input_tokens: u.input_tokens,
                output_tokens: u.output_tokens,
                cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
            },
        )
    {
        cancel.cancel();
        return Ok(CliOutcome::Cancelled);
    }

    let resolved_session = if supports_cli_resume(&provider) && is_valid_session_id(&result.session)
    {
        if let Some(key) = session_key {
            sessions.set(key, result.session.clone());
        }
        Some(result.session)
    } else {
        None
    };

    Ok(CliOutcome::Done {
        provider: Some(provider),
        session: resolved_session,
        resumed: was_resumed,
    })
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

pub async fn delete_thread(
    State(state): State<AppState>,
    mode: Option<Extension<ListenerMode>>,
    device: Option<Extension<DeviceInfo>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    if !fsutil::valid_name(&id) {
        return Err(ApiError::BadRequest(format!("invalid thread_id: {id}")));
    }
    let scope = client_scope(mode.as_ref().map(|m| &m.0), device.as_ref().map(|d| &d.0));
    if !state.chat_sessions().remove_thread(&scope.owner_key, &id) {
        return Err(ApiError::Conflict(
            "cannot delete chat thread while a turn is running".to_owned(),
        ));
    }
    let runtime_root = state.chat_runtime_dir();
    if runtime_root.exists() {
        let rel = format!("{}/{id}", scope.owner_dir);
        if let Ok(target) = fsutil::safe_join(&runtime_root, &rel)
            && target.is_dir()
        {
            let _ = fs::remove_dir_all(&target);
        }
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn turn(
    State(state): State<AppState>,
    mode: Option<Extension<ListenerMode>>,
    device: Option<Extension<DeviceInfo>>,
    payload: Result<Json<ChatTurnRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(req) = payload.map_err(|err| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::TooLarge("chat request exceeds 64 KiB limit".to_owned())
        } else {
            ApiError::BadRequest(err.body_text())
        }
    })?;

    if req.messages.is_empty() {
        return Err(ApiError::BadRequest(
            "chat requires at least one message".to_owned(),
        ));
    }
    for msg in &req.messages {
        if !matches!(msg.role.as_str(), "user" | "assistant" | "tool") {
            return Err(ApiError::BadRequest(format!(
                "invalid message role: {}",
                msg.role
            )));
        }
    }
    if let Some(ref full) = req.full_messages {
        for msg in full {
            if !matches!(msg.role.as_str(), "user" | "assistant" | "tool") {
                return Err(ApiError::BadRequest(format!(
                    "invalid message role in full_messages: {}",
                    msg.role
                )));
            }
        }
    }

    let thread_id = match req
        .thread_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(tid) => {
            if !fsutil::valid_name(tid) {
                return Err(ApiError::BadRequest(format!("invalid thread_id: {tid}")));
            }
            Some(tid.to_owned())
        }
        None => None,
    };
    let req_session_id = match req
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sid) => {
            if !is_valid_session_id(sid) {
                return Err(ApiError::BadRequest(format!("invalid session_id: {sid}")));
            }
            Some(sid.to_owned())
        }
        None => None,
    };

    let scope = client_scope(mode.as_ref().map(|m| &m.0), device.as_ref().map(|d| &d.0));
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
    let context = req.context;
    let system_prompt = build_system_prompt(&context);
    let model = req.model.unwrap_or_default();
    let backend = state.chat_backend();
    let sessions = state.chat_sessions();
    let runtime_root = state.chat_runtime_dir();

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

    // Guard concurrent turns on the same (owner, thread_id, provider) and
    // verify session ownership before spawning the CLI subprocess.
    let (active_guard, resume_session) = match &target {
        ChatTarget::Cli { provider, .. } if supports_cli_resume(provider) => {
            if let Some(ref tid) = thread_id {
                let key = ChatSessionKey {
                    owner: scope.owner_key.clone(),
                    thread_id: tid.clone(),
                    provider: provider.clone(),
                };
                let guard = sessions.try_acquire(key.clone()).ok_or_else(|| {
                    ApiError::Conflict(
                        "a chat turn is already running for this thread and provider".to_owned(),
                    )
                })?;
                let resolved_resume = if req.resume {
                    let stored = sessions.get(&key);
                    match req_session_id {
                        Some(sid) if scope.is_lan => {
                            // Paired LAN devices may only resume sessions owned by themselves.
                            if stored.as_deref() == Some(sid.as_str()) {
                                Some(sid)
                            } else {
                                tracing::warn!(
                                    owner = %scope.owner_key,
                                    provider = %provider,
                                    "ignored unowned session_id from paired device"
                                );
                                None
                            }
                        }
                        Some(sid) => {
                            if sessions.is_owned_by_other(&scope.owner_key, &sid) {
                                tracing::warn!(
                                    owner = %scope.owner_key,
                                    provider = %provider,
                                    "ignored session_id owned by another client scope"
                                );
                                None
                            } else {
                                Some(sid)
                            }
                        }
                        None => stored,
                    }
                } else {
                    None
                };
                (Some(guard), resolved_resume)
            } else {
                // Backward-compatible stateless mode when thread_id is omitted.
                (None, None)
            }
        }
        _ => (None, None),
    };

    let messages = req.messages;
    let full_messages = req.full_messages;
    let cancel = CancelToken::default();
    let cancel_worker = cancel.clone();
    let tx_watch = tx.clone();
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();

    // Cancel immediately when the client drops the SSE stream (Stop button or disconnect),
    // even if the CLI subprocess is silent and emitting no events.
    tokio::spawn(async move {
        tokio::select! {
            _ = tx_watch.closed() => cancel.cancel(),
            _ = done_rx => {}
        }
    });

    tokio::task::spawn_blocking(move || {
        struct DoneSignal(Option<tokio::sync::oneshot::Sender<()>>);
        impl Drop for DoneSignal {
            fn drop(&mut self) {
                if let Some(s) = self.0.take() {
                    let _ = s.send(());
                }
            }
        }
        let _done_signal = DoneSignal(Some(done_tx));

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
                    Some(&cancel_worker),
                    &mut |event| {
                        let ok = send_stream_event(&tx, event);
                        if !ok {
                            cancel_worker.cancel();
                        }
                        ok
                    },
                )
                .map(|()| CliOutcome::Done {
                    provider: None,
                    session: None,
                    resumed: false,
                })
            }
            ChatTarget::Cli { provider, bin } => run_cli_fallback(
                &backend,
                CliFallbackArgs {
                    provider,
                    bin,
                    model,
                    system_prompt,
                    context,
                    tools: allowed_tools,
                    messages,
                    full_messages,
                    thread_id,
                    owner_key: scope.owner_key,
                    owner_dir: scope.owner_dir,
                    runtime_root,
                    resume_session,
                    sessions,
                    cancel: cancel_worker,
                    _active_guard: active_guard,
                },
                &tx,
            ),
        };
        match outcome {
            Ok(CliOutcome::Done {
                provider,
                session,
                resumed,
            }) => {
                if let Some(sid) = session {
                    let _ = send_event(
                        &tx,
                        "session",
                        &json!({
                            "provider": provider.unwrap_or_default(),
                            "session_id": sid,
                            "resumed": resumed,
                        }),
                    );
                }
                let _ = send_event(&tx, "done", &json!({}));
            }
            Ok(CliOutcome::SessionStale { provider, message }) => {
                let _ = send_event(
                    &tx,
                    "session",
                    &json!({
                        "provider": provider,
                        "session_id": Value::Null,
                        "reset": true,
                    }),
                );
                let _ = send_event(
                    &tx,
                    "error",
                    &json!({ "message": message, "code": "session_stale" }),
                );
            }
            Ok(CliOutcome::Cancelled) => {}
            Err(err) => {
                tracing::warn!(error = %err, "chat turn failed");
                let _ = send_event(&tx, "error", &json!({ "message": err }));
            }
        }
    });

    Ok(sse_response(rx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PROVIDER_IDS;
    use std::collections::HashSet;

    #[test]
    fn session_id_validation_rejects_flag_like_and_unsafe_ids() {
        for ok in ["s-1", "abc-123_x.y:z", "A"] {
            assert!(is_valid_session_id(ok), "{ok} should be valid");
        }
        let long = "a".repeat(MAX_SESSION_ID_LEN + 1);
        for bad in ["", "-foo", "a b", "a/b", "a;b", "a\nb", "é", long.as_str()] {
            assert!(!is_valid_session_id(bad), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn resume_allowlist_is_exact() {
        let expected = [
            "claude",
            "codex",
            "antigravity",
            "copilot",
            "cursor",
            "cline",
            "opencode",
            "kilo",
            "qwen",
            "grok",
        ];
        let expected: HashSet<&str> = expected.into_iter().collect();
        for id in PROVIDER_IDS {
            assert_eq!(supports_cli_resume(id), expected.contains(id), "{id}");
        }
    }

    #[test]
    fn cli_providers_match_the_model_registry() {
        let registry: Vec<&str> = PROVIDER_IDS
            .iter()
            .copied()
            .filter(|id| *id != "http")
            .collect();
        let derived: Vec<&str> = cli_providers().collect();
        assert_eq!(derived, registry);
        let unique: HashSet<&str> = derived.iter().copied().collect();
        assert_eq!(unique.len(), derived.len(), "duplicate CLI provider");
        for id in crate::model::RESUMABLE_CLI_PROVIDERS {
            assert!(
                is_cli_provider(id),
                "{id} is resumable but not a CLI provider"
            );
        }
    }
}
