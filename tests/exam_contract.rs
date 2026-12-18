mod support;

use support::*;

fn assert_no_exam_secrets(body: &[u8]) {
    let text = String::from_utf8_lossy(body);
    for secret in [
        "rubric",
        "key",
        "model_answer",
        "explanation",
        "solution_diagram",
    ] {
        assert!(
            !text.contains(&format!("\"{}\"", secret)),
            "body leaked {secret}: {text}"
        );
    }
}

fn build_bankless_library() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path().to_path_buf();
    std::fs::write(root.join("carrel.json"), "{}").unwrap();
    let study = root.join("C").join("study");
    std::fs::create_dir_all(&study).unwrap();
    std::fs::write(study.join("course.json"), r#"{"title":"C"}"#).unwrap();
    (dir, root)
}

#[tokio::test]
async fn exam_create_hides_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert!(v["id"].is_string());
    assert_eq!(v["lang"], "both");
    let text = String::from_utf8_lossy(&resp);
    for secret in [
        "rubric",
        "key",
        "model_answer",
        "explanation",
        "solution_diagram",
    ] {
        assert!(
            !text.contains(&format!("\"{}\"", secret)),
            "body leaked {}",
            secret
        );
    }
}

#[tokio::test]
async fn exam_get_in_progress_hides_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let uri = format!("/api/courses/C/exam/attempts/{}", id);
    let (status, resp, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert!(v["id"].is_string());
    assert_eq!(v["lang"], "both");
    let text = String::from_utf8_lossy(&resp);
    for secret in [
        "rubric",
        "key",
        "model_answer",
        "explanation",
        "solution_diagram",
    ] {
        assert!(
            !text.contains(&format!("\"{}\"", secret)),
            "body leaked {}",
            secret
        );
    }
}

#[tokio::test]
async fn exam_start_then_submit() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let start_uri = format!("/api/courses/C/exam/attempts/{}/start", id);
    let (status, _, _) = request(
        &router,
        "POST",
        &start_uri,
        &[("Content-Type", "application/json")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let submit_uri = format!("/api/courses/C/exam/attempts/{}/submit", id);
    let submit_body = r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x","confidence":"sure"}},{"n":2,"answer":{"choice":1,"text":"x","confidence":"sure"}}]}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        submit_body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["status"], "submitted");
}

#[tokio::test]
async fn exam_get_after_submit_shows_model_answer() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let submit_uri = format!("/api/courses/C/exam/attempts/{}/submit", id);
    let submit_body = r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x","confidence":"sure"}},{"n":2,"answer":{"choice":1,"text":"x","confidence":"sure"}}]}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        submit_body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let uri = format!("/api/courses/C/exam/attempts/{}", id);
    let (status, resp, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8_lossy(&resp);
    assert!(text.contains("model_answer"));
}

#[tokio::test]
async fn exam_abandon_returns_ok() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let abandon_uri = format!("/api/courses/C/exam/attempts/{}/abandon", id);
    let (status, resp, _) = request(
        &router,
        "POST",
        &abandon_uri,
        &[("Content-Type", "application/json")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["ok"], true);
}

#[tokio::test]
async fn exam_summary_after_create_is_a_reduced_dashboard() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, resp, _) = request(&router, "GET", "/api/courses/C/exam/summary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_no_exam_secrets(&resp);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["course"], "C");
    assert_eq!(v["total"], 2);
    assert_eq!(v["new"], 2);
    assert_eq!(v["due"], 0);
    assert_eq!(v["topics"].as_array().map(Vec::len), Some(2));
    assert_eq!(v["concepts"].as_array().map(Vec::len), Some(2));
    assert_eq!(v["attempts"].as_array().map(Vec::len), Some(1));
    assert_eq!(v["topics"][0]["concepts"], 1);
    assert_eq!(v["concepts"][0]["lessons"][0], "0001-a");
    assert!(v["calibration"].is_object());
    let row = &v["attempts"][0];
    assert!(row["id"].is_string());
    assert_eq!(row["items"], 2);
    assert_eq!(row["status"], "in_progress");
    assert_eq!(row["lang"], "both");
    assert_eq!(row["score"], serde_json::Value::Null);
    assert!(row.get("q").is_none());
    assert!(row.get("items").is_none_or(|v| !v.is_array()));
    assert!(row.get("answer").is_none());
    assert!(!String::from_utf8_lossy(&resp).contains("\"answer\""));
}

#[tokio::test]
async fn exam_summary_after_submit_still_hides_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let created: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let aid = created["id"].as_str().unwrap();
    let submit_uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let submit =
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        submit,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, resp, _) = request(&router, "GET", "/api/courses/C/exam/summary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_no_exam_secrets(&resp);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["attempts"][0]["status"], "submitted");
    assert_eq!(v["attempts"][0]["id"], aid);
    assert_eq!(v["attempts"][0]["items"], 2);
}

#[tokio::test]
async fn exam_summary_without_bank_has_the_full_empty_shape() {
    let (dir, _) = build_bankless_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, resp, _) = request(&router, "GET", "/api/courses/C/exam/summary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_no_exam_secrets(&resp);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["course"], "C");
    assert_eq!(v["total"], 0);
    assert_eq!(v["attempts"].as_array().map(Vec::len), Some(0));
    assert_eq!(v["topics"].as_array().map(Vec::len), Some(0));
    assert_eq!(v["concepts"].as_array().map(Vec::len), Some(0));
    assert!(v["calibration"].is_object());
}

#[tokio::test]
async fn exam_without_bank_is_bad_request() {
    let (dir, _) = build_bankless_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["code"], "BAD_REQUEST");
}

#[tokio::test]
async fn exam_invalid_json_returns_bad_request_and_empty_body_defaults() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));

    // Malformed JSON on new_attempt returns BAD_REQUEST (never UNSAFE_PATH).
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        "{not-json",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["code"], "BAD_REQUEST");

    // Empty body counts as `{}` and creates an attempt.
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        "",
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let created: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let aid = created["id"].as_str().unwrap();

    // Malformed JSON on submit_attempt returns BAD_REQUEST (never UNSAFE_PATH).
    let submit_uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, bytes, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        "{bad",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["code"], "BAD_REQUEST");
}
