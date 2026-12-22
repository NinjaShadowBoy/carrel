//! Strict gate for the optional phone/LAN listener.
//!
//! The owner router is unchanged apart from refusing to pair with itself.
//! The LAN router shares the same routes but treats every request as remote:
//! DNS-rebinding, same-origin and device-scope checks happen here, before
//! `api_headers` sees the request. Forwarded headers are trusted only from a
//! loopback TCP peer (a local Tailscale Serve proxy).

use crate::api::http_util;
use crate::remote::{DeviceInfo, OsSnapshot, RemoteState};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{ConnectInfo, Request},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::{
    net::{SocketAddr, UdpSocket},
    sync::Arc,
};

/// Which listener served a request. Inserted into request extensions so the
/// shared `api_headers` middleware can relax loopback checks only on LAN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerMode {
    Owner,
    Lan,
}

/// Peer and forwarded-header trust resolved once per request.
/// A request without a TCP peer stays untrusted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestTrust {
    pub peer_ip: String,
    pub via_proxy: bool,
    pub client_ip: String,
    pub secure: bool,
}

impl RequestTrust {
    /// Read the peer injected by `ConnectInfo` and the forwarded headers.
    pub fn from_request(request: &Request) -> Self {
        request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|peer| Self::from_peer_and_headers(peer.0, request.headers()))
            .unwrap_or_default()
    }

    pub fn from_peer_and_headers(peer: SocketAddr, headers: &HeaderMap) -> Self {
        let peer_ip = peer.ip().to_string();
        let forwarded_for = header_str(headers, "x-forwarded-for");
        let forwarded_proto = header_str(headers, "x-forwarded-proto");
        let via_proxy =
            peer.ip().is_loopback() && (!forwarded_for.is_empty() || !forwarded_proto.is_empty());
        let first_hop = forwarded_for.split(',').next().unwrap_or("").trim();
        let client_ip = if via_proxy && !first_hop.is_empty() {
            first_hop.to_owned()
        } else {
            peer_ip.clone()
        };
        // No TLS terminator in this port: HTTPS only via a trusted local proxy.
        let secure = via_proxy && forwarded_proto.eq_ignore_ascii_case("https");
        Self {
            peer_ip,
            via_proxy,
            client_ip,
            secure,
        }
    }

    /// The owner listener is a direct local connection: proxy headers grant
    /// nothing, but the peer is still the caller's address for `last_ip`.
    fn direct(mut self) -> Self {
        self.via_proxy = false;
        self.secure = false;
        self.client_ip = self.peer_ip.clone();
        self
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

/// Hosts accepted by the LAN listener's Host header.
#[derive(Clone, Debug)]
pub struct LanHosts {
    primary_ip: String,
    names: Vec<String>,
}

impl LanHosts {
    /// Production constructor. The UDP connect only asks the OS for the route;
    /// no packet is sent. Failures leave the local-IP slot empty.
    pub fn new() -> Self {
        Self::with_primary_ip(primary_local_ip())
    }

    /// Pure constructor used by offline tests.
    pub fn with_primary_ip(primary_ip: impl Into<String>) -> Self {
        Self {
            primary_ip: primary_ip.into(),
            names: Vec::new(),
        }
    }

    /// Pure constructor from an injected OS snapshot: every interface address,
    /// the host name (and `.local`) and the Tailscale name are accepted.
    #[allow(dead_code)]
    pub fn with_snapshot(snapshot: OsSnapshot) -> Self {
        let mut names: Vec<String> = snapshot
            .interfaces
            .iter()
            .map(|entry| entry.ip.trim().to_ascii_lowercase())
            .filter(|ip| !ip.is_empty())
            .collect();
        let hostname = snapshot.hostname.trim().to_ascii_lowercase();
        if !hostname.is_empty() {
            names.push(hostname.clone());
            names.push(format!("{hostname}.local"));
        }
        let tailscale_name = snapshot
            .tailscale_name
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if !tailscale_name.is_empty() {
            names.push(tailscale_name);
        }
        Self {
            primary_ip: String::new(),
            names,
        }
    }

    pub fn allowed(&self, raw: &str, configured: &[String]) -> bool {
        let name = http_util::host_name(raw);
        if name.is_empty() {
            return false;
        }
        name == "localhost"
            || name == "127.0.0.1"
            || name == "::1"
            || (!self.primary_ip.is_empty() && name == self.primary_ip.to_ascii_lowercase())
            || self.names.iter().any(|candidate| candidate == &name)
            || configured
                .iter()
                .any(|host| http_util::host_name(host) == name)
    }

    pub fn allowed_with_snapshot(
        &self,
        raw: &str,
        configured: &[String],
        snapshot: &OsSnapshot,
    ) -> bool {
        if self.allowed(raw, configured) {
            return true;
        }
        let name = http_util::host_name(raw);
        if name.is_empty() {
            return false;
        }
        let hostname = snapshot.hostname.trim().to_ascii_lowercase();
        if !hostname.is_empty() && (name == hostname || name == format!("{hostname}.local")) {
            return true;
        }
        let tailscale_name = snapshot
            .tailscale_name
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if !tailscale_name.is_empty() && name == tailscale_name {
            return true;
        }
        snapshot
            .interfaces
            .iter()
            .any(|entry| entry.ip.trim().eq_ignore_ascii_case(&name))
    }
}

impl Default for LanHosts {
    fn default() -> Self {
        Self::new()
    }
}

fn primary_local_ip() -> String {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return String::new();
    };
    if socket.connect("8.8.8.8:80").is_err() {
        return String::new();
    }
    socket
        .local_addr()
        .map(|addr| addr.ip().to_string())
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug)]
enum Scope {
    Public,
    Read,
    Study,
    Owner,
}

