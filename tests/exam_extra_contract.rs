mod support;

use support::{AsyncConfigEnv as ConfigEnv, *};

use axum::extract::Extension;
use carrel_rs::api::upload::{PartData, ScriptedSpill, TempUploadSpill, UploadSpill};
use serde_json::json;
use std::sync::Arc;

const JSON: (&str, &str) = ("Content-Type", "application/json");
const SCAN_BOUNDARY: &str = "----carrel-scan-boundary";
const SCAN_CT: (&str, &str) = (
    "Content-Type",
    "multipart/form-data; boundary=----carrel-scan-boundary",
);

async fn post_json(
    router: &axum::Router,
    uri: &str,
    body: &str,
) -> (axum::http::StatusCode, serde_json::Value) {
    let (status, bytes, _) = request(router, "POST", uri, &[JSON], body).await;
    let value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, value)
}

async fn get_json(router: &axum::Router, uri: &str) -> (axum::http::StatusCode, serde_json::Value) {
    let (status, bytes, _) = request(router, "GET", uri, &[], "").await;
    let value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, value)
}

async fn grade_jobs_for(router: &axum::Router, aid: &str) -> Vec<serde_json::Value> {
    let (status, jobs) = get_json(router, "/api/jobs").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    jobs.as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|job| job["type"] == "exam.grade" && job["params"]["attempt"] == aid)
        .collect()
}

/// Build a multipart body by hand; `(field, filename, contents)`.
fn multipart(parts: &[(&str, Option<&str>, &str)]) -> String {
    let mut body = String::new();
    for (field, filename, contents) in parts {
        body.push_str(&format!("--{SCAN_BOUNDARY}\r\n"));
        match filename {
            Some(name) => body.push_str(&format!(
                "Content-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )),
            None => body.push_str(&format!(
                "Content-Disposition: form-data; name=\"{field}\"\r\n\r\n"
            )),
        }
        body.push_str(contents);
        body.push_str("\r\n");
    }
    body.push_str(&format!("--{SCAN_BOUNDARY}--\r\n"));
    body
}

async fn create_attempt(router: &axum::Router) -> String {
    let (status, value) = post_json(
        router,
        "/api/courses/C/exam/attempts",
        r#"{"count":2,"lang":"both"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    value["id"].as_str().expect("attempt id").to_owned()
}

async fn submit_attempt(router: &axum::Router, aid: &str, answers: &str) {
    let uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, _) = post_json(router, &uri, answers).await;
    assert_eq!(status, axum::http::StatusCode::OK);
}

#[tokio::test]
async fn exam_asset_serves_svg_and_jails_path() {
    let (dir, root) = build_library();
    let exam = root.join("C").join("study").join("exam");
    std::fs::create_dir_all(exam.join("diagrams")).unwrap();
    std::fs::write(exam.join("diagrams").join("arch.svg"), "<svg></svg>").unwrap();
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        exam.join("attempts").join("att-1.json"),
        r#"{"key":"secret","rubric":[{"pts":20}],"model_answer":"M"}"#,
    )
    .unwrap();
    let state = app_state(dir.path());
    let router = router(state);

    let (status, body, headers) = request(
        &router,
        "GET",
        "/api/courses/C/exam/asset?path=diagrams/arch.svg",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"<svg></svg>");
    assert_eq!(
        headers.get(axum::http::header::CONTENT_TYPE).unwrap(),
        "image/svg+xml"
    );

    for path in [
        "../course.json",
        "attempts/att-1.json",
        "bank.json",
        "diagrams/../bank.json",
    ] {
        let uri = format!("/api/courses/C/exam/asset?path={path}");
        let (status, body, _) = request(&router, "GET", &uri, &[], "").await;
        assert_eq!(
            status,
            axum::http::StatusCode::BAD_REQUEST,
            "path {path} was not rejected: {}",
            String::from_utf8_lossy(&body)
        );
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("secret"), "path {path} leaked an attempt");
    }

    let (status, _, _) = request(
        &router,
        "GET",
        "/api/courses/C/exam/asset?path=diagrams/missing.svg",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn exam_contest_records_note_and_rejects_bad_items() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;

    let (status, _) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/contest"),
        r#"{"n":1,"note":"too early"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);

    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#,
    )
    .await;

    let (status, value) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/contest"),
        r#"{"n":1,"note":"I was right"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(value["status"], "submitted");
    assert_eq!(value["items"][0]["contest"]["note"], "I was right");
    assert!(value["items"][0]["contest"]["at"].is_string());
    let jobs = grade_jobs_for(&router, &aid).await;
    assert_eq!(jobs.len(), 1, "contest must enqueue a grade job");

    let (status, _) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/contest"),
        r#"{"n":99,"note":"missing"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn exam_grade_preserves_closed_credit_when_rubric_needs_provider() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;

    let grade_uri = format!("/api/courses/C/exam/attempts/{aid}/grade");
    let (status, body) = post_json(&router, &grade_uri, "").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "attempt not submitted yet");
    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(attempt["status"], "in_progress");

    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#,
    )
    .await;

    let (status, body) = post_json(&router, &grade_uri, "").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"],
        "item(s) [2] need AI grading: rubric points require a provider"
    );
    assert_eq!(
        grade_jobs_for(&router, &aid).await.len(),
        1,
        "job was not reused"
    );

    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(attempt["status"], "submitted");
    assert_eq!(attempt["score"]["pts"], 1.0);
    assert_eq!(attempt["score"]["max"], 3.0);
    assert_eq!(attempt["score"]["pending_items"], 1);
    assert_eq!(attempt["items"][0]["auto"]["pts"], 1.0);
    assert!(attempt["items"][1]["grading"].is_null());
}

