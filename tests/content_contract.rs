use carrel_rs::{api, app};
mod support;

use sha2::{Digest, Sha256};
use support::*;

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

fn write(root: &std::path::Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, body).unwrap();
}

fn json(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[tokio::test]
async fn course_content_read_shapes() {
    let (dir, root) = build_library();
    write(&root, "carrel.json", r#"{"restricted_folders":["R"]}"#);
    write(&root, "C/top.md", "top");
    write(&root, "C/study/secret.md", "not listed");
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"rules":[{"path":"notes.pdf","role":"notes","by":"learner"}],
            "files":{"notes.pdf":{"size":4,"mtime":"t","first_seen":"t","planned":true}},"scanned":"t"}"#,
    );
    write(&root, "C/study/digest/notes.pdf.md", "# digest");
    let pdf_hash = sha256_hex(b"%PDF");
    write(
        &root,
        "C/study/digest/index.json",
        &format!(r#"{{"files":{{"notes.pdf":{{"sha256":"{pdf_hash}","size":4,"pages":1}}}}}}"#),
    );
    write(
        &root,
        "C/study/glossary.json",
        r#"{"terms":[{"term":"x"}]}"#,
    );
    write(&root, "C/study/resources.md", "# R");
    write(
        &root,
        "C/study/records/0002-b.md",
        "Date: 2026-11-20\n# B\nText",
    );
    write(&root, "C/study/records/0001-a.md", "# A\nText");
    write(&root, "C/study/reference/sheet.fr.md", "# Feuille");
    write(&root, "C/study/reference/sheet.en.md", "# Sheet");
    write(
        &root,
        "R/study/course.json",
        r#"{"title":"R","languages":["en"],"created":"2026-11-14"}"#,
    );

    let state = app_state(dir.path());
    let router = router(state);

    let (status, body, _) = request(&router, "GET", "/api/courses/C/materials", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v = json(&body);
    assert_eq!(v["path"], "");
    let entries = v["entries"].as_array().unwrap();
    let names: Vec<&str> = entries
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"notes.pdf") && names.contains(&"top.md"));
    assert!(!names.contains(&"study"), "C/study/ must be skipped");
    let notes = entries.iter().find(|e| e["name"] == "notes.pdf").unwrap();
    assert_eq!(notes["dir"], false);
    assert_eq!(notes["ext"], "pdf");
    assert_eq!(notes["size"], 4);

    let (status, _, _) =
        request(&router, "GET", "/api/courses/C/materials?path=../", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    let (status, _, _) = request(
        &router,
        "GET",
        "/api/courses/C/materials?path=notes.pdf",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);

    let (status, body, _) = request(&router, "GET", "/api/courses/C/digests", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let digests = json(&body);
    let digests = digests.as_array().unwrap();
    assert_eq!(digests.len(), 1);
    assert_eq!(digests[0]["path"], "notes.pdf");
    assert_eq!(digests[0]["state"], "ready");
    assert_eq!(digests[0]["pages"], 1);
    assert_eq!(digests[0]["size"], 4);
    assert_eq!(digests[0]["digest"], "digest/notes.pdf.md");

    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let files = json(&body);
    assert_eq!(files["files"].as_array().unwrap().len(), 1);
    assert_eq!(files["files"][0]["role"], "notes");
    assert_eq!(files["files"][0]["by"], "learner");
    assert_eq!(files["files"][0]["digest"], "ready");
    assert_eq!(files["unplanned"].as_array().unwrap().len(), 0);
    assert_eq!(files["pending"], 0);
    assert_eq!(files["restricted"], false);
    assert_eq!(files["scanned"], "t");

    let (status, body, _) = request(&router, "GET", "/api/courses/C/glossary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["terms"].as_array().unwrap().len(), 1);

    let (status, body, _) = request(&router, "GET", "/api/courses/C/resources", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["markdown"], "# R");

    let (status, body, _) = request(&router, "GET", "/api/courses/C/records", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let records = json(&body);
    let records = records.as_array().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["id"], "0002-b");
    assert_eq!(records[0]["title"], "B");
    assert_eq!(records[0]["date"], "2026-11-20");

    let (status, body, _) = request(&router, "GET", "/api/courses/C/reference", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let refs = json(&body);
    let refs = refs.as_array().unwrap();
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0]["slug"], "sheet");
    assert_eq!(refs[0]["title"], "Sheet");
    assert_eq!(refs[0]["langs"].as_array().unwrap().len(), 2);

    let (status, body, _) = request(
        &router,
        "GET",
        "/api/courses/C/reference/sheet?lang=en",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let sheet = json(&body);
    assert_eq!(sheet["slug"], "sheet");
    assert_eq!(sheet["lang"], "en");
    assert_eq!(sheet["markdown"], "# Sheet");

    let (status, _, _) = request(&router, "GET", "/api/courses/C/reference/..%2Fx", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    let (status, _, _) = request(&router, "GET", "/api/courses/C/reference/nope", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    let (status, _, _) = request(&router, "GET", "/api/courses/nope/materials", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);

    let (status, body, _) = request(&router, "GET", "/api/courses/R/digests", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body).as_array().unwrap().len(), 0);
    let (status, body, _) = request(&router, "GET", "/api/courses/R/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["restricted"], true);
}

async fn digest_state(router: &axum::Router, expected: &str) {
    let (status, body, _) = request(router, "GET", "/api/courses/C/digests", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)[0]["state"], expected);
}

#[tokio::test]
async fn digest_ready_requires_hash_and_file() {
    let (dir, root) = build_library();
    let hash = sha256_hex(b"%PDF");
    let index = |sha: &str, size: i64| {
        format!(r#"{{"files":{{"notes.pdf":{{"sha256":"{sha}","size":{size},"pages":1}}}}}}"#)
    };
    write(&root, "C/study/digest/notes.pdf.md", "# digest");
    write(&root, "C/study/digest/index.json", &index(&hash, 4));
    let router = router(app_state(dir.path()));

    digest_state(&router, "ready").await;

    write(&root, "C/study/digest/index.json", &index("deadbeef", 4));
    digest_state(&router, "stale").await;

    write(&root, "C/study/digest/index.json", &index(&hash, 3));
    digest_state(&router, "stale").await;

    write(&root, "C/study/digest/index.json", &index(&hash, 4));
    std::fs::remove_file(root.join("C/study/digest/notes.pdf.md")).unwrap();
    digest_state(&router, "stale").await;
}

#[tokio::test]
async fn lesson_asset_is_jailed() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/flow.svg",
        "<svg><title>flow</title></svg>",
    );
    let router = router(app_state(dir.path()));

    let (status, body, headers) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/0001-a/asset?path=diagrams/flow.svg",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).contains("<title>flow</title>"));
    assert_eq!(
        headers.get(axum::http::header::CONTENT_TYPE).unwrap(),
        "image/svg+xml"
    );

    let (status, _, _) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/0001-a/asset?path=../../course.json",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    let (status, _, _) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/missing/asset?path=diagrams/flow.svg",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn diagram_variants_lifecycle() {
    let (dir, root) = build_library();
    let manifest = "C/study/lessons/0001-a/diagrams/flow.variants.json";
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/flow--v2.d2",
        "a -> b",
    );
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/flow--v2.svg",
        "<svg/>",
    );
    write(
        &root,
        manifest,
        r#"{"active":"original","variants":[{"id":"v2","src":"flow--v2","preset":"simplify"}]}"#,
    );
    let router = router(app_state(dir.path()));
    let base = "/api/courses/C/lessons/0001-a/diagrams/flow";

    let (status, body, _) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/0001-a/diagrams/other/variants",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let default = json(&body);
    assert_eq!(default["active"], "original");
    assert_eq!(default["variants"].as_array().unwrap().len(), 0);

    let (status, body, _) = request(&router, "GET", &format!("{base}/variants"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["variants"][0]["id"], "v2");

    let (status, _, _) = request(
        &router,
        "GET",
        "/api/courses/C/lessons/0001-a/diagrams/../variants",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);

    let (status, body, _) = request(
        &router,
        "PUT",
        &format!("{base}/active"),
        JSON,
        r#"{"active":"v2"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let active = json(&body);
    assert_eq!(active["active"], "v2");
    assert!(!active["updated"].is_null());
    assert!(!active["variants"][0]["created"].is_null());
    let persisted = json(&std::fs::read(root.join(manifest)).unwrap());
    assert_eq!(persisted["active"], "v2");

    let (status, _, _) = request(
        &router,
        "PUT",
        &format!("{base}/active"),
        JSON,
        r#"{"active":"nope"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("{base}/variants/original"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);

    let (status, body, _) =
        request(&router, "DELETE", &format!("{base}/variants/v2"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let deleted = json(&body);
    assert_eq!(deleted["active"], "original");
    assert_eq!(deleted["variants"].as_array().unwrap().len(), 0);
    assert!(
        !root
            .join("C/study/lessons/0001-a/diagrams/flow--v2.d2")
            .exists()
    );
    assert!(
        !root
            .join("C/study/lessons/0001-a/diagrams/flow--v2.svg")
            .exists()
    );
    let (status, _, _) = request(&router, "DELETE", &format!("{base}/variants/v2"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn diagram_cache_writes_safe_svg_atomically() {
    let (dir, root) = build_library();
    let valid = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="40"/></svg>"#;
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/ethanol.fig.json",
        r#"{"version":1,"engine":"chem"}"#,
    );
    write(
        &root,
        "C/study/exam/diagrams/hist.fig.json",
        r#"{"version":1,"engine":"chart"}"#,
    );
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/diagrams/cache",
        JSON,
        &serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":valid})
            .to_string(),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["ok"], true);
    let cached =
        std::fs::read_to_string(root.join("C/study/lessons/0001-a/diagrams/ethanol.svg")).unwrap();
    assert!(cached.contains("<circle"));
    assert!(cached.contains("<!-- carrel:generated="));
    assert!(cached.contains("-->\n</svg>"));

    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C/diagrams/cache",
        JSON,
        &serde_json::json!({"scope":"exam","name":"hist","svg":valid}).to_string(),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert!(root.join("C/study/exam/diagrams/hist.svg").is_file());

    for body in [
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":"<svg><script>alert(1)</script></svg>"}).to_string(),
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":"<svg onload=\"alert(1)\"></svg>"}).to_string(),
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":"<svg/onload=\"alert(1)\"></svg>"}).to_string(),
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":"<svg><a x=\"1\"onclick=\"alert(1)\">x</a></svg>"}).to_string(),
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":"<svg><a href=\"javascript:alert(1)\">x</a></svg>"}).to_string(),
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"../escape","svg":valid}).to_string(),
        serde_json::json!({"scope":"other","name":"ethanol","svg":valid}).to_string(),
        serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"ethanol","svg":format!("<svg>{}</svg>", "x".repeat(2 * 1024 * 1024))}).to_string(),
    ] {
        let (status, _, _) = request(
            &router,
            "PUT",
            "/api/courses/C/diagrams/cache",
            JSON,
            &body,
        )
        .await;
        assert_eq!(
            status,
            axum::http::StatusCode::BAD_REQUEST,
            "body: {body:.120}"
        );
    }
    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C/diagrams/cache",
        JSON,
        &serde_json::json!({"scope":"lesson","lesson":"0001-a","name":"none","svg":valid})
            .to_string(),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn progress_update_persists_and_validates() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let path = "/api/courses/C/lessons/0001-a/progress";

    let (status, body, _) = request(&router, "PUT", path, JSON, r#"{"status":"done"}"#).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let done = json(&body);
    assert_eq!(done["status"], "done");
    assert!(!done["completed"].is_null());
    assert_eq!(done["quiz"].as_object().unwrap().len(), 0);
    assert!(root.join("C/study/lessons/0001-a/progress.json").is_file());

    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["progress"]["status"], "done");

    let (status, body, _) = request(
        &router,
        "PUT",
        path,
        JSON,
        r#"{"quiz":{"q1":{"answer":"A","correct":true}}}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let quiz = json(&body);
    assert_eq!(quiz["quiz"]["q1"]["answer"], "A");
    assert_eq!(quiz["quiz"]["q1"]["correct"], true);
    assert!(!quiz["quiz"]["q1"]["at"].is_null());

    let (status, body, _) = request(&router, "PUT", path, JSON, r#"{"status":"reading"}"#).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let reading = json(&body);
    assert_eq!(reading["status"], "reading");
    assert!(reading.get("completed").is_none());
    assert_eq!(reading["quiz"]["q1"]["answer"], "A");

    let (status, _, _) = request(&router, "PUT", path, JSON, r#"{"status":"nope"}"#).await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn skipped_lessons_persist_and_validate() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/syllabus.json",
        r#"{"modules":[{"id":"m1","title":"M1","lessons":[
            {"id":"0001-a","title":"A","concepts":["c1"]},
            {"id":"0002-b","title":"B","concepts":["c2"]},
            {"id":"0003-c","title":"C","concepts":["c3"]}
        ]}]}"#,
    );
    let router = router(app_state(dir.path()));

    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C/skipped",
        JSON,
        r#"{"lessons":["nope"],"skip":true}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/skipped",
        JSON,
        r#"{"lessons":["0002-b"],"skip":true}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["skipped"][0], "0002-b");

    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let detail = json(&body);
    let lessons = detail["syllabus"]["modules"][0]["lessons"]
        .as_array()
        .unwrap();
    assert_eq!(lessons[1]["skipped"], true);
    assert!(lessons[0].get("skipped").is_none());
    assert_eq!(detail["next_lesson"]["id"], "0001-a");

    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C/lessons/0001-a/progress",
        JSON,
        r#"{"status":"done"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["next_lesson"]["id"], "0003-c");

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/skipped",
        JSON,
        r#"{"lessons":["0002-b"],"skip":false}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["skipped"].as_array().unwrap().len(), 0);
    assert!(!root.join("C/study/skipped.json").exists());
}

