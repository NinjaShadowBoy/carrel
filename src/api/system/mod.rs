//! Local wire types and helpers for the folder picker, report and debug routes.

use crate::api::ApiError;
use crate::api::jobs::Job;
use crate::app::AppState;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, Layer};

pub const REPORT_TO: &str = "carrel@alexabena.me";
pub const REPORT_TAG: &str = "[Carrel report]";
const RING_CAPACITY: usize = 500;
const DEFAULT_LOG_LIMIT: usize = 100;
const MAX_LOG_LIMIT: usize = 500;

#[derive(Debug, Deserialize)]
pub struct DirQuery {
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct JobQuery {
    pub job: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LogQuery {
    pub limit: Option<String>,
    pub level: Option<String>,
    pub component: Option<String>,
    pub request_id: Option<String>,
}

/// Go's slog level order; unknown names fall back to debug, as `ParseLevel` does.
fn level_rank(raw: &str) -> u8 {
    match raw.trim().to_ascii_lowercase().as_str() {
        "error" => 3,
        "warn" | "warning" => 2,
        "info" => 1,
        _ => 0,
    }
}

impl LogQuery {
    /// Go's `diag.Filter`: level threshold, case-insensitive exact component,
    /// exact request id. Empty query values disable that filter.
    pub fn keep(&self) -> impl Fn(&LogEntry) -> bool + '_ {
        let min_level = level_rank(self.level.as_deref().unwrap_or(""));
        let component = self.component.as_deref().unwrap_or("").trim().to_owned();
        let request_id = self.request_id.as_deref().unwrap_or("").trim().to_owned();
        move |entry| {
            level_rank(&entry.level) >= min_level
                && (component.is_empty()
                    || entry
                        .component
                        .as_deref()
                        .is_some_and(|value| value.eq_ignore_ascii_case(&component)))
                && (request_id.is_empty()
                    || entry.request_id.as_deref() == Some(request_id.as_str()))
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ClientError {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, alias = "url")]
    pub route: String,
    #[serde(default)]
    pub stack: String,
    #[serde(default)]
    pub request_id: String,
}

#[derive(Debug, Serialize)]
pub struct DirList {
    pub path: String,
    pub parent: String,
    pub dirs: Vec<String>,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogEntry {
    pub time: String,
    pub level: String,
    pub msg: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attrs: Option<HashMap<String, String>>,
}

impl From<&LogEntry> for crate::api::telemetry_domain::Entry {
    fn from(entry: &LogEntry) -> Self {
        Self {
            time: entry.time.clone(),
            level: entry.level.clone(),
            msg: entry.msg.clone(),
            component: entry.component.clone(),
            request_id: entry.request_id.clone(),
            attrs: entry.attrs.as_ref().map(|attrs| {
                attrs
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            }),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LogResponse {
    pub entries: Vec<LogEntry>,
    pub log_file: String,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub to: String,
    pub tag: String,
    pub details: String,
}

/// Process-local ring of structured debug entries; no config-dir writes.
#[derive(Clone, Default)]
pub struct DebugLogRing {
    entries: Arc<Mutex<VecDeque<LogEntry>>>,
}

impl DebugLogRing {
    pub fn push(&self, entry: LogEntry) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if entries.len() == RING_CAPACITY {
            entries.pop_front();
        }
        entries.push_back(entry);
    }

    pub fn recent_where(&self, limit: usize, keep: impl Fn(&LogEntry) -> bool) -> Vec<LogEntry> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .iter()
            .filter(|entry| keep(entry))
            .rev()
            .take(limit)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    }
}

static PROCESS_RING: OnceLock<Arc<DebugLogRing>> = OnceLock::new();

/// Ring shared by the server listeners and the tracing layer in `serve`.
pub fn process_ring() -> Arc<DebugLogRing> {
    PROCESS_RING.get_or_init(Default::default).clone()
}

/// `serve` calls `process_ring` first, so its system routes share that ring;
/// embedded/test routers still get their own.
pub fn process_ring_if_set() -> Option<Arc<DebugLogRing>> {
    PROCESS_RING.get().cloned()
}

struct RequestId(String);

fn field_value(raw: &str) -> String {
    clip(raw.trim().trim_matches('"'), 500)
}

struct RequestIdCollector(Option<String>);

impl Visit for RequestIdCollector {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "request_id" && self.0.is_none() {
            self.0 = Some(field_value(value));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "request_id" && self.0.is_none() {
            self.0 = Some(field_value(&format!("{value:?}")));
        }
    }
}

#[derive(Default)]
struct EventCollector {
    message: Option<String>,
    sink: Option<String>,
    path: Option<String>,
    attrs: HashMap<String, String>,
}

impl EventCollector {
    fn record(&mut self, name: &str, raw: &str) {
        let value = field_value(raw);
        match name {
            "message" => self.message = Some(value),
            "sink" => self.sink = Some(value),
            // Paths are only safe to expose on the middleware's own HTTP events.
            "path" => self.path = Some(value),
            // Nothing else reaches the ring or JSONL: unlisted fields may carry secrets.
            "component" | "status" | "duration_ms" | "method" | "job_id" | "job_type" | "kind"
            | "count"
                if !value.is_empty() =>
            {
                self.attrs.insert(name.to_owned(), value);
            }
            _ => {}
        }
    }
}

impl Visit for EventCollector {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record(field.name(), value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record(field.name(), &format!("{value:?}"));
    }
}

/// Captures WARN/ERROR tracing events into the debug ring and the JSONL sink.
pub struct TraceRingLayer {
    ring: Arc<DebugLogRing>,
}

impl TraceRingLayer {
    pub fn new(ring: Arc<DebugLogRing>) -> Self {
        Self { ring }
    }
}

impl<S> Layer<S> for TraceRingLayer
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::Id,
        ctx: Context<'_, S>,
    ) {
        let mut collector = RequestIdCollector(None);
        attrs.record(&mut collector);
        if let Some(request_id) = collector.0
            && let Some(span) = ctx.span(&id)
        {
            span.extensions_mut().insert(RequestId(request_id));
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, ctx: Context<'_, S>) {
        let level = *event.metadata().level();
        if level != tracing::Level::WARN
            && level != tracing::Level::ERROR
            && level != tracing::Level::INFO
        {
            return;
        }
        let mut collector = EventCollector::default();
        event.record(&mut collector);
        let is_http = collector
            .attrs
            .get("component")
            .is_some_and(|value| value == "http");
        if level == tracing::Level::INFO && !is_http {
            return;
        }
        if matches!(collector.sink.as_deref(), Some("jsonl" | "client_error")) {
            return;
        }
        let msg = collector
            .message
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| event.metadata().name().to_owned());
        let request_id = ctx
            .event_span(event)
            .and_then(|span| span.extensions().get::<RequestId>().map(|id| id.0.clone()))
            .or_else(|| {
                ctx.event_scope(event)?
                    .from_root()
                    .find_map(|span| span.extensions().get::<RequestId>().map(|id| id.0.clone()))
            });
        let mut attrs = collector.attrs;
        if is_http && let Some(path) = collector.path {
            attrs.insert("path".to_owned(), path);
        }
        let component = attrs
            .remove("component")
            .unwrap_or_else(|| "app".to_owned());
        let entry = LogEntry {
            time: crate::api::jobs::now_iso(),
            level: level.as_str().to_ascii_lowercase(),
            msg,
            component: Some(component),
            request_id,
            attrs: (!attrs.is_empty()).then_some(attrs),
        };
        self.ring.push(entry.clone());
        crate::api::telemetry_domain::log((&entry).into());
    }
}

fn home_dir() -> Option<String> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string_lossy().into_owned())
}