#[tokio::test]
async fn exam_grade_reports_missing_ai_key() {
    let (dir, root) = build_library();
    let bank = root.join("C").join("study").join("exam").join("bank.json");
    std::fs::write(
        bank,
        r#"{"course":"C","version":1,"topics":[],"concepts":[{"id":"c9","topic":"m1","title":"C9","sources":[],"variants":[{"id":"c9.a","format":"open","prompt":"P","rubric":[{"id":"r1","pts":2,"point":"x"}]}]}]}"#,
    )
    .unwrap();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"text":"free text"}}]}"#,
    )
    .await;
    let (status, body) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "BAD_REQUEST");
    assert!(body.get("items").is_none() && body.get("attempt").is_none());
    assert_eq!(
        body["error"].as_str(),
        Some("item(s) [1] need AI grading: rubric points require a provider")
    );

    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(attempt["status"], "submitted");
    assert!(attempt["score"].is_null());
    assert!(attempt["items"][0]["grading"].is_null());
    let jobs = grade_jobs_for(&router, &aid).await;
    assert_eq!(jobs.len(), 1, "the retry job must remain");
    assert_eq!(jobs[0]["status"], "queued");
    assert!(jobs[0].get("result").is_none());
}

#[tokio::test]
async fn exam_export_import_roundtrip() {
    let (dir, root) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":1}},{"n":2,"answer":{"text":"M"}}]}"#,
    )
    .await;

    let (status, exported) = get_json(&router, "/api/courses/C/exam/export").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(exported["course"], "C");
    assert!(exported["exported"].is_string());
    assert_eq!(exported["attempts"].as_array().map(Vec::len), Some(1));

    let package = serde_json::to_string(&exported).unwrap();
    let (status, result) = post_json(&router, "/api/courses/C/exam/import", &package).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result["added"], 0);

    let path = root
        .join("C")
        .join("study")
        .join("exam")
        .join("attempts")
        .join(format!("{aid}.json"));
    std::fs::remove_file(path).unwrap();
    let (status, result) = post_json(&router, "/api/courses/C/exam/import", &package).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result["added"], 1);
    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(attempt["status"], "submitted");

    let bad = r#"{"course":"C","attempts":[{"id":"../escape","status":"submitted","items":[]}]}"#;
    let (status, _) = post_json(&router, "/api/courses/C/exam/import", bad).await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn exam_import_recomputes_progress() {
    let (dir, root) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#,
    )
    .await;
    let grade_uri = format!("/api/courses/C/exam/attempts/{aid}/grade");
    let (status, _) = post_json(&router, &grade_uri, "").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);

    let (status, exported) = get_json(&router, "/api/courses/C/exam/export").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let path = root
        .join("C")
        .join("study")
        .join("exam")
        .join("attempts")
        .join(format!("{aid}.json"));
    std::fs::remove_file(&path).unwrap();

    let (status, result) =
        post_json(&router, "/api/courses/C/exam/import", &exported.to_string()).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(result["added"], 1);

    let bytes = std::fs::read(
        root.join("C")
            .join("study")
            .join("exam")
            .join("progress.json"),
    )
    .expect("import must recompute progress.json");
    let progress: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(progress["course"], "C");
    assert!(progress["updated"].is_string());
    // c1 is a pure closed item and counts once. c2 still needs provider
    // rubric grading, so Go's ItemDone skips it during Recompute.
    assert_eq!(progress["concepts"]["c1"]["seen"], 1);
    assert_eq!(
        progress["concepts"]["c1"]["history"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    assert!(progress["concepts"]["c2"].is_null());
}

#[tokio::test]
async fn rubric_grading_stays_provider_only() {
    let (dir, root) = build_library();
    std::fs::write(
        root.join("C").join("study").join("exam").join("bank.json"),
        r#"{"course":"C","version":1,"topics":[],"concepts":[{"id":"c9","topic":"m1","title":"C9","sources":[],"variants":[{"id":"c9.trace","format":"code_trace","code":"x = 1","key":"x = 1","choice_points":2,"rubric":[{"id":"r1","pts":2,"point":"x"}],"model_answer":"SECRET"}]}]}"#,
    )
    .unwrap();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":"x = 1","text":"SECRET"}}]}"#,
    )
    .await;

    let (status, body) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "BAD_REQUEST");
    assert!(body.get("items").is_none() && body.get("attempt").is_none());
    assert_eq!(
        body["error"].as_str(),
        Some("item(s) [1] need AI grading: rubric points require a provider")
    );
    assert!(!String::from_utf8_lossy(&serde_json::to_vec(&body).unwrap()).contains("SECRET"));

    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(attempt["status"], "submitted");
    assert_eq!(attempt["score"]["pts"], 2.0);
    assert_eq!(attempt["score"]["pending_items"], 1);
    assert_eq!(attempt["items"][0]["auto"]["pts"], 2.0);
    assert!(attempt["items"][0]["grading"].is_null());
    let jobs = grade_jobs_for(&router, &aid).await;
    assert_eq!(jobs.len(), 1, "the retry job must remain");
    assert_eq!(jobs[0]["status"], "queued");
}