#[tokio::test]
async fn threads_lifecycle_and_tutor_reset() {
    let (dir, root) = build_library();
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    let hub = std::sync::Arc::new(carrel_rs::api::event_hub::EventHub::default());
    let mut events = hub.subscribe();
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let state = app_state(dir.path());
    let router = carrel_rs::api::app_with_events(state.clone(), web_dir, hub);
    let base = "/api/courses/C/lessons/0001-a";

    let lesson_dir = root.join("C/study/lessons/0001-a");
    let course_dir =
        carrel_rs::fsutil::safe_join(std::path::Path::new(&state.library_root_display()), "C")
            .unwrap();
    let key = carrel_rs::tutor::key(&course_dir, "0001-a", "");
    let saved = carrel_rs::model::TutorSession {
        provider: "claude".into(),
        id: "sess-1".into(),
        stamp: carrel_rs::tutor::lesson_stamp(&lesson_dir),
        turns: 2,
        started: "2026-11-24T10:00:00Z".into(),
        updated: "2026-11-24T10:05:00Z".into(),
    };
    carrel_rs::tutor::put(&key, &saved).unwrap();

    let (status, body, _) = request(&router, "GET", base, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let tutor = &json(&body)["tutor"];
    assert_eq!(tutor["provider"], "claude");
    assert_eq!(tutor["id"], "sess-1");
    assert_eq!(tutor["stamp"], saved.stamp);
    assert_eq!(tutor["turns"], 2);
    assert_eq!(tutor["started"], "2026-11-24T10:00:00Z");
    assert_eq!(tutor["updated"], "2026-11-24T10:05:00Z");

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("{base}/threads"),
        JSON,
        r#"{"kind":"ask","lang":"de","text":"Q"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let thread = json(&body);
    let tid = thread["id"].as_str().unwrap();
    assert!(tid.starts_with("t-"), "thread id: {tid}");
    assert_eq!(thread["kind"], "ask");
    assert_eq!(thread["lang"], "en");
    assert_eq!(thread["status"], "pending");
    assert_eq!(thread["anchor"], serde_json::Value::Null);
    assert_eq!(thread["messages"][0]["role"], "learner");
    assert_eq!(thread["messages"][0]["text"], "Q");
    assert!(!thread["created"].is_null());

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("{base}/threads/{tid}/messages"),
        JSON,
        r#"{"text":"Follow-up"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let updated = json(&body);
    assert_eq!(updated["id"], tid);
    assert_eq!(updated["messages"].as_array().unwrap().len(), 2);
    assert_eq!(updated["messages"][1]["text"], "Follow-up");
    assert_eq!(updated["status"], "pending");

    for (body, expected) in [
        (
            r#"{"kind":"bogus","text":"Q"}"#,
            axum::http::StatusCode::BAD_REQUEST,
        ),
        (
            r#"{"kind":"ask","text":""}"#,
            axum::http::StatusCode::BAD_REQUEST,
        ),
    ] {
        let (status, _, _) = request(&router, "POST", &format!("{base}/threads"), JSON, body).await;
        assert_eq!(status, expected, "body: {body}");
    }
    let (status, _, _) = request(
        &router,
        "POST",
        &format!("{base}/threads/t-missing/messages"),
        JSON,
        r#"{"text":"x"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);

    let (status, body, _) =
        request(&router, "DELETE", &format!("{base}/threads/{tid}"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["ok"], true);
    let stored = json(&std::fs::read(root.join("C/study/lessons/0001-a/threads.json")).unwrap());
    assert_eq!(stored["threads"].as_array().unwrap().len(), 0);
    let (status, _, _) =
        request(&router, "DELETE", &format!("{base}/threads/{tid}"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);

    let (status, body, _) = request(&router, "DELETE", &format!("{base}/tutor"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["ok"], true);
    let changed = loop {
        let frame = events.try_recv().expect("missing changed event");
        let event: serde_json::Value = serde_json::from_str(&frame).unwrap();
        if event["type"] == "changed" && event["what"] == "threads" {
            break event;
        }
    };
    assert_eq!(
        changed,
        serde_json::json!({"type":"changed","course":"C","what":"threads","id":"0001-a"})
    );
    assert_eq!(carrel_rs::tutor::get(&key).unwrap(), None);

    let (status, body, _) = request(&router, "GET", base, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert!(json(&body).get("tutor").is_none());

    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/lessons/missing/tutor",
        &[],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn guest_lesson_readout_progress_threads_and_reset_use_personal_paths() {
    let (dir, root) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(cfg.path());
    let remote = std::sync::Arc::new(carrel_rs::remote::RemoteState::default());
    remote
        .set_runtime(carrel_rs::remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["guestcode"]);
    remote.new_invite("guest", "alice").unwrap();
    let (_device, cookie) = remote
        .pair(
            "guestcode",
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
    let guest_headers = [("Cookie", cookie_header.as_str())];
    let guest_json = [
        ("Content-Type", "application/json"),
        ("Cookie", cookie_header.as_str()),
    ];

    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let state = app_state(dir.path());
    let router = carrel_rs::api::app_with_shared(
        state.clone(),
        web_dir,
        std::sync::Arc::new(carrel_rs::api::event_hub::EventHub::default()),
        remote,
    );
    let base = "/api/courses/C/lessons/0001-a";

    let lesson_dir = root.join("C/study/lessons/0001-a");
    let course_dir =
        carrel_rs::fsutil::safe_join(std::path::Path::new(&state.library_root_display()), "C")
            .unwrap();
    let owner_key = carrel_rs::tutor::key(&course_dir, "0001-a", "");
    let guest_key = carrel_rs::tutor::key(&course_dir, "0001-a", "alice");
    let session = carrel_rs::model::TutorSession {
        provider: "claude".into(),
        id: String::new(),
        stamp: carrel_rs::tutor::lesson_stamp(&lesson_dir),
        turns: 1,
        started: "2026-11-24T10:00:00Z".into(),
        updated: "2026-11-24T10:05:00Z".into(),
    };
    let mut owner_session = session.clone();
    owner_session.id = "owner-session".into();
    let mut guest_session = session;
    guest_session.id = "guest-session".into();
    carrel_rs::tutor::put(&owner_key, &owner_session).unwrap();
    carrel_rs::tutor::put(&guest_key, &guest_session).unwrap();

    let (status, body, _) = request(&router, "GET", base, &guest_headers, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["tutor"]["id"], "guest-session");
    assert_eq!(json(&body)["progress"]["status"], "reading");
    let (status, body, _) = request(&router, "GET", base, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["tutor"]["id"], "owner-session");

    let (status, body, _) = request(
        &router,
        "PUT",
        &format!("{base}/progress"),
        &guest_json,
        r#"{"status":"done"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["status"], "done");
    let guest_lesson = cfg.path().join("guests/alice/C/lessons/0001-a");
    assert_eq!(
        json(&std::fs::read(guest_lesson.join("progress.json")).unwrap())["status"],
        "done"
    );
    assert_eq!(
        json(&std::fs::read(root.join("C/study/lessons/0001-a/progress.json")).unwrap())["status"],
        "reading"
    );

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("{base}/threads"),
        &guest_json,
        r#"{"kind":"ask","lang":"en","text":"Q"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let tid = json(&body)["id"].as_str().unwrap().to_owned();
    assert!(guest_lesson.join("threads.json").is_file());
    assert!(!root.join("C/study/lessons/0001-a/threads.json").exists());
    let jobs = queued_jobs_with_headers(&router, &guest_headers).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["params"]["learner"], "alice");

    let (status, body, _) = request(&router, "GET", base, &guest_headers, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["threads"].as_array().unwrap().len(), 1);
    let (status, body, _) = request(&router, "GET", base, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["threads"].as_array().unwrap().len(), 0);

    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("{base}/threads/{tid}"),
        &guest_headers,
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(
        json(&std::fs::read(guest_lesson.join("threads.json")).unwrap())["threads"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("{base}/tutor"),
        &guest_headers,
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert!(carrel_rs::tutor::get(&guest_key).unwrap().is_none());
    assert_eq!(
        carrel_rs::tutor::get(&owner_key).unwrap().unwrap().id,
        "owner-session"
    );
}

#[tokio::test]
async fn capped_guest_thread_returns_error_without_enqueue() {
    let (dir, _root) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    std::fs::write(
        cfg.path().join("config.json"),
        r#"{"settings":{"guest_daily_ai":1}}"#,
    )
    .unwrap();
    let _config_env = ConfigEnv::set(cfg.path());
    let remote = std::sync::Arc::new(carrel_rs::remote::RemoteState::default());
    remote
        .set_runtime(carrel_rs::remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["quotaguest"]);
    remote.new_invite("guest", "alice").unwrap();
    let (_device, cookie) = remote
        .pair(
            "quotaguest",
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
    let guest_headers = [("Cookie", cookie_header.as_str())];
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

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"lesson.create","course":"C","params":{"learner":"alice"}}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let before = queued_jobs_with_headers(&router, &guest_headers).await;
    assert_eq!(before.len(), 1);

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/courses/C/lessons/0001-a/threads",
        &guest_json,
        r#"{"kind":"ask","lang":"en","text":"Q"}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let thread = json(&body);
    assert_eq!(thread["status"], "error");
    assert_eq!(
        thread["error"].as_str(),
        Some("today's AI questions for guests are used up; they come back tomorrow")
    );
    assert_eq!(
        queued_jobs_with_headers(&router, &guest_headers)
            .await
            .len(),
        before.len(),
        "a refused thread must not enqueue a job"
    );

    let stored = json(
        &std::fs::read(
            cfg.path()
                .join("guests/alice/C/lessons/0001-a/threads.json"),
        )
        .unwrap(),
    );
    assert_eq!(stored["threads"][0]["status"], "error");
    assert_eq!(
        stored["threads"][0]["error"].as_str(),
        Some("today's AI questions for guests are used up; they come back tomorrow")
    );
}

async fn queued_jobs_with_headers(
    router: &axum::Router,
    headers: &[(&str, &str)],
) -> Vec<serde_json::Value> {
    let (status, body, _) = request(router, "GET", "/api/jobs", headers, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    json(&body).as_array().unwrap().clone()
}

async fn queued_jobs(router: &axum::Router) -> Vec<serde_json::Value> {
    let (status, body, _) = request(router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    json(&body).as_array().unwrap().clone()
}

#[tokio::test]
async fn thread_answer_jobs_are_queued() {
    let (dir, _root) = build_library();
    let router = router(app_state(dir.path()));
    let base = "/api/courses/C/lessons/0001-a";

    assert!(queued_jobs(&router).await.is_empty());

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("{base}/threads"),
        JSON,
        r#"{"kind":"ask","lang":"en","text":"Q"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let tid = json(&body)["id"].as_str().unwrap().to_owned();

    let jobs = queued_jobs(&router).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["type"], "thread.answer");
    assert_eq!(jobs[0]["course"], "C");
    assert_eq!(jobs[0]["status"], "queued");
    assert_eq!(jobs[0]["params"]["lesson"], "0001-a");
    assert_eq!(jobs[0]["params"]["thread"], tid);
    assert_eq!(jobs[0]["title"], "Answering a question in 0001-a");

    let (status, _, _) = request(
        &router,
        "POST",
        &format!("{base}/threads/{tid}/messages"),
        JSON,
        r#"{"text":"Follow-up"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let jobs = queued_jobs(&router).await;
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0]["params"]["thread"], tid);
    assert_eq!(jobs[1]["params"]["thread"], tid);

    let (status, _, _) =
        request(&router, "DELETE", &format!("{base}/threads/{tid}"), &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    // Go's deleteThread only fires Hub.Changed; it queues no job.
    assert_eq!(queued_jobs(&router).await.len(), 2);
}

const STRUCTURE_FIG: &str = r#"{
    "version": 1,
    "engine": "structure",
    "title": {"en": "Protocol Stack", "fr": "Pile protocolaire"},
    "spec": {"layout": "stack", "items": [
        {"id": "app", "label": {"en": "Application", "fr": "Application"}},
        {"id": "tcp", "label": {"en": "Transport", "fr": "Transport"}},
        {"id": "ip", "label": {"en": "Network", "fr": "Réseau"}}
    ]}
}"#;

#[tokio::test]
async fn diagram_redraw_queues_job_and_drill_builds_attempt() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/cell.fig.json",
        STRUCTURE_FIG,
    );
    let router = router(app_state(dir.path()));
    let base = "/api/courses/C/lessons/0001-a/diagrams/cell";

    assert!(queued_jobs(&router).await.is_empty());

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("{base}/redraw"),
        JSON,
        r#"{"preset":" simplify ","note":" cleaner ","lang":"en"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let redraw = json(&body);
    assert_eq!(redraw["type"], "diagram.redraw");
    assert_eq!(redraw["course"], "C");
    assert_eq!(redraw["status"], "queued");
    assert_eq!(redraw["title"], "Redrawing diagram: cell");
    assert_eq!(redraw["params"]["lesson"], "0001-a");
    assert_eq!(redraw["params"]["diagram"], "cell");
    assert_eq!(redraw["params"]["preset"], "simplify");
    assert_eq!(redraw["params"]["note"], "cleaner");
    assert_eq!(redraw["params"]["lang"], "en");
    let listed = queued_jobs(&router).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0], redraw);

    // The reused Vue client posts /drill with no body; Go tolerates that.
    let (status, body, _) = request(&router, "POST", &format!("{base}/drill"), JSON, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let attempt = json(&body);
    assert_eq!(attempt["status"], "in_progress");
    assert_eq!(attempt["course"], "C");
    assert_eq!(attempt["kind"], "lesson");
    assert_eq!(attempt["mode"], "online");
    assert_eq!(attempt["lang"], "en");
    assert_eq!(attempt["limit_min"], 8);
    assert!(!attempt["id"].as_str().unwrap().is_empty());
    assert!(!attempt["created"].is_null());
    assert!(!attempt["started"].is_null());
    assert!(attempt["finished"].is_null());
    assert!(attempt["score"].is_null());

    let items = attempt["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "one label item + three hotspot items");
    assert_eq!(items[0]["n"], 1);
    assert_eq!(items[0]["concept"], "drill:0001-a:cell");
    assert_eq!(items[0]["topic"], "0001-a");
    assert_eq!(items[0]["concept_title"]["en"], "Protocol Stack");
    assert_eq!(items[0]["variant"], "drill-cell-label");
    assert_eq!(items[0]["points"], 3.0);
    assert_eq!(items[0]["q"]["format"], "label_diagram");
    assert_eq!(items[0]["q"]["diagram"]["src"], "lesson:0001-a/cell");
    assert_eq!(
        items[0]["q"]["diagram"]["mask"].as_array().unwrap().len(),
        3
    );
    assert_eq!(items[0]["q"]["options"].as_array().unwrap().len(), 3);
    // PublicAttempt hides every secret field and clears sources.
    assert!(items[0]["q"].get("key").is_none());
    assert!(items[0]["q"].get("model_answer").is_none());
    assert_eq!(items[0]["q"]["has_text"], false);
    assert_eq!(items[0]["sources"].as_array().unwrap().len(), 0);
    for (i, item) in items.iter().enumerate().skip(1) {
        assert_eq!(item["n"], (i + 1) as i64);
        assert_eq!(item["q"]["format"], "hotspot");
        assert_eq!(item["q"]["diagram"]["mask"][0], "*");
        assert_eq!(item["q"]["targets"].as_array().unwrap().len(), 3);
        assert_eq!(item["points"], 1.0);
        assert!(item["q"].get("key").is_none());
    }
    let id = attempt["id"].as_str().unwrap();
    assert!(
        root.join(format!("C/study/exam/attempts/{id}.json"))
            .is_file()
    );
    // Drill queues nothing: the redraw job is still the only one.
    assert_eq!(queued_jobs(&router).await.len(), 1);

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("{base}/drill"),
        JSON,
        r#"{"mode":" LABEL_DIAGRAM ","lang":"fr"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let attempt = json(&body);
    assert_eq!(attempt["lang"], "fr");
    assert_eq!(attempt["limit_min"], 5);
    assert_eq!(attempt["items"].as_array().unwrap().len(), 1);
    assert_eq!(queued_jobs(&router).await.len(), 1);
}

#[tokio::test]
async fn diagram_drill_shuffle_matches_go_pcg_vectors() {
    let (dir, root) = build_library();
    // Go seeds the PCG from course|lesson|diagram; these IDs pin the vectors below.
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/cell.fig.json",
        r#"{
            "version": 1,
            "engine": "structure",
            "spec": {"layout": "stack", "items": [
                {"id": "g", "label": "G"},
                {"id": "a", "label": "A"},
                {"id": "f", "label": "F"},
                {"id": "b", "label": "B"},
                {"id": "e", "label": "E"},
                {"id": "c", "label": "C"},
                {"id": "d", "label": "D"}
            ]}
        }"#,
    );
    let router = router(app_state(dir.path()));
    let url = "/api/courses/C/lessons/0001-a/diagrams/cell/drill";

    // Secrets are stripped from an in-progress response, so read the saved attempt.
    let saved_drill = |id: &str| -> serde_json::Value {
        let path = root.join(format!("C/study/exam/attempts/{id}.json"));
        json(&std::fs::read(path).unwrap())
    };
    let drill_shape = |saved: &serde_json::Value| -> serde_json::Value {
        let items = saved["items"].as_array().unwrap();
        serde_json::json!({
            "mask": items[0]["q"]["diagram"]["mask"],
            "options": items[0]["q"]["options"],
            "key": items[0]["q"]["key"],
            "hotspots": items[1..].iter().map(|item| serde_json::json!({
                "prompt": item["q"]["prompt"]["en"],
                "key": item["q"]["key"],
            })).collect::<Vec<_>>(),
        })
    };

    let (status, body, _) = request(&router, "POST", url, JSON, r#"{"mode":"both"}"#).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let first = json(&body);
    let shape = drill_shape(&saved_drill(first["id"].as_str().unwrap()));
    assert_eq!(shape["mask"], serde_json::json!(["c", "g", "d", "b", "f"]));
    assert_eq!(
        shape["options"],
        serde_json::json!(["F", "D", "C", "E", "A", "G", "B"])
    );
    assert_eq!(shape["key"], serde_json::json!([2, 5, 1, 6, 0]));
    let hotspots = shape["hotspots"].as_array().unwrap();
    let prompts: Vec<_> = hotspots
        .iter()
        .map(|hotspot| hotspot["prompt"].as_str().unwrap())
        .collect();
    let keys: Vec<_> = hotspots
        .iter()
        .map(|hotspot| hotspot["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        prompts,
        [
            "Click the structure: C",
            "Click the structure: G",
            "Click the structure: D"
        ]
    );
    assert_eq!(keys, ["c", "g", "d"]);

    let (status, body, _) = request(&router, "POST", url, JSON, r#"{"mode":"both"}"#).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let second = json(&body);
    assert_ne!(first["id"], second["id"]);
    assert_eq!(
        shape,
        drill_shape(&saved_drill(second["id"].as_str().unwrap()))
    );
}

#[tokio::test]
async fn diagram_routes_validate_inputs() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/cell.fig.json",
        STRUCTURE_FIG,
    );
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/cropfig.fig.json",
        r#"{"version":1,"engine":"crop","labels":{"a":{"en":"A"},"b":{"en":"B"}}}"#,
    );
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/single.fig.json",
        r#"{"version":1,"engine":"structure","labels":{"only":{"en":"Only"}}}"#,
    );
    let router = router(app_state(dir.path()));
    let redraw = "/api/courses/C/lessons/0001-a/diagrams/cell/redraw";
    let drill = "/api/courses/C/lessons/0001-a/diagrams/cell/drill";

    let cases = [
        (
            "/api/courses/nope/lessons/0001-a/diagrams/cell/redraw",
            r#"{"preset":"simplify"}"#,
            axum::http::StatusCode::NOT_FOUND,
        ),
        (
            "/api/courses/nope/lessons/0001-a/diagrams/cell/drill",
            "",
            axum::http::StatusCode::NOT_FOUND,
        ),
        (
            "/api/courses/C/lessons/missing/diagrams/cell/redraw",
            r#"{"preset":"simplify"}"#,
            axum::http::StatusCode::NOT_FOUND,
        ),
        (
            "/api/courses/C/lessons/missing/diagrams/cell/drill",
            "",
            axum::http::StatusCode::NOT_FOUND,
        ),
        (
            "/api/courses/C/lessons/0001-a/diagrams/..%2Fescape/redraw",
            r#"{"preset":"simplify"}"#,
            axum::http::StatusCode::BAD_REQUEST,
        ),
        (
            "/api/courses/C/lessons/0001-a/diagrams/..%2Fescape/drill",
            "",
            axum::http::StatusCode::BAD_REQUEST,
        ),
        (redraw, "not json", axum::http::StatusCode::BAD_REQUEST),
        (drill, "not json", axum::http::StatusCode::BAD_REQUEST),
        (
            drill,
            r#"{"mode":"bogus"}"#,
            axum::http::StatusCode::BAD_REQUEST,
        ),
        (
            "/api/courses/C/lessons/0001-a/diagrams/missing/drill",
            "",
            axum::http::StatusCode::BAD_REQUEST,
        ),
        (
            "/api/courses/C/lessons/0001-a/diagrams/single/drill",
            "",
            axum::http::StatusCode::BAD_REQUEST,
        ),
        (
            "/api/courses/C/lessons/0001-a/diagrams/cropfig/drill",
            r#"{"mode":"hotspot"}"#,
            axum::http::StatusCode::BAD_REQUEST,
        ),
    ];
    for (path, body, expected) in cases {
        let (status, _, _) = request(&router, "POST", path, JSON, body).await;
        assert_eq!(status, expected, "path: {path}, body: {body}");
    }
    assert!(queued_jobs(&router).await.is_empty());
    assert!(!root.join("C/study/exam/attempts").exists());
}

#[tokio::test]
async fn files_rescan_discovers_new_material() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"rules":[{"path":"notes.pdf","role":"notes","by":"learner"},{"path":"lab/","role":"exercise","by":"ai","why":"TP subjects"}],
            "files":{"notes.pdf":{"size":4,"first_seen":"t","planned":true}},"scanned":"2026-01-01T00:00:00Z"}"#,
    );
    write(&root, "C/TP2.pdf", "tp2");
    write(&root, "C/Cours3.pdf", "cours3");
    write(&root, "C/lab/other.pdf", "other");
    write(&root, "C/.hidden.pdf", "hidden");
    write(&root, "C/study/secret.pdf", "secret");
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let overview = json(&body);
    let rows = overview["files"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "overview: {overview}");
    let row = |path: &str| {
        rows.iter()
            .find(|r| r["path"] == path)
            .unwrap_or_else(|| panic!("missing row {path}"))
            .clone()
    };
    assert_eq!(row("notes.pdf")["role"], "notes");
    assert_eq!(row("notes.pdf")["by"], "learner");
    assert_eq!(row("TP2.pdf")["role"], "exercise");
    assert_eq!(row("TP2.pdf")["by"], "auto");
    assert_eq!(row("Cours3.pdf")["role"], "course");
    assert_eq!(row("lab/other.pdf")["role"], "exercise");
    assert_eq!(row("lab/other.pdf")["by"], "ai");
    assert_eq!(row("TP2.pdf")["planned"], false);
    assert!(
        row("TP2.pdf")["first_seen"]
            .as_str()
            .is_some_and(|s| s.contains('T'))
    );
    assert_eq!(
        overview["unplanned"].as_array().unwrap().len(),
        3,
        "unplanned: {}",
        overview["unplanned"]
    );
    assert_ne!(overview["scanned"], "2026-01-01T00:00:00Z");
    assert!(!rows.iter().any(|r| {
        r["path"]
            .as_str()
            .is_some_and(|p| p.contains("hidden") || p.contains("secret"))
    }));

    let stored_raw = std::fs::read_to_string(root.join("C/study/materials.json")).unwrap();
    let stored = json(stored_raw.as_bytes());
    assert_eq!(stored["version"], 1);
    assert_eq!(stored["rules"].as_array().unwrap().len(), 2);
    assert_eq!(stored["files"].as_object().unwrap().len(), 4);
    let temp_files: Vec<_> = std::fs::read_dir(root.join("C/study"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(temp_files.is_empty(), "leftover temp files: {temp_files:?}");

    // A second scan with no file changes leaves the stored state untouched.
    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let again = json(&body);
    assert_eq!(again["scanned"], overview["scanned"]);
    assert_eq!(again["files"].as_array().unwrap().len(), 4);
    assert_eq!(
        std::fs::read_to_string(root.join("C/study/materials.json")).unwrap(),
        stored_raw
    );
}

#[tokio::test]
async fn files_rescan_preserves_roles_and_scanned_state() {
    let (dir, root) = build_library();
    let materials = r#"{"version":1,"rules":[{"path":"notes.pdf","role":"notes","by":"learner"}],
            "files":{"notes.pdf":{"size":4,"first_seen":"t","planned":true}},"scanned":"t"}"#;
    write(&root, "C/study/materials.json", materials);
    write(&root, "C/top.md", "hints, not material");
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let overview = json(&body);
    assert_eq!(overview["scanned"], "t");
    assert_eq!(overview["files"].as_array().unwrap().len(), 1);
    assert_eq!(overview["files"][0]["role"], "notes");
    assert_eq!(overview["files"][0]["by"], "learner");
    // New non-material files are still ignored; existing rules are not rewritten.
    assert_eq!(
        std::fs::read_to_string(root.join("C/study/materials.json")).unwrap(),
        materials
    );
}

#[tokio::test]
async fn files_rescan_refreshes_size_and_drops_missing_file() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"files":{"notes.pdf":{"size":4,"first_seen":"t","planned":true}},"scanned":"t"}"#,
    );
    write(&root, "C/TP.pdf", "ab");
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["files"].as_array().unwrap().len(), 2);

    write(&root, "C/TP.pdf", "abcdef");
    std::fs::remove_file(root.join("C/notes.pdf")).unwrap();
    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let rows = json(&body)["files"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1, "rows: {rows:?}");
    assert_eq!(rows[0]["path"], "TP.pdf");
    assert_eq!(rows[0]["size"], 6);
    let stored = json(&std::fs::read(root.join("C/study/materials.json")).unwrap());
    assert!(stored["files"].get("notes.pdf").is_none());
}

