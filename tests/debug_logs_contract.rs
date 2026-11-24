// Source modules are included wholesale by #[path]; unused helpers are expected here.
#![allow(dead_code)]

#[path = "../src/api/mod.rs"]
mod api;
#[path = "../src/app.rs"]
mod app;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/fsutil.rs"]
mod fsutil;
#[path = "../src/library.rs"]
mod library;
#[path = "../src/model.rs"]
mod model;

mod support;

use api::system_routes::system::{ClientError, DebugLogRing, TraceRingLayer, record_client_error};
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::sync::Arc;
use support::*;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::prelude::*;

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

async fn entries(router: &axum::Router, uri: &str) -> Vec<Value> {
    let (status, body, _) = request(router, "GET", uri, &[], "").await;
    assert_eq!(status, StatusCode::OK, "uri: {uri}");
    value(&body)["entries"].as_array().unwrap().clone()
}

fn messages(entries: &[Value]) -> Vec<&str> {
    entries
        .iter()
        .map(|entry| entry["msg"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn debug_logs_filters_like_go_and_reports_the_jsonl_path() {
    // This binary owns CARREL_CONFIG_DIR: set it before the first router builds
    // the process-wide logger so the reported path is deterministic.
    let cfg_dir = tempfile::tempdir().unwrap();
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", cfg_dir.path());
    }
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));

    for (message, request_id) in [
        ("alpha marker", "req-aaaaaaaa"),
        ("beta marker", "req-bbbbbbbb"),
        ("gamma marker", "req-cccccccc"),
    ] {
        let payload = json!({
            "kind": "error",
            "message": message,
            "route": "/course/C",
            "request_id": request_id,
        })
        .to_string();
        let (status, _, _) =
            request(&router, "POST", "/api/debug/client-error", JSON, &payload).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    let all = entries(&router, "/api/debug/logs").await;
    assert_eq!(
        messages(&all),
        ["alpha marker", "beta marker", "gamma marker"]
    );

    let (status, body, _) = request(&router, "GET", "/api/debug/logs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let expected = cfg_dir.path().join("logs").join("carrel.jsonl");
    assert_eq!(value(&body)["log_file"], json!(expected.to_string_lossy()));

    let selected = entries(&router, "/api/debug/logs?request_id=req-bbbbbbbb").await;
    assert_eq!(messages(&selected), ["beta marker"]);
    assert!(
        entries(&router, "/api/debug/logs?request_id=req-unknown")
            .await
            .is_empty()
    );

    for component in ["web", "WEB", "WeB"] {
        let found = entries(&router, &format!("/api/debug/logs?component={component}")).await;
        assert_eq!(
            messages(&found),
            ["alpha marker", "beta marker", "gamma marker"]
        );
    }
    assert!(
        entries(&router, "/api/debug/logs?component=api")
            .await
            .is_empty()
    );

    // Client errors are all level=error; Go still admits them through warn,
    // debug and an unrecognised (debug fallback) level.
    for level in ["error", "debug", "warn", "bogus"] {
        let found = entries(&router, &format!("/api/debug/logs?level={level}")).await;
        assert_eq!(
            messages(&found),
            ["alpha marker", "beta marker", "gamma marker"],
            "level: {level}"
        );
    }

    let limited = entries(&router, "/api/debug/logs?component=WEB&level=error&limit=1").await;
    assert_eq!(messages(&limited), ["gamma marker"]);
    let combined = entries(
        &router,
        "/api/debug/logs?component=web&request_id=req-aaaaaaaa&limit=1",
    )
    .await;
    assert_eq!(messages(&combined), ["alpha marker"]);
}

#[test]
fn log_filter_applies_the_go_level_threshold() {
    use api::system_routes::system::{DebugLogRing, LogEntry, LogQuery};

    let ring = DebugLogRing::default();
    for (level, msg) in [
        ("debug", "d"),
        ("info", "i"),
        ("warn", "w"),
        ("error", "e"),
        ("mystery", "m"),
    ] {
        ring.push(LogEntry {
            time: String::new(),
            level: level.to_owned(),
            msg: msg.to_owned(),
            component: None,
            request_id: None,
            attrs: None,
        });
    }

    let kept = |level: &str| {
        let query = LogQuery {
            limit: None,
            level: Some(level.to_owned()),
            component: None,
            request_id: None,
        };
        ring.recent_where(100, query.keep())
            .into_iter()
            .map(|entry| entry.msg)
            .collect::<Vec<_>>()
            .join(",")
    };
    assert_eq!(kept("debug"), "d,i,w,e,m");
    assert_eq!(kept("bogus"), "d,i,w,e,m");
    assert_eq!(kept("info"), "i,w,e");
    assert_eq!(kept("warn"), "w,e");
    assert_eq!(kept("error"), "e");
    assert_eq!(kept("WARNING"), "w,e");
}

#[tokio::test]
async fn trace_layer_captures_warn_with_level_component_and_request_id() {
    let ring = Arc::new(DebugLogRing::default());
    let subscriber = tracing_subscriber::registry().with(TraceRingLayer::new(ring.clone()));
    async {
        let span = tracing::info_span!("api_request", request_id = "req-12345678");
        let _guard = span.enter();
        tracing::warn!(component = "api", status = 503, "captured warning");
        tracing::info!(component = "api", "ignored info");
    }
    .with_subscriber(subscriber)
    .await;

    let entries = ring.recent_where(100, |_| true);
    assert_eq!(entries.len(), 1, "entries: {entries:?}");
    let entry = &entries[0];
    assert_eq!(entry.level, "warn");
    assert_eq!(entry.component.as_deref(), Some("api"));
    assert_eq!(entry.request_id.as_deref(), Some("req-12345678"));
    assert_eq!(entry.msg, "captured warning");
    let attrs = entry.attrs.as_ref().unwrap();
    assert_eq!(attrs.get("status").map(String::as_str), Some("503"));
    assert_eq!(attrs.get("component"), None);
}

#[tokio::test]
async fn trace_layer_drops_unlisted_fields() {
    let ring = Arc::new(DebugLogRing::default());
    let subscriber = tracing_subscriber::registry().with(TraceRingLayer::new(ring.clone()));
    async {
        tracing::warn!(
            component = "app",
            token = "secret",
            answer = "secret",
            path = "secret",
            "marker"
        );
    }
    .with_subscriber(subscriber)
    .await;

    let entries = ring.recent_where(100, |_| true);
    assert_eq!(entries.len(), 1, "entries: {entries:?}");
    let entry = &entries[0];
    assert_eq!(entry.level, "warn");
    assert_eq!(entry.component.as_deref(), Some("app"));
    assert_eq!(entry.msg, "marker");
    assert!(
        entry.attrs.as_ref().is_none_or(|attrs| attrs.is_empty()),
        "attrs: {:?}",
        entry.attrs
    );
    assert!(!serde_json::to_string(entry).unwrap().contains("secret"));
}

#[tokio::test]
async fn trace_layer_captures_http_info_with_go_fields() {
    let ring = Arc::new(DebugLogRing::default());
    let subscriber = tracing_subscriber::registry().with(TraceRingLayer::new(ring.clone()));
    async {
        let span = tracing::info_span!("api_request", request_id = "req-http0001");
        let _guard = span.enter();
        tracing::info!(
            component = "http",
            method = "PUT",
            path = "/api/app/settings",
            status = 204,
            duration_ms = 12,
            "http request"
        );
        tracing::info!(component = "api", "ordinary info");
    }
    .with_subscriber(subscriber)
    .await;

    let entries = ring.recent_where(100, |_| true);
    assert_eq!(entries.len(), 1, "entries: {entries:?}");
    let entry = &entries[0];
    assert_eq!(entry.level, "info");
    assert_eq!(entry.component.as_deref(), Some("http"));
    assert_eq!(entry.request_id.as_deref(), Some("req-http0001"));
    assert_eq!(entry.msg, "http request");
    let attrs = entry.attrs.as_ref().unwrap();
    assert_eq!(attrs.get("method").map(String::as_str), Some("PUT"));
    assert_eq!(
        attrs.get("path").map(String::as_str),
        Some("/api/app/settings")
    );
    assert_eq!(attrs.get("status").map(String::as_str), Some("204"));
    assert_eq!(attrs.get("duration_ms").map(String::as_str), Some("12"));
    assert_eq!(attrs.get("component"), None);
}

#[tokio::test]
async fn trace_layer_skips_sink_marked_events() {
    let ring = Arc::new(DebugLogRing::default());
    let subscriber = tracing_subscriber::registry().with(TraceRingLayer::new(ring.clone()));
    async {
        tracing::warn!(sink = "jsonl", "recursion marker");
        tracing::warn!(sink = "client_error", "client marker");
    }
    .with_subscriber(subscriber)
    .await;
    assert!(ring.recent_where(100, |_| true).is_empty());
}

#[tokio::test]
async fn client_error_is_not_duplicated_by_the_trace_layer() {
    let ring = Arc::new(DebugLogRing::default());
    let subscriber = tracing_subscriber::registry().with(TraceRingLayer::new(ring.clone()));
    async {
        record_client_error(
            &ring,
            ClientError {
                kind: "error".to_owned(),
                message: "client error marker".to_owned(),
                route: String::new(),
                stack: String::new(),
                request_id: "req-client0001".to_owned(),
            },
            "",
        );
    }
    .with_subscriber(subscriber)
    .await;

    let entries = ring.recent_where(100, |_| true);
    assert_eq!(entries.len(), 1, "entries: {entries:?}");
    assert_eq!(entries[0].msg, "client error marker");
    assert_eq!(entries[0].component.as_deref(), Some("web"));
}