impl Scope {
    fn may(self, device: &DeviceInfo) -> bool {
        match self {
            Self::Public => true,
            Self::Read => true,
            Self::Study => device.scope == "study",
            Self::Owner => false,
        }
    }
}

/// A study device may continue work, not plan the course.
const DEVICE_JOBS: &[&str] = &[
    "lesson.create",
    "lesson.translate",
    "bank.extend",
    "exam.grade",
];

fn required_scope(method: &Method, path: &str) -> Scope {
    if method == Method::POST && path == "/api/remote/pair" {
        return Scope::Public;
    }
    if method == Method::DELETE && path == "/api/remote/session" {
        return Scope::Read;
    }
    if method == Method::POST && path == "/api/debug/client-error" {
        return Scope::Read;
    }
    if method == Method::POST && path == "/api/jobs" {
        return Scope::Study;
    }
    #[cfg(feature = "assistant")]
    if method == Method::POST && path == "/api/chat/turn" {
        return Scope::Study;
    }
    #[cfg(feature = "assistant")]
    if method == Method::DELETE && path.starts_with("/api/chat/threads/") {
        return Scope::Study;
    }
    // The request carries a real id, not Axum's `{id}` template.
    let job_tail = path.strip_prefix("/api/jobs/").unwrap_or_default();
    let job_parts: Vec<&str> = job_tail.split('/').collect();
    if method == Method::GET && job_parts.len() == 1 && !job_tail.is_empty() {
        return Scope::Read;
    }
    if method == Method::POST && matches!(job_parts.as_slice(), [_, "cancel" | "resume"]) {
        return Scope::Study;
    }

    if method == Method::GET {
        return match path {
            #[cfg(feature = "changelog")]
            "/api/changelog" => Scope::Read,
            #[cfg(feature = "rewards")]
            "/api/study-days" => Scope::Read,
            #[cfg(feature = "analytics")]
            "/api/usage" | "/api/analytics" | "/api/learning-analytics" => Scope::Read,
            "/api/app" | "/api/courses" | "/api/events" | "/api/jobs" | "/api/report" => {
                Scope::Read
            }
            _ => course_scope(method, path),
        };
    }

    course_scope(method, path)
}