#[tokio::test]
async fn skipped_accepts_lesson_from_merged_syllabus() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/lessons/0009-extra/lesson.json",
        r#"{"id":"0009-extra","title":{"en":"Extra","fr":"Supplément"},"concepts":["c9"]}"#,
    );
    write(
        &root,
        "C/study/lessons/0009-extra/lesson.en.md",
        "# Extra\n",
    );
    let hub = std::sync::Arc::new(carrel_rs::api::event_hub::EventHub::default());
    let mut events = hub.subscribe();
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let router = carrel_rs::api::app_with_events(app_state(dir.path()), web_dir, hub);

    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let modules = json(&body)["syllabus"]["modules"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(modules.len(), 3);
    let other = &modules[2];
    assert_eq!(other["id"], "other");
    assert_eq!(
        other["title"],
        serde_json::json!({"en":"Other","fr":"Autres"})
    );
    let derived = other["lessons"].as_array().unwrap();
    assert_eq!(derived.len(), 1);
    assert_eq!(derived[0]["id"], "0009-extra");
    assert_eq!(
        derived[0]["title"],
        serde_json::json!({"en":"Extra","fr":"Supplément"})
    );
    assert_eq!(derived[0]["concepts"], serde_json::json!(["c9"]));
    assert_eq!(derived[0]["status"], "ready");
    assert_eq!(derived[0]["langs"], serde_json::json!(["en"]));
    assert!(derived[0].get("skipped").is_none());

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/skipped",
        JSON,
        r#"{"lessons":["0009-extra"],"skip":true}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(json(&body)["skipped"][0], "0009-extra");
    let stored = json(&std::fs::read(root.join("C/study/skipped.json")).unwrap());
    assert_eq!(stored["lessons"][0], "0009-extra");
    let published: Vec<serde_json::Value> = std::iter::from_fn(|| events.try_recv().ok())
        .map(|frame| serde_json::from_str(&frame).unwrap())
        .collect();
    assert_eq!(
        published,
        vec![serde_json::json!({"type":"changed","course":"C","what":"syllabus"})]
    );
}