#[tokio::test]
async fn exam_extra_rejects_unsafe_ids() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);

    let (status, _) = get_json(&router, "/api/courses/%2e%2e/exam/export").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);

    let (status, _) = post_json(
        &router,
        "/api/courses/%2e%2e/exam/import",
        r#"{"course":"C","attempts":[]}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);

    let (status, _) = get_json(&router, "/api/courses/C/exam/asset?path=C%3A%2Fsecret").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn exam_scans_upload_persists_bytes_at_go_path() {
    let (dir, root) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    let body = multipart(&[
        ("files[]", Some("page-1.png"), "PNG-BYTES"),
        ("files", Some("note.txt"), "NOTE-BYTES"),
    ]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value, json!({"files": ["page-1.png", "note.txt"]}));

    let scans = root
        .join("C")
        .join("study")
        .join("exam")
        .join("scans")
        .join(&aid);
    assert_eq!(
        std::fs::read(scans.join("page-1.png")).unwrap(),
        b"PNG-BYTES"
    );
    assert_eq!(
        std::fs::read(scans.join("note.txt")).unwrap(),
        b"NOTE-BYTES"
    );
}

#[tokio::test]
async fn exam_scans_rejects_non_multipart_content_type() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");

    for headers in [&[JSON][..], &[][..]] {
        let (status, bytes, _) = request(&router, "POST", &uri, headers, "{}").await;
        assert_eq!(status, axum::http::StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert!(String::from_utf8_lossy(&bytes).contains("error"));
    }
}

#[tokio::test]
async fn exam_scans_rejects_unknown_course_and_attempt() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let empty = multipart(&[]);

    for uri in [
        "/api/courses/UNKNOWN/exam/attempts/att-1/scans".to_owned(),
        "/api/courses/C/exam/attempts/att-does-not-exist/scans".to_owned(),
    ] {
        let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &empty).await;
        assert_eq!(
            status,
            axum::http::StatusCode::NOT_FOUND,
            "{uri}: {}",
            String::from_utf8_lossy(&bytes)
        );
        assert!(String::from_utf8_lossy(&bytes).contains("error"));
    }
}

