mod support;

use support::{AsyncConfigEnv as ConfigEnv, *};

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
async fn guest_submit_skips_auto_grade_when_daily_ai_is_used_up() {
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
    remote.set_codes(["submitquota"]);
    remote.new_invite("guest", "alice").unwrap();
    let (_device, cookie) = remote
        .pair(
            "submitquota",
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
    let headers = [
        ("Content-Type", "application/json"),
        ("Cookie", cookie_header.as_str()),
    ];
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
    let aid = created["id"].as_str().unwrap();
    let submit_uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, bytes, _) = request(
        &router,
        "POST",
        &submit_uri,
        &headers,
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let submitted: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(submitted["status"], "submitted");

    let (status, bytes, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let jobs: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let grades: Vec<_> = jobs
        .as_array()
        .unwrap()
        .iter()
        .filter(|job| job["type"] == "exam.grade" && job["params"]["attempt"] == aid)
        .collect();
    assert!(
        grades.is_empty(),
        "capped guest must not get an auto-grade job"
    );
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

#[tokio::test]
async fn guest_exam_attempts_scans_drills_and_grading_are_isolated_from_owner() {
    use carrel_rs::api::jobs::JobExecutor as _;
    use carrel_rs::jobexec::{JobRuntime, ProviderCli, ProviderReply, ProviderRequest};
    use std::sync::Arc;

    struct GradingStub;
    impl ProviderCli for GradingStub {
        fn run(&self, _req: ProviderRequest) -> Result<ProviderReply, String> {
            Ok(ProviderReply {
                structured: Some(serde_json::json!({
                    "summary": "graded guest attempt",
                    "items": {
                        "2": {
                            "points": [{ "id": "r1", "award": 1.0, "comment": "ok" }],
                            "feedback": "good"
                        }
                    },
                    "misconceptions": [
                        { "concept": "c2", "text": "guest-only-misconception" }
                    ]
                })),
                ..ProviderReply::default()
            })
        }
    }

    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path()).await;

    let (dir, root) = build_library();
    // Add a diagram with 2 labels so post_drill can create a drill attempt.
    let diag_dir = root.join("C/study/lessons/0001-a/diagrams");
    std::fs::create_dir_all(&diag_dir).unwrap();
    std::fs::write(
        diag_dir.join("flow.fig.json"),
        r#"{"version":1,"engine":"structure","title":"Flow","labels":{"a":"Alpha","b":"Beta"},"spec":{"layout":"stack","items":[{"id":"a"},{"id":"b"}]}}"#,
    )
    .unwrap();

    let remote = Arc::new(carrel_rs::remote::RemoteState::default());
    remote
        .set_runtime(carrel_rs::remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["guestiso"]);
    remote.new_invite("guest", "alice").unwrap();
    let (_device, cookie) = remote
        .pair(
            "guestiso",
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
    let guest_json = [
        ("Content-Type", "application/json"),
        ("Cookie", cookie_header.as_str()),
    ];
    let guest_get = [("Cookie", cookie_header.as_str())];
    let state = app_state(dir.path());
    let events = Arc::new(carrel_rs::api::event_hub::EventHub::default());
    let jobs = carrel_rs::api::jobs::JobStore::default();
    let executor: Arc<dyn carrel_rs::api::jobs::JobExecutor> =
        Arc::new(carrel_rs::api::jobs::InProcessExecutor {
            store: jobs.clone(),
            events: events.clone(),
        });
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let router = carrel_rs::api::app_with_shared_parts(
        state.clone(),
        web_dir,
        events.clone(),
        jobs.clone(),
        executor,
        remote,
    );

    // 1. Guest creates attempt, uploads a scan, creates a drill, and submits.
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &guest_json,
        r#"{"count":2,"lang":"en"}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let guest_aid = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let scan_uri = format!("/api/courses/C/exam/attempts/{guest_aid}/scans");
    let boundary = "----guest-scan-boundary";
    let scan_body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files[]\"; filename=\"page1.png\"\r\n\r\nPNGDATA\r\n--{boundary}--\r\n"
    );
    let scan_ct = format!("multipart/form-data; boundary={boundary}");
    let (status, bytes, _) = request(
        &router,
        "POST",
        &scan_uri,
        &[
            ("Content-Type", scan_ct.as_str()),
            ("Cookie", cookie_header.as_str()),
        ],
        &scan_body,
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
        "/api/courses/C/lessons/0001-a/diagrams/flow/drill",
        &guest_json,
        r#"{"mode":"label_diagram"}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let drill_aid = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let submit_uri = format!("/api/courses/C/exam/attempts/{guest_aid}/submit");
    let (status, bytes, _) = request(
        &router,
        "POST",
        &submit_uri,
        &guest_json,
        r#"{"items":[{"n":1,"answer":{"choice":1}},{"n":2,"answer":{"text":"answer"}}]}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );

    // All guest files live under <config>/guests/alice/C/exam, ZERO under owner's library.
    let guest_exam_dir = config.path().join("guests/alice/C/exam");
    assert!(
        guest_exam_dir
            .join(format!("attempts/{guest_aid}.json"))
            .is_file()
    );
    assert!(
        guest_exam_dir
            .join(format!("attempts/{drill_aid}.json"))
            .is_file()
    );
    assert!(
        guest_exam_dir
            .join(format!("scans/{guest_aid}/page1.png"))
            .is_file()
    );
    let owner_exam_dir = root.join("C/study/exam");
    assert!(!owner_exam_dir.join("attempts").exists());
    assert!(!owner_exam_dir.join("scans").exists());
    assert!(!owner_exam_dir.join("progress.json").exists());

    // 2. Owner creates an attempt; guest cannot see or touch it.
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        r#"{"count":2,"lang":"en"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let owner_aid = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let owner_attempt_path = owner_exam_dir.join(format!("attempts/{owner_aid}.json"));
    let owner_before = std::fs::read(&owner_attempt_path).unwrap();

    let (status, bytes, _) = request(
        &router,
        "GET",
        "/api/courses/C/exam/summary",
        &guest_get,
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let summary: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let guest_attempt_ids: Vec<&str> = summary["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["id"].as_str())
        .collect();
    assert!(!guest_attempt_ids.contains(&owner_aid.as_str()));
    assert!(guest_attempt_ids.contains(&guest_aid.as_str()));

    for (method, path, body) in [
        (
            "GET",
            format!("/api/courses/C/exam/attempts/{owner_aid}"),
            "",
        ),
        (
            "PUT",
            format!("/api/courses/C/exam/attempts/{owner_aid}"),
            r#"{"items":[]}"#,
        ),
        (
            "POST",
            format!("/api/courses/C/exam/attempts/{owner_aid}/submit"),
            r#"{"items":[]}"#,
        ),
        (
            "POST",
            format!("/api/courses/C/exam/attempts/{owner_aid}/abandon"),
            "",
        ),
    ] {
        let hdrs: &[(&str, &str)] = if method == "GET" {
            &guest_get
        } else {
            &guest_json
        };
        let (status, _, _) = request(&router, method, &path, hdrs, body).await;
        assert_eq!(
            status,
            axum::http::StatusCode::NOT_FOUND,
            "{method} {path} must not access owner attempt"
        );
    }
    assert_eq!(std::fs::read(&owner_attempt_path).unwrap(), owner_before);

    // 3. Guest submit already auto-scored MCQ item 1; POST /grade enqueues the
    //    provider job for rubric item 2, then JobRuntime grades rubric item 2
    //    under <config>/guests/alice/C/exam/ and never mutates owner's bank.json
    //    with guest misconceptions.
    let grade_uri = format!("/api/courses/C/exam/attempts/{guest_aid}/grade");
    let (status, bytes, _) = request(&router, "POST", &grade_uri, &guest_json, "").await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let queued_grade: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(queued_grade["type"], "exam.grade");
    assert_eq!(queued_grade["status"], "queued");
    let bank_before = std::fs::read_to_string(owner_exam_dir.join("bank.json")).unwrap();
    let runtime = JobRuntime::new(state, jobs.clone(), events, Arc::new(GradingStub));
    let mut params = serde_json::Map::new();
    params.insert(
        "attempt".into(),
        serde_json::Value::String(guest_aid.clone()),
    );
    params.insert("learner".into(), serde_json::Value::String("alice".into()));
    let job = carrel_rs::api::jobs::Job::new("exam.grade", "C", "Grading guest", params);
    let done = runtime.enqueue(job);
    assert_eq!(done.status, "done", "error: {:?}", done.error);
    assert!(guest_exam_dir.join("progress.json").is_file());
    assert!(!owner_exam_dir.join("progress.json").exists());
    assert_eq!(
        std::fs::read_to_string(owner_exam_dir.join("bank.json")).unwrap(),
        bank_before,
        "guest grading must never mutate owner bank.json"
    );

    // 4. Guest lesson detail reflects guest exam progress while owner stays clean.
    let (status, bytes, _) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/0001-a",
        &guest_get,
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let guest_lesson: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(
        guest_lesson["concepts"][0].get("box").is_some(),
        "guest lesson detail must see guest exam progress: {guest_lesson}"
    );

    let (status, bytes, _) =
        request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let owner_lesson: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(
        owner_lesson["concepts"][0].get("box").is_none(),
        "owner lesson detail must stay unaffected by guest progress: {owner_lesson}"
    );
}