/// Windows canonicalize returns an extended-length path; the picker wants normal paths.
fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text: &str = text.as_ref();
    text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
}

pub fn list_dirs(raw: &str) -> Result<DirList, ApiError> {
    if raw.is_empty() {
        let mut dirs = Vec::new();
        let home = home_dir();
        if let Some(home) = home.as_ref() {
            dirs.push(home.clone());
        }
        #[cfg(windows)]
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            if Path::new(&root).exists() {
                dirs.push(root);
            }
        }
        if dirs.is_empty() || (dirs.len() == 1 && home.is_some()) {
            dirs.push("/".to_owned());
        }
        return Ok(DirList {
            path: String::new(),
            parent: String::new(),
            dirs,
            files: 0,
        });
    }

    let requested = Path::new(raw);
    if !requested.is_absolute() {
        return Err(ApiError::BadRequest("path must be absolute".to_owned()));
    }
    let root = std::fs::canonicalize(requested)
        .map_err(|_| ApiError::BadRequest("cannot read directory".to_owned()))?;
    if !root.is_dir() {
        return Err(ApiError::BadRequest("path is not a directory".to_owned()));
    }
    let entries = std::fs::read_dir(&root)
        .map_err(|_| ApiError::BadRequest("cannot read directory".to_owned()))?;
    let mut dirs = Vec::new();
    let mut files = 0;
    for entry in entries {
        let entry = entry.map_err(|_| ApiError::BadRequest("cannot read directory".to_owned()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name.starts_with('$') {
            continue;
        }
        let mut is_dir = entry
            .file_type()
            .map_err(|_| ApiError::BadRequest("cannot read directory".to_owned()))?
            .is_dir();
        if !is_dir && entry.path().is_dir() {
            is_dir = true;
        }
        if is_dir {
            dirs.push(display_path(&entry.path()));
        } else {
            files += 1;
        }
    }
    let parent = root
        .parent()
        .filter(|parent| *parent != root)
        .map(display_path)
        .unwrap_or_default();
    Ok(DirList {
        path: display_path(&root),
        parent,
        dirs,
        files,
    })
}

fn clip(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= max {
        return trimmed.to_owned();
    }
    let mut out: String = chars[..max].iter().collect();
    out.push('…');
    out
}

fn replace_fold(text: &str, old: &str, new: &str) -> String {
    if old.is_empty() {
        return text.to_owned();
    }
    let lower_text = text.to_ascii_lowercase();
    let lower_old = old.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut lower_rest: &str = lower_text.as_ref();
    while let Some(index) = lower_rest.find(&lower_old) {
        out.push_str(&rest[..index]);
        out.push_str(new);
        rest = &rest[index + old.len()..];
        lower_rest = &lower_rest[index + old.len()..];
    }
    out.push_str(rest);
    out
}

fn is_local_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._%+".contains(&byte)
}

