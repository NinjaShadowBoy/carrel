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

use support::*;

#[tokio::test]
async fn foreign_host_403() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(
        &router,
        "GET",
        "/api/app",
        &[("Host", "evil.example:4517")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(body, b"forbidden host");
}

#[tokio::test]
async fn foreign_origin_403() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(
        &router,
        "GET",
        "/api/app",
        &[("Origin", "http://evil.example")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(body, b"forbidden origin");
}

#[tokio::test]
async fn text_plain_put_415() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/app",
        &[("Content-Type", "text/plain")],
        "{}",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn text_plain_post_415() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/app",
        &[("Content-Type", "text/plain")],
        "{}",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn file_escape_400() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, _, _) = request(&router, "GET", "/api/courses/C/file?path=../../x", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn file_notes_pdf_200() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(
        &router,
        "GET",
        "/api/courses/C/file?path=notes.pdf",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"%PDF");
}

#[tokio::test]
async fn spa_fallback_200() {
    let index = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist")
        .join("index.html");
    if !index.is_file() {
        return;
    }
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/some/spa/route", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("<html"));
}

#[tokio::test]
async fn api_nope_404_no_store() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, _, headers) = request(&router, "GET", "/api/nope", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(
        headers.get(axum::http::header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
}

#[tokio::test]
async fn json_body_over_32mib_is_413() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    // A real 33 MiB JSON body (the helper sets a matching Content-Length).
    // PUT /api/remote uses a plain `Json` extractor with no inner route cap,
    // so the API-wide 32 MiB default is the limit under test.
    let pad = "x".repeat(33 * 1024 * 1024);
    let body = format!(r#"{{"enabled":false,"pad":"{pad}"}}"#);
    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/remote",
        &[("Content-Type", "application/json")],
        &body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn json_body_between_2mib_and_32mib_is_accepted() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let pad = "x".repeat(3 * 1024 * 1024);
    let body = format!(r#"{{"enabled":false,"pad":"{pad}"}}"#);
    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/remote",
        &[("Content-Type", "application/json")],
        &body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
}