#[tokio::test]
async fn skipped_corrupt_file_does_not_break_course_detail() {
    let (dir, root) = build_library();
    write(&root, "C/study/skipped.json", "{not json");
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let detail = json(&body);
    assert!(
        detail["syllabus"]["modules"][0]["lessons"][0]
            .get("skipped")
            .is_none()
    );
    assert_eq!(detail["next_lesson"]["id"], "0001-a");
}

#[tokio::test]
async fn skipped_corrupt_file_is_replaced_on_write() {
    let (dir, root) = build_library();
    write(&root, "C/study/skipped.json", "{not json");
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/skipped",
        JSON,
        r#"{"lessons":["0001-a"],"skip":true}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(json(&body)["skipped"], serde_json::json!(["0001-a"]));
    assert_eq!(
        json(&std::fs::read(root.join("C/study/skipped.json")).unwrap())["lessons"],
        serde_json::json!(["0001-a"])
    );
}

#[tokio::test]
async fn skipped_rejects_unknown_lesson_before_writing() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let path = root.join("C/study/skipped.json");

    for body in [
        r#"{"lessons":["nope"],"skip":true}"#,
        r#"{"lessons":["0001-a","nope"],"skip":true}"#,
    ] {
        let (status, _, _) = request(&router, "PUT", "/api/courses/C/skipped", JSON, body).await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST, "body: {body}");
        assert!(!path.exists(), "unknown lesson wrote skipped.json");
    }
}

