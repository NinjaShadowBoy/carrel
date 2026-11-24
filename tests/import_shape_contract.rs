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

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use support::*;
use tower::ServiceExt;

async fn post_with_len(
    api: &Router,
    uri: &str,
    content_type: Option<&str>,
    body: Vec<u8>,
    declared_len: Option<u64>,
) -> (StatusCode, Vec<u8>) {
    let len = declared_len.unwrap_or(body.len() as u64);
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, "localhost:4517")
        .header(header::CONTENT_LENGTH, len.to_string());
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct);
    }
    let req = builder.body(Body::from(body)).unwrap();
    let resp = api.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, bytes)
}

async fn post(
    api: &Router,
    uri: &str,
    content_type: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, Vec<u8>) {
    post_with_len(api, uri, content_type, body, None).await
}

async fn course_package(api: &Router) -> Vec<u8> {
    let req = Request::builder()
        .method("GET")
        .uri("/api/courses/C/export?kind=course")
        .header(header::HOST, "localhost:4517")
        .body(Body::empty())
        .unwrap();
    let resp = api.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

fn multipart(fields: &[(&str, &str)], zip: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----carrel-import-boundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"pack.carrel\"\r\nContent-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(zip);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn raw_zip_import_still_works() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let (status, body) = post(
        &api,
        "/api/import?target=new&name=RawImport",
        Some("application/zip"),
        package,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["course"], "RawImport");
    assert!(root.join("RawImport/study/course.json").is_file());
}

#[tokio::test]
async fn multipart_file_and_form_options_import() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let (content_type, body) = multipart(
        &[
            ("target", "new"),
            ("name", "FormImport"),
            ("overwrite", "1"),
        ],
        &package,
    );
    let (status, response) = post(&api, "/api/import", Some(&content_type), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let doc: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(doc["course"], "FormImport");
    assert!(root.join("FormImport/study/course.json").is_file());

    // Go gives a non-empty query value priority over the same multipart field.
    let (content_type, body) = multipart(&[("target", "new"), ("name", "FormName")], &package);
    let (status, response) = post(
        &api,
        "/api/import?target=new&name=QueryWins",
        Some(&content_type),
        body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let doc: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(doc["course"], "QueryWins");
}

#[tokio::test]
async fn unsupported_content_type_is_400() {
    let (dir, _) = build_library();
    let api = router(app_state(dir.path()));

    let (status, _) = post(&api, "/api/import", Some("text/plain"), b"PK".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn over_cap_content_length_is_413_without_reading_the_body() {
    let (dir, _) = build_library();
    let api = router(app_state(dir.path()));

    // A tiny body with an over-cap declared length: the handler must reject it
    // before reading or allocating anything near 300 MB.
    let (status, body) = post_with_len(
        &api,
        "/api/import",
        Some("application/zip"),
        b"PK".to_vec(),
        Some((300u64 << 20) + 1),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(doc["error"].as_str().unwrap().contains("300 MB"));
}

#[tokio::test]
async fn multipart_import_over_32mib_is_accepted() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    // The import route keeps its own 300 MiB cap; the API-wide 32 MiB default
    // must not reject a large multipart upload before the handler sees it.
    let pad = "x".repeat(33 * 1024 * 1024);
    let (content_type, body) = multipart(
        &[("target", "new"), ("name", "BigImport"), ("pad", &pad)],
        &package,
    );
    let (status, response) = post(&api, "/api/import", Some(&content_type), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    assert!(root.join("BigImport/study/course.json").is_file());
}
