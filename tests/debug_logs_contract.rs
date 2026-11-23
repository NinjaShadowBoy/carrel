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

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::*;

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