#[tokio::test]
async fn exam_scans_rejects_traversal_filenames() {
    let (dir, root) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");

    for name in ["../escape.png", "..\\escape.png", "C:/secret.png"] {
        let body = multipart(&[("files[]", Some(name), "BAD")]);
        let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
        assert_eq!(
            status,
            axum::http::StatusCode::BAD_REQUEST,
            "{name}: {}",
            String::from_utf8_lossy(&bytes)
        );
        assert!(
            !root.join("C").join("escape.png").exists(),
            "{name} escaped"
        );
    }
    assert!(
        !root
            .join("C")
            .join("study")
            .join("exam")
            .join("scans")
            .join(&aid)
            .join("escape.png")
            .exists()
    );
}

#[tokio::test]
async fn exam_scans_response_exposes_no_exam_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    let body = multipart(&[
        ("key", None, "1"),
        ("rubric", None, "[{\"pts\":20}]"),
        ("model_answer", None, "SECRET-ANSWER"),
        ("explanation", None, "SECRET-EXPLANATION"),
        ("solution_diagram", None, "SECRET-DIAGRAM"),
        ("files[]", Some("safe.png"), "OK"),
    ]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(text.trim(), r#"{"files":["safe.png"]}"#);
    for secret in [
        "key",
        "rubric",
        "model_answer",
        "explanation",
        "solution_diagram",
        "SECRET-ANSWER",
        "SECRET-EXPLANATION",
        "SECRET-DIAGRAM",
    ] {
        assert!(!text.contains(secret), "response leaked {secret}");
    }
}

#[tokio::test]
async fn guest_grade_and_contest_respect_the_daily_ai_cap() {
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("config.json"),
        r#"{"settings":{"guest_daily_ai":1}}"#,
    )
    .unwrap();
    let _config_env = ConfigEnv::set(config.path()).await;

    let (dir, _) = build_library();
    let remote = std::sync::Arc::new(carrel_rs::remote::RemoteState::default());
    remote
        .set_runtime(carrel_rs::remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["gradequota"]);
    remote.new_invite("guest", "alice").unwrap();
    let (_device, cookie) = remote
        .pair(
            "gradequota",
            "Phone",
            "test-agent",
            "127.0.0.1",
            Some("guest"),
        )
        .unwrap();
    let cookie_header = format!(
        "{}={}",
        carrel_rs::api::remote_routes::DEVICE_COOKIE,
        cookie
    );
    let headers = [JSON, ("Cookie", cookie_header.as_str())];
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let router = carrel_rs::api::app_with_shared(
        app_state(dir.path()),
        web_dir,
        std::sync::Arc::new(carrel_rs::api::event_hub::EventHub::default()),
        remote,
    );

    // One job for alice today already spends the whole cap.
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/jobs",
        &headers,
        r#"{"type":"lesson.create","course":"C","params":{"learner":"alice"}}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );

    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &headers,
        r#"{"count":2,"lang":"both"}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let created: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let aid = created["id"].as_str().unwrap().to_owned();
    let answers =
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#;
    let submit_uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, bytes, _) = request(&router, "POST", &submit_uri, &headers, answers).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert!(
        grade_jobs_for(&router, &aid).await.is_empty(),
        "auto-grade must be skipped for a capped guest"
    );

    let grade_uri = format!("/api/courses/C/exam/attempts/{aid}/grade");
    let (status, bytes, _) = request(&router, "POST", &grade_uri, &headers, "").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(
        json_error(&bytes).as_deref(),
        Some("today's AI questions for guests are used up; they come back tomorrow")
    );
    assert!(grade_jobs_for(&router, &aid).await.is_empty());

    let contest_uri = format!("/api/courses/C/exam/attempts/{aid}/contest");
    let (status, bytes, _) = request(
        &router,
        "POST",
        &contest_uri,
        &headers,
        r#"{"n":1,"note":"I was right"}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let attempt: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(attempt["status"], "submitted");
    assert_eq!(attempt["items"][0]["contest"]["note"], "I was right");
    assert!(
        grade_jobs_for(&router, &aid).await.is_empty(),
        "a capped guest's contest must not enqueue a grade job"
    );
}