// --- Automatic material preparation after the /files rescan (queue-only) ---

#[derive(Clone, Default)]
struct RecordingPreparer {
    calls: std::sync::Arc<std::sync::Mutex<Vec<app::MaterialStatus>>>,
    /// When set, the scripted plan overrides the production decision; all calls
    /// are still recorded, and the default decision is used when it is absent.
    plan: Option<app::MaterialPlan>,
}

impl app::MaterialPreparer for RecordingPreparer {
    fn plan(&self, status: &app::MaterialStatus) -> app::MaterialPlan {
        self.calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(status.clone());
        self.plan
            .clone()
            .unwrap_or_else(|| app::MaterialPreparer::plan(&app::DefaultMaterialPreparer, status))
    }
}

fn job_router(state: app::AppState) -> (axum::Router, api::jobs::JobStore) {
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let store = api::jobs::JobStore::default();
    let hub = std::sync::Arc::new(carrel_rs::api::event_hub::EventHub::default());
    let executor = std::sync::Arc::new(api::jobs::InProcessExecutor {
        store: store.clone(),
        events: hub.clone(),
    });
    let router = carrel_rs::api::app_with_job_parts(state, web_dir, hub, store.clone(), executor);
    (router, store)
}

#[tokio::test]
async fn files_auto_prepare_enqueues_classify_when_roles_pending() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    let (dir, root) = build_library();
    write(&root, "C/Cours1.pdf", "cours");
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"files":{"Cours1.pdf":{"size":5,"first_seen":"t","planned":false}},"rules":[],"scanned":"t"}"#,
    );
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (router, store) = job_router(app_state(dir.path()).with_material_preparer(
        std::sync::Arc::new(RecordingPreparer {
            calls: calls.clone(),
            plan: None,
        }),
    ));

    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let jobs = store.list();
    assert_eq!(jobs.len(), 1, "jobs: {jobs:?}");
    assert_eq!(jobs[0].kind, "materials.classify");
    assert_eq!(jobs[0].course, "C");
    assert_eq!(jobs[0].status, "queued");
    let calls = calls.lock().unwrap_or_else(|error| error.into_inner());
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].course, "C");
    assert!(calls[0].pending >= 1, "status: {:?}", calls[0]);
    assert!(!calls[0].restricted && !calls[0].sources && !calls[0].manual);
    // Queue-only: no engine ran and no digest file appeared.
    assert!(!root.join("C/study/digest").exists());
}