fn is_domain_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-.".contains(&byte)
}

fn is_email_domain(domain: &[u8]) -> bool {
    let Some(dot) = domain.iter().rposition(|byte| *byte == b'.') else {
        return false;
    };
    if dot == 0 || dot + 1 >= domain.len() || domain.len() - dot - 1 < 2 {
        return false;
    }
    if domain[dot + 1..]
        .iter()
        .any(|byte| !byte.is_ascii_alphabetic())
    {
        return false;
    }
    !domain[..dot]
        .split(|byte| *byte == b'.')
        .any(|label| label.is_empty())
}

fn scrub_emails(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(text.len());
    let mut cursor = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'@' {
            let mut start = index;
            while start > cursor && is_local_byte(bytes[start - 1]) {
                start -= 1;
            }
            let mut end = index + 1;
            while end < bytes.len() && is_domain_byte(bytes[end]) {
                end += 1;
            }
            if start < index && is_email_domain(&bytes[index + 1..end]) {
                out.extend_from_slice(&bytes[cursor..start]);
                out.extend_from_slice(b"<email>");
                cursor = end;
                index = end;
                continue;
            }
        }
        index += 1;
    }
    out.extend_from_slice(&bytes[cursor..]);
    String::from_utf8_lossy(&out).into_owned()
}

fn scrub_user_paths(text: &str) -> String {
    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    let mut out = Vec::with_capacity(text.len());
    let mut cursor = 0;
    let mut index = 0;
    while index < bytes.len() {
        let prefix = if index + 9 <= bytes.len()
            && bytes[index].is_ascii_alphabetic()
            && bytes[index + 1] == b':'
            && (bytes[index + 2] == b'\\' || bytes[index + 2] == b'/')
            && lower_bytes[index + 3..index + 8] == *b"users"
            && (bytes[index + 8] == b'\\' || bytes[index + 8] == b'/')
        {
            Some(9)
        } else if lower_bytes[index..].starts_with(b"/home/") {
            Some(6)
        } else if lower_bytes[index..].starts_with(b"/users/") {
            Some(7)
        } else {
            None
        };
        if let Some(length) = prefix {
            out.extend_from_slice(&bytes[cursor..index + length]);
            out.extend_from_slice(b"<user>");
            let mut end = index + length;
            while end < bytes.len()
                && !matches!(
                    bytes[end],
                    b'\\' | b'/' | b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\''
                )
            {
                end += 1;
            }
            cursor = end;
            index = end;
            continue;
        }
        index += 1;
    }
    out.extend_from_slice(&bytes[cursor..]);
    String::from_utf8_lossy(&out).into_owned()
}

