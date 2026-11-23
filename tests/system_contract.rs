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

use axum::http::{StatusCode, header};
use std::path::Path;
use support::*;

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn encoded(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~:/".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text: &str = text.as_ref();
    text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
}

fn home() -> String {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(key).unwrap_or_default()
}

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];

async fn post_error(router: &axum::Router, body: &str) -> StatusCode {
    let (status, _, _) = request(router, "POST", "/api/debug/client-error", JSON, body).await;
    status
}

#[tokio::test]
async fn dirs_empty_lists_home_and_drives() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/fs/dirs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let result = value(&body);
    assert_eq!(result["path"], "");
    assert_eq!(result["parent"], "");
    assert_eq!(result["files"], 0);
    let dirs = result["dirs"].as_array().unwrap();
    assert!(!dirs.is_empty());
    let home = home();
    if !home.is_empty() {
        assert!(
            dirs.iter()
                .any(|entry| entry.as_str() == Some(home.as_str()))
        );
    }
    if cfg!(windows) && Path::new("C:\\").exists() {
        assert!(dirs.iter().any(|entry| entry.as_str() == Some("C:\\")));
    }
}

#[tokio::test]
async fn dirs_relative_path_is_bad_request() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) =
        request(&router, "GET", "/api/fs/dirs?path=study%2Flessons", &[], "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value(&body)["error"], "path must be absolute");
}

#[tokio::test]
async fn dirs_lists_temp_folder_with_hidden_entries_skipped() {
    let (dir, _) = build_library();
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    std::fs::create_dir_all(root.join("visible")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    std::fs::create_dir_all(root.join(".hidden")).unwrap();
    std::fs::create_dir_all(root.join("$hidden")).unwrap();
    std::fs::write(root.join("a.txt"), "a").unwrap();
    std::fs::write(root.join("b.md"), "b").unwrap();
    std::fs::write(root.join(".secret"), "s").unwrap();

    let canonical = std::fs::canonicalize(root).unwrap();
    let uri = format!(
        "/api/fs/dirs?path={}",
        encoded(&canonical.to_string_lossy())
    );
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let result = value(&body);
    assert_eq!(result["path"], display_path(&canonical));
    assert_eq!(result["parent"], display_path(canonical.parent().unwrap()));
    assert_eq!(result["files"], 2);
    let dirs = result["dirs"].as_array().unwrap();
    assert_eq!(dirs.len(), 2, "dirs: {dirs:?}");
    let names: Vec<&str> = dirs
        .iter()
        .map(|entry| entry.as_str().unwrap().rsplit(['/', '\\']).next().unwrap())
        .collect();
    assert!(names.contains(&"visible"), "dirs: {dirs:?}");
    assert!(names.contains(&"other"), "dirs: {dirs:?}");
}

#[tokio::test]
async fn dirs_unknown_path_is_bad_request() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let missing = dir.path().join("does-not-exist");
    let uri = format!("/api/fs/dirs?path={}", encoded(&missing.to_string_lossy()));
    let (status, _, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn report_is_always_200_and_degrades_without_job() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    for uri in ["/api/report", "/api/report?job=missing-job"] {
        let (status, body, _) = request(&router, "GET", uri, &[], "").await;
        assert_eq!(status, StatusCode::OK, "uri: {uri}");
        let report = value(&body);
        assert_eq!(report["to"], "carrel@alexabena.me");
        assert_eq!(report["tag"], "[Carrel report]");
        let details = report["details"].as_str().unwrap();
        assert!(details.contains("Carrel test on "), "details: {details}");
        assert!(!details.contains("Task:"), "details: {details}");
    }
}

#[tokio::test]
async fn report_scrubs_personal_details() {
    let (dir, lib_root) = build_library();
    let state = app_state(dir.path());
    let router = router(state.clone());
    let library = display_path(&lib_root.canonicalize().unwrap());
    let home = home();
    let email = "friend.name+x@example.org";
    let body = serde_json::json!({
        "kind": "unhandledrejection",
        "message": format!("cannot open {library}\\notes.pdf and {home}/Desktop/x.pdf; mail {email}; C:\\Users\\someone\\AppData and /home/bob/.local failed"),
        "route": format!("{home}/course/1"),
        "stack": format!("at {library}/study/course.json; contact {email}"),
        "request_id": "req-12345678"
    })
    .to_string();
    assert_eq!(post_error(&router, &body).await, StatusCode::NO_CONTENT);

    let (status, response, _) = request(&router, "GET", "/api/report", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let details = value(&response)["details"].as_str().unwrap().to_owned();
    assert!(details.contains("Recent warnings/errors:"), "{details}");
    for expected in ["<library>", "<email>", "<user>"] {
        assert!(details.contains(expected), "missing {expected}: {details}");
    }
    if home.len() > 3 {
        assert!(details.contains('~'), "home not replaced: {details}");
        assert!(!details.contains(&home), "home leaked: {details}");
    }
    for leak in [library.as_str(), email, "someone", "bob", "example.org"] {
        assert!(!details.contains(leak), "leaked {leak}: {details}");
    }
}

#[tokio::test]
async fn debug_logs_empty_contract() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/debug/logs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let result = value(&body);
    assert_eq!(result["entries"], serde_json::json!([]));
    assert_eq!(result["log_file"], "");
}

#[tokio::test]
async fn debug_logs_returns_scrubbed_client_errors_and_bounds_limit() {
    let (dir, lib_root) = build_library();
    let router = router(app_state(dir.path()));
    let library = display_path(&lib_root.canonicalize().unwrap());

    let first = serde_json::json!({
        "kind": "unhandledrejection",
        "message": format!("alpha marker at {library}"),
        "stack": "at app.js:1",
        "request_id": "req-aaaaaaaa"
    })
    .to_string();
    let second = serde_json::json!({
        "kind": "error",
        "message": "beta marker",
        "route": "/course/C",
        "request_id": "req-bbbbbbbb"
    })
    .to_string();
    assert_eq!(post_error(&router, &first).await, StatusCode::NO_CONTENT);
    assert_eq!(post_error(&router, &second).await, StatusCode::NO_CONTENT);

    let (status, body, _) = request(&router, "GET", "/api/debug/logs?limit=1", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let result = value(&body);
    assert_eq!(result["log_file"], "");
    let entries = result["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["msg"], "beta marker");
    assert_eq!(entries[0]["level"], "error");
    assert_eq!(entries[0]["component"], "web");
    assert_eq!(entries[0]["request_id"], "req-bbbbbbbb");
    assert_eq!(entries[0]["attrs"]["kind"], "error");
    assert_eq!(entries[0]["attrs"]["route"], "/course/C");

    for uri in ["/api/debug/logs?limit=500", "/api/debug/logs?limit=abc"] {
        let (status, body, _) = request(&router, "GET", uri, &[], "").await;
        assert_eq!(status, StatusCode::OK);
        let entries = value(&body)["entries"].as_array().unwrap().clone();
        assert_eq!(entries.len(), 2, "uri: {uri}");
        let combined = serde_json::to_string(&entries).unwrap();
        assert!(combined.contains("<library>"), "{combined}");
        assert!(!combined.contains(&library), "{combined}");
        assert!(combined.contains("alpha marker"));
        assert!(combined.contains("at app.js:1"));
    }
}

#[tokio::test]
async fn client_error_requires_json_content_type() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, _, headers) = request(
        &router,
        "POST",
        "/api/debug/client-error",
        &[],
        r#"{"kind":"error","message":"x"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
}

#[tokio::test]
async fn app_library_stays_unported() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        r#"{"path":"/tmp/nope"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
}