fn json_error(bytes: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    value["error"].as_str().map(str::to_owned)
}

#[tokio::test]
async fn exam_scan_over_32mib_is_accepted() {
    let (dir, root) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    // The scan route's 200 MiB limit overrides the API-wide 32 MiB default.
    let big = "x".repeat(33 * 1024 * 1024);
    let body = multipart(&[("files[]", Some("big.png"), &big)]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let path = root
        .join("C")
        .join("study")
        .join("exam")
        .join("scans")
        .join(&aid)
        .join("big.png");
    assert_eq!(
        std::fs::metadata(path).unwrap().len(),
        (33 * 1024 * 1024) as u64
    );
}

#[tokio::test]
async fn exam_scans_duplicate_names_get_go_number_suffixes() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    let body = multipart(&[
        ("files[]", Some("dup.png"), "ONE"),
        ("files", Some("dup.png"), "TWO"),
        ("files[]", Some("dup.png"), "THREE"),
    ]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        json!({"files": ["dup.png", "dup-2.png", "dup-3.png"]})
    );

    let scans = root
        .join("C")
        .join("study")
        .join("exam")
        .join("scans")
        .join(&aid);
    // Go groups `files[]` first: ONE, THREE, then the plain `files` part TWO.
    assert_eq!(std::fs::read(scans.join("dup.png")).unwrap(), b"ONE");
    assert_eq!(std::fs::read(scans.join("dup-2.png")).unwrap(), b"THREE");
    assert_eq!(std::fs::read(scans.join("dup-3.png")).unwrap(), b"TWO");
}

#[tokio::test]
async fn exam_scans_group_bracketed_fields_before_plain_fields() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    // Plain parts arrive first on the wire; Go still saves files[] first and
    // numbers the scan-N fallback over that grouped order.
    let body = multipart(&[
        ("files", Some("plain.png"), "PLAIN"),
        ("files[]", Some("bracket.png"), "BRACKET"),
        ("files", Some(""), "NO-NAME"),
    ]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        json!({"files": ["bracket.png", "plain.png", "scan-3"]})
    );

    let scans = root.join("C/study/exam/scans").join(&aid);
    assert_eq!(
        std::fs::read(scans.join("bracket.png")).unwrap(),
        b"BRACKET"
    );
    assert_eq!(std::fs::read(scans.join("plain.png")).unwrap(), b"PLAIN");
    assert_eq!(std::fs::read(scans.join("scan-3")).unwrap(), b"NO-NAME");
}

#[tokio::test]
async fn exam_scans_accept_files_field_without_brackets() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    let body = multipart(&[("files", Some("plain.txt"), "PLAIN")]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        json!({"files": ["plain.txt"]})
    );
    let path = root
        .join("C")
        .join("study")
        .join("exam")
        .join("scans")
        .join(&aid)
        .join("plain.txt");
    assert_eq!(std::fs::read(path).unwrap(), b"PLAIN");
}