#[tokio::test]
async fn files_auto_prepare_enqueues_one_digest_per_non_ready_pdf() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    let (dir, root) = build_library();
    write(&root, "C/A.pdf", "aaaa");
    write(&root, "C/B.pdf", "bbbb");
    let hash = sha256_hex(b"aaaa");
    write(&root, "C/study/digest/A.pdf.md", "# digest");
    write(
        &root,
        "C/study/digest/index.json",
        &format!(r#"{{"files":{{"A.pdf":{{"sha256":"{hash}","size":4,"pages":1}}}}}}"#),
    );
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"rules":[{"path":"A.pdf","role":"course","by":"learner"},{"path":"B.pdf","role":"exercise","by":"learner"}],
            "files":{"A.pdf":{"size":4,"first_seen":"t","planned":true},"B.pdf":{"size":4,"first_seen":"t","planned":true}},"scanned":"t"}"#,
    );
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (router, store) = job_router(app_state(dir.path()).with_material_preparer(
        std::sync::Arc::new(RecordingPreparer {
            calls: calls.clone(),
            plan: None,
        }),
    ));

    let (status, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let jobs = store.list();
    assert_eq!(jobs.len(), 1, "jobs: {jobs:?}");
    assert_eq!(jobs[0].kind, "materials.digest");
    assert_eq!(jobs[0].params["file"], "B.pdf");
    assert_eq!(
        calls.lock().unwrap_or_else(|e| e.into_inner())[0].pending,
        0
    );
    assert!(!root.join("C/study/digest/B.pdf.md").exists());
}

