mod support;

use axum::http::{StatusCode, header};
use support::*;

async fn assert_bodyless_write_415(method: &str) {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, headers) = request(&router, method, "/api/jobs/nope/cancel", &[], "").await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["error"], "Content-Type must be application/json");
    assert_eq!(parsed["code"], "UNSUPPORTED_MEDIA_TYPE");
    assert_eq!(parsed["message"], "Content-Type must be application/json");
    assert!(parsed["hint"].as_str().is_some_and(|h| !h.is_empty()));
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert!(headers.contains_key("x-request-id"));
}

#[tokio::test]
async fn bodyless_post_without_json_header_is_415() {
    assert_bodyless_write_415("POST").await;
}

#[tokio::test]
async fn bodyless_put_without_json_header_is_415() {
    assert_bodyless_write_415("PUT").await;
}

#[tokio::test]
async fn bodyless_patch_without_json_header_is_415() {
    assert_bodyless_write_415("PATCH").await;
}

#[tokio::test]
async fn bodyless_writes_with_json_header_skip_the_guard() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    // Axum answers 404 for POST and 405 for PUT/PATCH on this POST-only route;
    // neither may be mistaken for a Content-Type guard rejection.
    for (method, expected) in [
        ("POST", StatusCode::NOT_FOUND),
        ("PUT", StatusCode::METHOD_NOT_ALLOWED),
        ("PATCH", StatusCode::METHOD_NOT_ALLOWED),
    ] {
        let (status, _, _) = request(
            &router,
            method,
            "/api/jobs/nope/cancel",
            &[("Content-Type", "application/json")],
            "",
        )
        .await;
        assert_eq!(status, expected, "method: {method}");
    }
}

#[tokio::test]
async fn json_content_type_with_charset_is_accepted_when_bodyless() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/jobs/nope/cancel",
        &[("Content-Type", "application/json; charset=utf-8")],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
