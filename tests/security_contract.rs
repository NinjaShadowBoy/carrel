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

#[tokio::test]
async fn file_blocks_study_paths_while_preserving_course_source_files() {
    let (dir, root) = build_library();
    std::fs::create_dir_all(root.join("C/study/records")).unwrap();
    std::fs::write(root.join("C/study/records/r1.md"), "owner record").unwrap();
    std::fs::write(
        root.join("C/study/lessons/0001-a/progress.json"),
        r#"{"status":"reading"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("C/study/lessons/0001-a/threads.json"),
        r#"{"threads":[]}"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join("C/study/lessons/0001-a/diagrams")).unwrap();
    std::fs::write(
        root.join("C/study/lessons/0001-a/diagrams/flow.svg"),
        "<svg/>",
    )
    .unwrap();
    // Legitimate source file inside a nested directory named `study` is still served.
    std::fs::create_dir_all(root.join("C/docs/study")).unwrap();
    std::fs::write(root.join("C/docs/study/ref.pdf"), "%PDF-nested").unwrap();

    let router = router(app_state(dir.path()));
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        r#"{"count":2}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let aid = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    for blocked in [
        "study/exam/bank.json".to_owned(),
        format!("study/exam/attempts/{aid}.json"),
        "./study/exam/bank.json".to_owned(),
        "STUDY/exam/bank.json".to_owned(),
        "study/lessons/0001-a/progress.json".to_owned(),
        "study/records/r1.md".to_owned(),
    ] {
        let uri = format!("/api/courses/C/file?path={blocked}");
        let (status, body, _) = request(&router, "GET", &uri, &[], "").await;
        assert_eq!(
            status,
            axum::http::StatusCode::BAD_REQUEST,
            "path {blocked} must be blocked"
        );
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("model_answer"), "leaked bank in {blocked}");
        assert!(!text.contains("rubric"), "leaked rubric in {blocked}");
        assert!(!text.contains("\"key\""), "leaked key in {blocked}");
    }

    // Course source files outside top-level study/ still work inline.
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

    let (status, body, _) = request(
        &router,
        "GET",
        "/api/courses/C/file?path=docs/study/ref.pdf",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"%PDF-nested");

    // Lesson asset route blocks progress.json and threads.json but serves diagrams/.
    for blocked in ["progress.json", "threads.json", "./PROGRESS.JSON"] {
        let uri = format!("/api/courses/C/lessons/0001-a/asset?path={blocked}");
        let (status, _, _) = request(&router, "GET", &uri, &[], "").await;
        assert_eq!(
            status,
            axum::http::StatusCode::BAD_REQUEST,
            "lesson asset {blocked} must be blocked"
        );
    }
    let (status, body, _) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/0001-a/asset?path=diagrams/flow.svg",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"<svg/>");
}

#[tokio::test]
async fn origin_null_and_cross_site_are_403_on_get_and_multipart_uploads() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(&router, "GET", "/api/app", &[("Origin", "null")], "").await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(body, b"forbidden origin");

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/import?target=new&name=Evil",
        &[
            ("Origin", "null"),
            ("Content-Type", "multipart/form-data; boundary=b"),
        ],
        "--b--\r\n",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(body, b"forbidden origin");

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts/att-1/scans",
        &[
            ("Origin", "null"),
            ("Content-Type", "multipart/form-data; boundary=b"),
        ],
        "--b--\r\n",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(body, b"forbidden origin");

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/import",
        &[
            ("Sec-Fetch-Site", "cross-site"),
            ("Content-Type", "multipart/form-data; boundary=b"),
        ],
        "--b--\r\n",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(body, b"forbidden origin");
}

#[tokio::test]
async fn bare_and_bracketed_ipv6_loopback_hosts_are_allowed_and_unclosed_rejected() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));

    let (status, _, _) = request(&router, "GET", "/api/app", &[("Host", "::1")], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);

    let (status, _, _) = request(
        &router,
        "GET",
        "/api/app",
        &[("Host", "[::1]:4517"), ("Origin", "http://[::1]:4517")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);

    let (status, _, _) = request(&router, "GET", "/api/app", &[("Host", "[::1")], "").await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
}