fn course_scope(method: &Method, path: &str) -> Scope {
    let Some(tail) = path.strip_prefix("/api/courses/") else {
        return Scope::Owner;
    };
    let parts: Vec<&str> = tail.split('/').collect();
    if parts.first() == Some(&"candidates") {
        return Scope::Owner;
    }
    match (method.as_str(), parts.as_slice()) {
        ("GET", [_]) => Scope::Read,
        (
            "GET",
            [
                _,
                "file" | "glossary" | "resources" | "reference" | "offline" | "materials"
                | "digests" | "files" | "records" | "search",
            ],
        ) => Scope::Read,
        ("GET", [_, "reference", _]) => Scope::Read,
        ("GET", [_, "lessons", _] | [_, "lessons", _, "asset"]) => Scope::Read,
        ("GET", [_, "lessons", _, "diagrams", _, "variants"]) => Scope::Read,
        ("GET", [_, "export", "notebook"]) => Scope::Owner,
        ("GET", [_, "exam", "summary" | "asset"]) => Scope::Read,
        ("GET", [_, "exam", "attempts", _] | [_, "exam", "attempts", _, "scans"]) => Scope::Read,
        ("POST", [_, "exam", "attempts"]) => Scope::Study,
        ("PUT", [_, "exam", "attempts", _]) => Scope::Study,
        (
            "POST",
            [
                _,
                "exam",
                "attempts",
                _,
                "start" | "submit" | "abandon" | "contest" | "scans" | "grade",
            ],
        ) => Scope::Study,
        ("POST", [_, "lessons", _, "diagrams", _, "redraw" | "drill"]) => Scope::Study,
        ("POST", [_, "lessons", _, "threads"] | [_, "lessons", _, "threads", _, "messages"]) => {
            Scope::Study
        }
        ("PUT", [_, "lessons", _, "progress"])
        | ("PUT", [_, "lessons", _, "threads", _])
        | ("PUT", [_, "lessons", _, "diagrams", _, "active"]) => Scope::Study,
        ("PUT", [_, "diagrams", "cache"] | [_, "skipped"]) => Scope::Study,
        (
            "DELETE",
            [_, "lessons", _, "diagrams", _, "variants", _]
            | [_, "lessons", _, "threads", _]
            | [_, "lessons", _, "tutor"],
        ) => Scope::Study,
        _ => Scope::Owner,
    }
}

/// Outer layer for both listener clones.
pub async fn listener_gate(
    mode: ListenerMode,
    hosts: LanHosts,
    remote: Arc<RemoteState>,
    mut request: Request,
    next: Next,
) -> Response {
    let trust = RequestTrust::from_request(&request);
    match mode {
        ListenerMode::Owner => {
            request.extensions_mut().insert(ListenerMode::Owner);
            request.extensions_mut().insert(trust.direct());
            if request.method() == Method::POST && request.uri().path() == "/api/remote/pair" {
                return json_error(StatusCode::BAD_REQUEST, "pair from the phone, not the PC");
            }
            next.run(request).await
        }
        ListenerMode::Lan => {
            request.extensions_mut().insert(ListenerMode::Lan);
            request.extensions_mut().insert(trust.clone());
            lan_gate(hosts, remote, trust, request, next).await
        }
    }
}