fn add_replacement(replacements: &mut Vec<(String, &'static str)>, value: &str, to: &'static str) {
    if value.len() <= 3 {
        return;
    }
    replacements.push((value.to_owned(), to));
    // AppState stores the canonical `\\?\` form on Windows; reports quote the plain one.
    if let Some(plain) = value.strip_prefix(r"\\?\")
        && plain.len() > 3
    {
        replacements.push((plain.to_owned(), to));
    }
}

/// Mirrors Go's `App.Scrub`: home and library paths, user names in paths, emails.
pub fn scrub(text: &str, home: &str, library: &str) -> String {
    let mut replacements = Vec::new();
    add_replacement(&mut replacements, home, "~");
    add_replacement(&mut replacements, library, "<library>");
    // Longest first: the library usually sits inside the home folder.
    replacements.sort_by_key(|left| std::cmp::Reverse(left.0.len()));
    let mut text = text.to_owned();
    for (from, to) in replacements {
        text = replace_fold(&text, &from, to);
        text = replace_fold(&text, &from.replace('\\', "/"), to);
    }
    scrub_user_paths(&scrub_emails(&text))
}

pub fn log_limit(raw: Option<&str>) -> usize {
    raw.and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|limit| *limit > 0)
        .unwrap_or(DEFAULT_LOG_LIMIT)
        .min(MAX_LOG_LIMIT)
}

/// Scrubs and stores a client error in the ring, returning it for the JSONL sink.
pub fn record_client_error(ring: &DebugLogRing, body: ClientError, library: &str) -> LogEntry {
    let home = home_dir().unwrap_or_default();
    let kind = clip(&body.kind, 100);
    let kind = if kind.is_empty() {
        "error".to_owned()
    } else {
        scrub(&kind, &home, library)
    };
    let message = scrub(&clip(&body.message, 500), &home, library);
    let route = scrub(&clip(&body.route, 500), &home, library);
    let stack = scrub(&clip(&body.stack, 2000), &home, library);
    let request_id: String = body.request_id.trim().chars().take(40).collect();
    let mut attrs = HashMap::new();
    attrs.insert("kind".to_owned(), kind.clone());
    if !route.is_empty() {
        attrs.insert("route".to_owned(), route);
    }
    if !stack.is_empty() {
        attrs.insert("stack".to_owned(), stack);
    }
    let entry = LogEntry {
        time: crate::api::jobs::now_iso(),
        level: "error".to_owned(),
        msg: message.clone(),
        component: Some("web".to_owned()),
        request_id: if request_id.is_empty() {
            None
        } else {
            Some(request_id)
        },
        attrs: Some(attrs),
    };
    ring.push(entry.clone());
    entry
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

pub fn build_report(state: &AppState, job: &str, jobs: &[Job], ring: &DebugLogRing) -> Report {
    let settings = crate::config::Config::load().settings;
    let provider = settings
        .get("provider")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let model = settings
        .get("model")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let ui_lang = settings
        .get("ui_lang")
        .and_then(|value| value.as_str())
        .unwrap_or("en");

    let mut details = format!(
        "Carrel {} on {}/{}\n",
        state.version,
        os_name(),
        std::env::consts::ARCH
    );
    details.push_str(&format!("Chosen AI: {provider}"));
    if !model.is_empty() {
        details.push_str(&format!(" (model {model} for every task)"));
    }
    details.push('\n');
    details.push_str(&format!("Interface language: {ui_lang}\n"));

    if !job.is_empty()
        && let Some(found) = jobs.iter().find(|entry| entry.id == job)
    {
        details.push_str(&format!(
            "\nTask: {} ({}), {}\n",
            found.title, found.kind, found.status
        ));
        let mut who = found.provider.clone();
        if !found.model.is_empty() {
            who.push_str(&format!(", model {}", found.model));
        }
        if let Some(effort) = found.effort.as_ref() {
            who.push_str(&format!(", {effort} effort"));
        }
        details.push_str(&format!("Ran on: {who}\n"));
        if let Some(started) = found.started.as_ref() {
            details.push_str(&format!("Started: {started}\n"));
        }
        if let Some(error) = found.error.as_ref() {
            details.push_str(&format!("Error: {}\n", clip(error, 800)));
        }
        let mut steps = Vec::new();
        if let Some(log) = found.log.as_ref() {
            for entry in log.iter().filter(|entry| entry.kind != "text") {
                steps.push(format!(
                    "- {}: {}",
                    entry.kind,
                    clip(&entry.text, 200).replace('\n', " ")
                ));
            }
        }
        if steps.len() > 15 {
            steps.drain(..steps.len() - 15);
        }
        if !steps.is_empty() {
            details.push_str("Last steps:\n");
            details.push_str(&steps.join("\n"));
            details.push('\n');
        }
    }

    let recent = ring.recent_where(15, |entry| entry.level == "warn" || entry.level == "error");
    if !recent.is_empty() {
        details.push_str("\nRecent warnings/errors:\n");
        for entry in recent {
            let component = entry
                .component
                .as_deref()
                .filter(|value| !value.is_empty())
                .unwrap_or("app");
            details.push_str(&format!(
                "- [{}] {} ({}): {}\n",
                entry.time,
                entry.level.to_uppercase(),
                component,
                clip(&entry.msg, 200)
            ));
        }
    }

    let home = home_dir().unwrap_or_default();
    let root_display = state.library_root_display();
    Report {
        to: REPORT_TO.to_owned(),
        tag: REPORT_TAG.to_owned(),
        details: scrub(&details, &home, &root_display),
    }
}
