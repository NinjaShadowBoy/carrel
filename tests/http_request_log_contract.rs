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

use api::system_routes::system::{TraceRingLayer, process_ring};
use axum::http::StatusCode;
use serde_json::{Value, json};
use support::*;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::prelude::*;

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn api_headers_emit_go_shaped_http_request_entries() {
    let cfg_dir = tempfile::tempdir().unwrap();
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", cfg_dir.path());
    }
    // system routes must share the ring the tracing layer writes to.
    let ring = process_ring();
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let subscriber = tracing_subscriber::registry().with(TraceRingLayer::new(ring));

    async {
        let payload = json!({
            "kind": "error",
            "message": "http bridge marker",
            "route": "/api/debug/client-error",
            "request_id": "req-httpinfo0001",
        })
        .to_string();
        let (status, _, _) = request(
            &router,
            "POST",
            "/api/debug/client-error",
            &[
                ("content-type", "application/json"),
                ("x-request-id", "req-httpinfo0001"),
            ],
            &payload,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let (status, _, headers) = request(
            &router,
            "POST",
            "/api/courses?token=never",
            &[
                ("content-type", "text/plain"),
                ("x-request-id", "req-http415mark"),
            ],
            "{}",
        )
        .await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(headers["x-request-id"].to_str().unwrap(), "req-http415mark");

        let (status, _, _) = request(
            &router,
            "GET",
            "/api/http-missing-marker?token=never",
            &[("x-request-id", "req-http404mark")],
            "",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _, _) = request(
            &router,
            "GET",
            "/api/courses/C/file?path=figure.fig.json",
            &[("x-request-id", "req-httpfigmissing")],
            "",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    .with_subscriber(subscriber)
    .await;

    let (status, body, _) = request(&router, "GET", "/api/debug/logs", JSON, "").await;
    assert_eq!(status, StatusCode::OK);
    let entries = value(&body)["entries"].as_array().unwrap().clone();
    let http = |id: &str| -> Value {
        let entry = entries
            .iter()
            .find(|entry| entry["msg"] == "http request" && entry["request_id"] == id)
            .unwrap_or_else(|| panic!("missing http request entry for {id}: {entries:?}"));
        (*entry).clone()
    };

    let info = http("req-httpinfo0001");
    assert_eq!(info["level"], "info");
    assert_eq!(info["component"], "http");
    assert_eq!(info["attrs"]["method"], "POST");
    assert_eq!(info["attrs"]["path"], "/api/debug/client-error");
    assert_eq!(info["attrs"]["status"], "204");
    assert!(info["attrs"]["duration_ms"].is_number() || info["attrs"]["duration_ms"].is_string());

    let unsupported = http("req-http415mark");
    assert_eq!(unsupported["level"], "warn");
    assert_eq!(unsupported["attrs"]["method"], "POST");
    assert_eq!(unsupported["attrs"]["path"], "/api/courses");
    assert_eq!(unsupported["attrs"]["status"], "415");
    assert!(!unsupported["attrs"].to_string().contains("token=never"));

    let missing = http("req-http404mark");
    assert_eq!(missing["level"], "warn");
    assert_eq!(missing["attrs"]["method"], "GET");
    assert_eq!(missing["attrs"]["path"], "/api/http-missing-marker");
    assert_eq!(missing["attrs"]["status"], "404");
    assert!(!missing["attrs"].to_string().contains("token=never"));

    assert!(
        !entries
            .iter()
            .any(|entry| entry["request_id"] == "req-httpfigmissing"),
        "optional sidecar 404 must stay at DEBUG: {entries:?}"
    );
}