#[tokio::test]
async fn files_auto_prepare_reuses_active_digest_job() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"rules":[{"path":"notes.pdf","role":"course","by":"learner"}],
            "files":{"notes.pdf":{"size":4,"first_seen":"t","planned":true}},"scanned":"t"}"#,
    );
    let (router, store) = job_router(app_state(dir.path()));

    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let first = store.list();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].kind, "materials.digest");

    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let again = store.list();
    assert_eq!(again.len(), 1, "duplicate digest job: {again:?}");
    assert_eq!(again[0].id, first[0].id);
}

#[tokio::test]
async fn files_auto_prepare_skips_restricted_sources_and_manual() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    std::fs::write(
        config.path().join("config.json"),
        r#"{"settings":{"manual_materials":true}}"#,
    )
    .unwrap();

    let (dir, root) = build_library();
    write(&root, "carrel.json", r#"{"restricted_folders":["C"]}"#);
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (restricted_router, restricted_store) = job_router(
        app_state(dir.path()).with_material_preparer(std::sync::Arc::new(RecordingPreparer {
            calls: calls.clone(),
            plan: None,
        })),
    );
    let (status, _, _) = request(&restricted_router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert!(restricted_store.list().is_empty());
    assert!(calls.lock().unwrap_or_else(|e| e.into_inner())[0].restricted);

    // A fresh library for each mode, keeping the manual setting above in force.
    for (change, expected_flag, manifest) in [
        (
            "sources",
            "sources",
            r#"{"settings":{"manual_materials":false}}"#,
        ),
        (
            "manual",
            "manual",
            r#"{"settings":{"manual_materials":true}}"#,
        ),
    ] {
        std::fs::write(config.path().join("config.json"), manifest).unwrap();
        let (lib, lib_root) = build_library();
        if change == "sources" {
            let mut course = json(&std::fs::read(lib_root.join("C/study/course.json")).unwrap());
            course["mode"] = serde_json::json!("sources");
            std::fs::write(
                lib_root.join("C/study/course.json"),
                serde_json::to_string(&course).unwrap(),
            )
            .unwrap();
        }
        let per_case_calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (router, store) = job_router(app_state(lib.path()).with_material_preparer(
            std::sync::Arc::new(RecordingPreparer {
                calls: per_case_calls.clone(),
                plan: None,
            }),
        ));
        let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
        assert_eq!(status, axum::http::StatusCode::OK, "{change}");
        assert!(store.list().is_empty(), "{change} queued a job");
        let recorded = per_case_calls.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(recorded.len(), 1, "{change}");
        let guard = match expected_flag {
            "sources" => recorded[0].sources,
            _ => recorded[0].manual,
        };
        assert!(guard, "{expected_flag} flag missing: {:?}", recorded[0]);
    }
}

#[tokio::test]
async fn files_auto_prepare_suppresses_repeated_failure_until_file_changes() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"rules":[{"path":"notes.pdf","role":"course","by":"learner"}],
            "files":{"notes.pdf":{"size":4,"first_seen":"t","planned":true}},"scanned":"t"}"#,
    );
    let (router, store) = job_router(app_state(dir.path()));
    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let id = store.list()[0].id.clone();
    store
        .update(&id, |job| {
            job.status = "failed".into();
            job.created = "2099-01-01T00:00:00Z".into();
        })
        .unwrap();

    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(
        store.list().len(),
        1,
        "a failed digest was retried automatically"
    );

    // The file changes after the failed job: Go's mtime check allows one retry.
    let later = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(4_102_444_800);
    std::fs::File::options()
        .write(true)
        .open(root.join("C/notes.pdf"))
        .unwrap()
        .set_modified(later)
        .unwrap();
    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let jobs = store.list();
    assert_eq!(jobs.len(), 2, "retry after a file change: {jobs:?}");
    assert_eq!(jobs[0].kind, "materials.digest");
    assert_ne!(jobs[0].id, id);
}

#[tokio::test]
async fn empty_materials_digest_plan_skips_work_pdfs() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = ConfigEnv::set(config.path());
    let (dir, root) = build_library();
    // A learner work PDF is deliberately not scanned into materials.files, so
    // the fallback walk runs; Go's digestable() still rejects its role.
    write(&root, "C/rendu.pdf", "work");
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (router, _) = job_router(app_state(dir.path()).with_material_preparer(
        std::sync::Arc::new(RecordingPreparer {
            calls: calls.clone(),
            plan: None,
        }),
    ));

    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let recorded = calls.lock().unwrap_or_else(|error| error.into_inner());
    assert_eq!(recorded.len(), 1);
    let paths: Vec<&str> = recorded[0]
        .digest_files
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(paths, ["notes.pdf"], "work PDF leaked into the digest plan");
}
