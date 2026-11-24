use crate::app::AppState;
use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use std::{net::SocketAddr, path::PathBuf};
use tempfile::TempDir;
use tower::ServiceExt;

pub const BANK_JSON: &str = r#"{"course": "C", "version": 1, "topics": [{"id": "m1", "title": "M1"}, {"id": "m2", "title": "M2"}],
 "concepts": [
  {"id": "c1", "topic": "m1", "title": "C1", "sources": ["s"], "variants": [
    {"id": "c1.a", "format": "mcq", "level": 1, "prompt": "P", "options": ["aa", "bb"], "key": 1, "choice_points": 1, "model_answer": "M"},
    {"id": "c1.b", "format": "short", "level": 1, "prompt": "P", "rubric": [{"id": "r1", "pts": 1, "point": "x"}, {"id": "r2", "pts": 1, "point": "y"}], "model_answer": "M"}]},
  {"id": "c2", "topic": "m2", "title": "C2", "sources": ["s"], "variants": [
    {"id": "c2.a", "format": "open", "level": 1, "prompt": "P", "rubric": [{"id": "r1", "pts": 2, "point": "x"}], "model_answer": "M"},
    {"id": "c2.b", "format": "exercise", "level": 3, "prompt": "P", "rubric": [{"id": "r1", "pts": 2, "point": "x"}], "model_answer": "M"}]}]}"#;

pub fn build_library() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = dir.path().to_path_buf();
    std::fs::write(root.join("carrel.json"), "{}").unwrap();

    let c = root.join("C");
    let study = c.join("study");
    std::fs::create_dir_all(study.join("lessons").join("0001-a")).unwrap();
    std::fs::create_dir_all(study.join("exam")).unwrap();

    std::fs::write(
        study.join("course.json"),
        r##"{"title": "C", "short": "C", "color": "#123456", "languages": ["en"], "primary_language": "en",
        "mode": "materials", "materials": [], "restricted": false, "created": "2026-11-14T13:00:00+01:00"}"##,
    )
    .unwrap();
    std::fs::write(
        study.join("syllabus.json"),
        r#"{"modules": [{"id": "m1", "title": "M1", "lessons": [{"id": "0001-a", "title": "A", "concepts": ["c1"]}]},
        {"id": "m2", "title": "M2", "lessons": []}]}"#,
    )
    .unwrap();
    std::fs::write(study.join("exam").join("bank.json"), BANK_JSON).unwrap();
    std::fs::write(
        study.join("lessons").join("0001-a").join("lesson.json"),
        r#"{"id": "0001-a", "module": "m1", "title": "A", "concepts": ["c1"]}"#,
    )
    .unwrap();
    std::fs::write(
        study.join("lessons").join("0001-a").join("lesson.en.md"),
        "# A\n\nText.\n",
    )
    .unwrap();
    std::fs::write(c.join("notes.pdf"), "%PDF").unwrap();

    (dir, root)
}

pub fn app_state(dir: &std::path::Path) -> AppState {
    AppState::new(dir, "test").unwrap()
}

pub fn router(state: AppState) -> Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    crate::api::app(state, web_dir)
}

pub async fn request(
    router: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (StatusCode, Vec<u8>, axum::http::HeaderMap) {
    send(None, router, method, uri, headers, body).await
}

/// Inject the TCP peer that production receives from `ConnectInfo`. Requests
/// made through `request` have no peer and stay untrusted (fail closed).
#[allow(dead_code)]
pub async fn request_from(
    peer: SocketAddr,
    router: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (StatusCode, Vec<u8>, axum::http::HeaderMap) {
    send(Some(peer), router, method, uri, headers, body).await
}

async fn send(
    peer: Option<SocketAddr>,
    router: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (StatusCode, Vec<u8>, axum::http::HeaderMap) {
    let mut builder = Request::builder().method(method).uri(uri);
    let mut has_host = false;
    let mut has_cl = false;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("host") {
            has_host = true;
        }
        if k.eq_ignore_ascii_case("content-length") {
            has_cl = true;
        }
        builder = builder.header(*k, *v);
    }
    if !has_host {
        builder = builder.header(header::HOST, "localhost:4517");
    }
    if !has_cl && !body.is_empty() {
        builder = builder.header(header::CONTENT_LENGTH, body.len().to_string());
    }
    let mut req = builder.body(Body::from(body.to_string())).unwrap();
    if let Some(peer) = peer {
        req.extensions_mut().insert(ConnectInfo(peer));
    }
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let hdrs = resp.headers().clone();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, body, hdrs)
}
