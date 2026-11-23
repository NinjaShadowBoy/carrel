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
async fn courses_list_one_card() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["stats"]["concepts"], 2);
    assert_eq!(arr[0]["stats"]["lessons_planned"], 1);
    assert!(!arr[0]["next_lesson"].is_null());
}

#[tokio::test]
async fn course_detail_shape() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["id"], "C");
    assert!(v.get("stats").is_some() && v["stats"].is_object());
    assert!(v.get("syllabus").is_some() && v["syllabus"].is_object());
    assert!(v.get("mission").is_some());
    assert!(v.get("weak_concepts").is_some() && v["weak_concepts"].is_array());
}

#[tokio::test]
async fn lesson_detail_markdown() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("# A"));
}