#[tokio::test]
async fn exam_scans_use_the_32mib_spill_threshold() {
    let (dir, _) = build_library();
    let scripted = Arc::new(ScriptedSpill::default());
    let spill: Arc<dyn UploadSpill> = scripted.clone();
    let router = router(app_state(dir.path())).layer(Extension(spill));
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");

    // 1 MiB would spill on the package route but must stay in memory here.
    let mid = "x".repeat((1 << 20) + 1);
    let body = multipart(&[
        ("files[]", Some("mid.png"), &mid),
        ("files", Some("small.png"), "TINY"),
    ]);
    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );

    let parts = scripted.recorded();
    let fields: Vec<&str> = parts.iter().map(|part| part.field.as_str()).collect();
    assert_eq!(fields, ["files[]", "files"]);
    for part in &parts {
        assert!(!part.spilled, "{} spilled below 32 MiB", part.field);
    }
    assert_eq!(parts[0].bytes.len(), mid.len());
}

#[tokio::test]
async fn exam_scan_parts_share_one_spill_budget() {
    let (dir, _) = build_library();
    let scripted = Arc::new(ScriptedSpill::default());
    let spill: Arc<dyn UploadSpill> = scripted.clone();
    let router = router(app_state(dir.path())).layer(Extension(spill));
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");
    // Each part is below Go's 32 MiB file budget, but together they exceed it.
    let first = "x".repeat(17 << 20);
    let second = "y".repeat(17 << 20);
    let body = multipart(&[
        ("files[]", Some("a.png"), &first),
        ("files[]", Some("b.png"), &second),
    ]);

    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let parts = scripted.recorded();
    assert_eq!(parts.len(), 2);
    assert!(!parts[0].spilled, "the first part fits the budget");
    assert!(
        parts[1].spilled,
        "the second part must spill after the budget is used"
    );
}

#[test]
fn exam_scan_spill_files_are_cleaned_up_with_their_owner() {
    let dir = tempfile::tempdir().unwrap();
    let spill = TempUploadSpill::new(dir.path());
    let mut part = spill.begin("scan", 0);
    part.push(b"x").unwrap();
    let spilled = match part.finish().unwrap() {
        PartData::Disk(part) => part,
        PartData::Memory(_) => panic!("a zero threshold must spill"),
    };
    assert!(spilled.path.exists());
    drop(part);
    drop(spill);
    assert!(!spilled.path.exists(), "spill file leaked after drop");
}

#[tokio::test]
async fn exam_scan_over_32mib_spills_streams_and_cleans_up_on_drop() {
    let (dir, root) = build_library();
    let spill_dir = tempfile::tempdir().unwrap();
    let spill = Arc::new(TempUploadSpill::new(spill_dir.path()));
    let injected: Arc<dyn UploadSpill> = spill.clone();
    let router = router(app_state(dir.path())).layer(Extension(injected));
    let aid = create_attempt(&router).await;
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");

    let big = "S".repeat(33 * 1024 * 1024);
    let body = multipart(&[("files[]", Some("streamed.png"), &big)]);
    let (status, bytes, _) = request(&router, "POST", &uri, &[SCAN_CT], &body).await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        std::fs::read_dir(spill_dir.path()).unwrap().count(),
        1,
        "scan over 32 MiB must spill to a temp file"
    );
    let saved_path = root
        .join("C")
        .join("study")
        .join("exam")
        .join("scans")
        .join(&aid)
        .join("streamed.png");
    let saved = std::fs::read(&saved_path).unwrap();
    assert_eq!(saved.len(), big.len());
    assert!(saved.iter().all(|&b| b == b'S'));

    drop(router);
    drop(spill);
    assert_eq!(
        std::fs::read_dir(spill_dir.path()).unwrap().count(),
        0,
        "spilled scan temp file must be removed on drop"
    );
}