async fn lan_gate(
    hosts: LanHosts,
    remote: Arc<RemoteState>,
    trust: RequestTrust,
    mut request: Request,
    next: Next,
) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let mut configured = remote.runtime().hosts;
    let tailscale_name = match remote.tailscale_dns_name_if_fresh() {
        Some(name) => name,
        None => {
            let r = Arc::clone(&remote);
            tokio::task::spawn_blocking(move || r.tailscale_dns_name())
                .await
                .unwrap_or_default()
        }
    };
    if !tailscale_name.is_empty() {
        configured.push(tailscale_name);
    }
    let snapshot = match remote.current_os_snapshot_if_fresh() {
        Some(snapshot) => snapshot,
        None => {
            let r = Arc::clone(&remote);
            tokio::task::spawn_blocking(move || r.current_os_snapshot())
                .await
                .unwrap_or_default()
        }
    };
    if !hosts.allowed_with_snapshot(host, &configured, &snapshot) {
        return lan_response((StatusCode::FORBIDDEN, "forbidden host").into_response());
    }
    if let Some(origin) = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        && !http_util::origin_authority(origin)
            .is_some_and(|authority| authority.eq_ignore_ascii_case(host.trim()))
    {
        return lan_response((StatusCode::FORBIDDEN, "forbidden origin").into_response());
    }

    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let is_api = path == "/api" || path.starts_with("/api/");
    if !is_api {
        return lan_response(next.run(request).await);
    }

    if !matches!(method, Method::GET | Method::HEAD)
        && request
            .headers()
            .get("x-carrel")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            != Some("1")
    {
        return lan_response(json_error(StatusCode::FORBIDDEN, "missing X-Carrel header"));
    }

    let paired = http_util::cookie_value(request.headers(), http_util::DEVICE_COOKIE)
        .and_then(|cookie| remote.authenticate(&cookie, &trust.client_ip));
    let pair_route = method == Method::POST && path == "/api/remote/pair";
    let Some(device) = paired else {
        if !pair_route {
            return lan_response(json_error(
                StatusCode::UNAUTHORIZED,
                "this device is not paired; scan the QR code on the PC",
            ));
        }
        return lan_response(next.run(request).await);
    };

    if !required_scope(&method, &path).may(&device) {
        return lan_response(json_error(
            StatusCode::FORBIDDEN,
            "not allowed from a paired device; use the PC",
        ));
    }
    if method == Method::POST && path == "/api/jobs" && !device_job_allowed(&mut request).await {
        return lan_response(json_error(
            StatusCode::FORBIDDEN,
            "not allowed from a paired device; use the PC",
        ));
    }

    request.extensions_mut().insert(device);
    lan_response(next.run(request).await)
}

async fn device_job_allowed(request: &mut Request) -> bool {
    let body = std::mem::replace(request.body_mut(), Body::empty());
    // Fail closed: an oversized or unreadable body must not bypass the job gate.
    let Ok(bytes) = to_bytes(body, 32 * 1024 * 1024).await else {
        return false;
    };
    let kind = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value.get("type")?.as_str().map(str::to_owned));
    *request.body_mut() = Body::from(bytes);
    kind.is_none_or(|kind| DEVICE_JOBS.contains(&kind.as_str()))
}

fn lan_response(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    response
}

fn json_error(status: StatusCode, message: &str) -> Response {
    let code = match status {
        StatusCode::UNAUTHORIZED => "UNAUTHORIZED",
        StatusCode::FORBIDDEN => "FORBIDDEN",
        StatusCode::BAD_REQUEST => "BAD_REQUEST",
        _ => "ERROR",
    };
    let hint = match status {
        StatusCode::UNAUTHORIZED => "Pair this device from the PC to access Carrel.",
        StatusCode::FORBIDDEN => "This action requires owner access on the PC.",
        _ => "Check the request and try again.",
    };
    let mut response = (
        status,
        Json(json!({
            "error": message,
            "code": code,
            "message": message,
            "hint": hint
        })),
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

/// Bind `127.0.0.1:<preferred>`, falling back across the next 20 ports and then
/// an OS ephemeral port if `<preferred>` is already in use.
pub async fn bind_loopback_with_fallback(
    preferred: u16,
) -> std::io::Result<(tokio::net::TcpListener, u16)> {
    match tokio::net::TcpListener::bind(("127.0.0.1", preferred)).await {
        Ok(listener) => {
            let port = listener.local_addr()?.port();
            return Ok((listener, port));
        }
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse && preferred != 0 => {
            tracing::warn!(
                preferred_port = preferred,
                "port already in use; trying next free loopback port"
            );
        }
        Err(err) => return Err(err),
    }
    for offset in 1..=20_u16 {
        let Some(candidate) = preferred.checked_add(offset) else {
            break;
        };
        if let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", candidate)).await {
            let port = listener.local_addr()?.port();
            return Ok((listener, port));
        }
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}
