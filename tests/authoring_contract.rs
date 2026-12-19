use carrel_rs::{api, app, remote};
mod support;

use axum::http::StatusCode;
use carrel_rs::api::{
    event_hub::EventHub,
    jobs::{InProcessExecutor, JobStore},
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
use support::*;

fn router_with_events(state: app::AppState, events: Arc<api::event_hub::EventHub>) -> axum::Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    api::app_with_shared(
        state,
        web_dir,
        events,
        Arc::new(remote::RemoteState::default()),
    )
}

fn router_with_store(state: app::AppState, store: JobStore) -> axum::Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    api::app_with_job_parts(
        state,
        web_dir,
        Arc::new(EventHub::default()),
        store.clone(),
        Arc::new(InProcessExecutor {
            store,
            events: Arc::new(EventHub::default()),
        }),
    )
}

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn write(root: &std::path::Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, body).unwrap();
}

fn leftover_temps(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name.ends_with(".tmp") {
            out.push(name);
        }
    }
    out
}

/// Seed bank, progress, a graded attempt and one unplanned material offline.
fn seed_enrichment(root: &std::path::Path, id: &str) {
    let study = root.join(id).join("study");
    let exam = study.join("exam");
    std::fs::create_dir_all(&exam).unwrap();
    std::fs::write(
        exam.join("bank.json"),
        json!({
            "course": id, "version": 1,
            "topics": [{"id": "m1", "title": "M1"}],
            "concepts": [
                {"id": "c1", "topic": "m1", "title": "C1", "variants": []},
                {"id": "c2", "topic": "m1", "title": "C2", "variants": []}
            ]
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        exam.join("progress.json"),
        json!({
            "course": id, "updated": "2026-01-01T12:00:00Z",
            "concepts": {
                "c1": {"box": 1, "lapses": 2, "seen": 1, "confident_error": false,
                       "history": [{"r": 0.4}], "due": "2020-01-01"}
            }
        })
        .to_string(),
    )
    .unwrap();
    let attempts = exam.join("attempts");
    std::fs::create_dir_all(&attempts).unwrap();
    std::fs::write(
        attempts.join("graded.json"),
        json!({
            "id": "graded", "course": id, "mode": "exam", "kind": "exam", "status": "graded",
            "created": "2026-01-01T10:00:00Z", "limit_min": 20, "bank_version": 1,
            "items": [],
            "score": {"pts": 14.5, "max": 20.0, "on20": 14.5, "pending_items": 0}
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        study.join("materials.json"),
        json!({
            "version": 1,
            "files": {"New.pdf": {"size": 10, "first_seen": "2026-01-01T08:00:00Z", "planned": false}},
            "rules": [{"path": "New.pdf", "role": "course", "by": "ai", "why": "test"}],
            "scanned": "2026-01-01T08:00:00Z"
        })
        .to_string(),
    )
    .unwrap();
}

#[tokio::test]
async fn candidates_list_unopened_folders_with_go_shape() {
    let (dir, root) = build_library();
    write(&root, "carrel.json", r#"{"restricted_folders":["SEC"]}"#);
    std::fs::create_dir_all(root.join("Raw")).unwrap();
    std::fs::create_dir_all(root.join("SEC")).unwrap();
    write(&root, "SEC/hidden.pdf", "%PDF");
    for name in [".hidden", "_tool", "node_modules"] {
        std::fs::create_dir_all(root.join(name)).unwrap();
    }

    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/courses/candidates", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let rows = value(&body);
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2, "unexpected candidates: {rows:?}");
    assert_eq!(rows[0]["folder"], "Raw");
    assert_eq!(rows[0]["has_files"], false);
    assert_eq!(rows[0]["restricted"], false);
    // Restricted folders are never opened: has_files is always true.
    assert_eq!(rows[1]["folder"], "SEC");
    assert_eq!(rows[1]["has_files"], true);
    assert_eq!(rows[1]["restricted"], true);
}

#[tokio::test]
async fn post_course_creates_defaults_and_rejects_duplicates() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let payload = r##"{"folder":"New One","title":"New","languages":["fr","en"],
        "primary_language":"fr","color":"#abcdef","mission":{"why":"w","goal":"g","constraints":"c"}}"##;
    let (status, body, _) = request(&router, "POST", "/api/courses", JSON, payload).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let detail = value(&body);
    assert_eq!(detail["id"], "New One");
    assert_eq!(detail["title"], "New");
    assert_eq!(detail["primary_language"], "fr");
    assert_eq!(detail["syllabus"]["modules"], serde_json::json!([]));
    assert!(
        detail["mission"]
            .as_str()
            .is_some_and(|m| m.contains("## Why"))
    );

    let study = root.join("New One").join("study");
    for name in [
        "course.json",
        "mission.md",
        "notes.md",
        "resources.md",
        "syllabus.json",
        "glossary.json",
    ] {
        assert!(study.join(name).is_file(), "missing {name}");
    }
    let glossary = value(&std::fs::read(study.join("glossary.json")).unwrap());
    assert_eq!(glossary["terms"], serde_json::json!([]));
    let stored = value(&std::fs::read(study.join("course.json")).unwrap());
    assert_eq!(stored["title"], "New");
    assert_eq!(stored["short"], "New One");
    assert_eq!(stored["mode"], "materials");
    assert!(stored["created"].as_str().is_some_and(|s| s.contains('T')));
    assert_eq!(stored["materials"], serde_json::json!([]));
    let syllabus = value(&std::fs::read(study.join("syllabus.json")).unwrap());
    assert_eq!(syllabus["modules"], serde_json::json!([]));

    let (status, _, _) = request(&router, "GET", "/api/courses/New%20One", &[], "").await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = request(&router, "POST", "/api/courses", JSON, payload).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let unchanged = value(&std::fs::read(study.join("course.json")).unwrap());
    assert_eq!(unchanged["title"], "New", "duplicate must not overwrite");

    let (status, _, _) = request(
        &router,
        "POST",
        "/api/courses",
        JSON,
        r#"{"folder":"../evil"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!root.parent().unwrap().join("evil").exists());
}

#[tokio::test]
async fn put_course_merges_metadata_and_mission() {
    let (dir, root) = build_library();
    let router = router(app_state(dir.path()));
    let body = r###"{"title":"Renamed","icon":"database","color":"#abcdef",
        "mission":"## Why\nBecause","ignored":"drop me"}"###;
    let (status, response, _) = request(&router, "PUT", "/api/courses/C", JSON, body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let detail = value(&response);
    assert_eq!(detail["title"], "Renamed");
    assert_eq!(detail["icon"], "database");
    assert!(
        detail["mission"]
            .as_str()
            .is_some_and(|m| m.contains("## Why"))
    );

    let course_path = root.join("C").join("study").join("course.json");
    let stored = value(&std::fs::read(&course_path).unwrap());
    assert_eq!(stored["title"], "Renamed");
    assert_eq!(stored["icon"], "database");
    assert!(stored.get("ignored").is_none());
    assert!(stored["updated"].as_str().is_some_and(|s| s.contains('T')));
    let mission = std::fs::read_to_string(root.join("C").join("study").join("mission.md")).unwrap();
    assert!(
        mission.contains("carrel:created="),
        "mission must be stamped"
    );
    assert!(leftover_temps(&root.join("C").join("study")).is_empty());

    for (uri, body) in [
        ("/api/courses/Unknown", r#"{"title":"x"}"#),
        ("/api/courses/C", "{not json"),
        ("/api/courses/C", r#"{"mission":42}"#),
        ("/api/courses/C", r#"{"icon":"not an icon!"}"#),
    ] {
        let (status, _, _) = request(&router, "PUT", uri, JSON, body).await;
        assert!(
            status == StatusCode::NOT_FOUND || status == StatusCode::BAD_REQUEST,
            "{uri} {body}: {status}"
        );
    }
}

#[tokio::test]
async fn put_file_role_updates_materials_json_under_lock() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"rules":[{"path":"TP.pdf","role":"notes","by":"auto","why":""}],
            "files":{"TP.pdf":{"size":4,"first_seen":"2026-01-01T00:00:00Z","planned":false}},
            "scanned":"2026-01-01T00:00:00Z"}"#,
    );
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/files/role",
        JSON,
        r#"{"path":"./TP.pdf","role":"exercise"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let overview = value(&body);
    assert_eq!(overview["files"][0]["path"], "TP.pdf");
    assert_eq!(overview["files"][0]["role"], "exercise");
    assert_eq!(overview["files"][0]["by"], "learner");
    let state = value(&std::fs::read(root.join("C").join("study").join("materials.json")).unwrap());
    // Go keeps the existing `auto` rule and adds a separate `learner` rule.
    let rules = state["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 2, "rules: {rules:?}");
    let learner = rules
        .iter()
        .find(|rule| rule["by"] == "learner")
        .expect("learner rule");
    assert_eq!(learner["path"], "TP.pdf");
    assert_eq!(learner["role"], "exercise");
    assert!(learner["at"].as_str().is_some_and(|s| s.contains('T')));

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/files/role",
        JSON,
        r#"{"path":"TP.pdf","role":""}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let overview = value(&body);
    assert_eq!(overview["files"][0]["role"], "notes");
    assert_eq!(overview["files"][0]["by"], "auto");
    let state = value(&std::fs::read(root.join("C").join("study").join("materials.json")).unwrap());
    // Removing the learner rule leaves the original `auto` rule in place.
    let rules = state["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["by"], "auto");
    assert_eq!(rules[0]["role"], "notes");

    for payload in [
        r#"{"path":"TP.pdf","role":"bogus"}"#,
        r#"{"path":"../secret","role":"notes"}"#,
    ] {
        let (status, _, _) =
            request(&router, "PUT", "/api/courses/C/files/role", JSON, payload).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{payload}");
    }
    assert!(leftover_temps(&root.join("C").join("study")).is_empty());
}

#[tokio::test]
async fn post_digests_queues_only_pdfs_without_a_digest() {
    let (dir, root) = build_library();
    let store = JobStore::default();
    let router = router_with_store(app_state(dir.path()), store);
    let (status, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let ids = value(&body)["jobs"].as_array().unwrap().clone();
    assert_eq!(ids.len(), 1);
    let id = ids[0].as_str().unwrap();
    let (status, body, _) = request(&router, "GET", &format!("/api/jobs/{id}"), &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let job = value(&body);
    assert_eq!(job["type"], "materials.digest");
    assert_eq!(job["course"], "C");
    assert_eq!(job["params"]["file"], "notes.pdf");
    assert_eq!(job["title"], "Preparing course file: notes.pdf");
    assert_eq!(job["status"], "queued");

    // Go's ensureDigests reuses the active job for this file instead of adding one.
    let (status, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(value(&body)["jobs"], serde_json::json!([id]));
    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let jobs = value(&body);
    assert_eq!(
        jobs.as_array().unwrap().len(),
        1,
        "digest job duplicated: {jobs}"
    );
    assert_eq!(jobs[0]["id"], serde_json::json!(id));

    // No provider and no PDF extractor ran: no fake digest was written.
    assert!(!root.join("C").join("study").join("digest").exists());

    let (status, _, _) = request(&router, "POST", "/api/courses/Unknown/digests", JSON, "{}").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn post_digests_reuses_running_job_but_not_a_failed_one() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    let router = router_with_store(app_state(dir.path()), store.clone());
    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    let id = value(&body)["jobs"][0].as_str().unwrap().to_owned();
    store
        .update(&id, |job| job.status = carrel_rs::jobs::JobStatus::Running)
        .unwrap();

    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(value(&body)["jobs"], serde_json::json!([id]));

    // A failed job is not active, so a manual retry must enqueue a new one.
    store
        .update(&id, |job| job.status = carrel_rs::jobs::JobStatus::Failed)
        .unwrap();
    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    let retry = value(&body)["jobs"][0].as_str().unwrap().to_owned();
    assert_ne!(retry, id);
    let (_, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(value(&body).as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn post_digests_reuses_and_retries_past_the_list_cap() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    let router = router_with_store(app_state(dir.path()), store.clone());
    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    let id = value(&body)["jobs"][0].as_str().unwrap().to_owned();

    for _ in 0..100 {
        let (status, _, _) = request(
            &router,
            "POST",
            "/api/jobs",
            JSON,
            r#"{"type":"lesson.create","course":"C"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(store.list().len(), 100);

    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(value(&body)["jobs"], json!([id]));

    store
        .update(&id, |job| job.status = carrel_rs::jobs::JobStatus::Failed)
        .unwrap();
    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    let retry = value(&body)["jobs"][0].as_str().unwrap().to_owned();
    assert_ne!(retry, id);
    assert!(store.list().iter().any(|job| job.id == retry));
}

#[tokio::test]
async fn post_digests_skips_restricted_and_sources_courses() {
    let (dir, root) = build_library();
    write(&root, "carrel.json", r#"{"restricted_folders":["C"]}"#);
    let router1 = router(app_state(dir.path()));
    let (status, body, _) = request(&router1, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["jobs"], serde_json::json!([]));

    let (dir2, root2) = build_library();
    let mut course: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root2.join("C/study/course.json")).unwrap()).unwrap();
    course["mode"] = serde_json::json!("sources");
    std::fs::write(
        root2.join("C/study/course.json"),
        serde_json::to_string(&course).unwrap(),
    )
    .unwrap();
    let router2 = router(app_state(dir2.path()));
    let (status, body, _) = request(&router2, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["jobs"], serde_json::json!([]));
}

#[tokio::test]
async fn post_digests_manual_retry_ignores_recent_automatic_failure() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    let router = router_with_store(app_state(dir.path()), store.clone());
    let (_, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    let id = value(&body)["jobs"][0].as_str().unwrap().to_owned();
    store
        .update(&id, |job| {
            job.status = carrel_rs::jobs::JobStatus::Failed;
            job.created = "2099-01-01T00:00:00Z".into();
        })
        .unwrap();

    // The watcher suppresses a recent failure; a manual request must still retry.
    let (status, body, _) = request(&router, "POST", "/api/courses/C/digests", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let retry = value(&body)["jobs"][0].as_str().unwrap().to_owned();
    assert_ne!(retry, id);
    assert_eq!(store.list().len(), 2);
}

#[tokio::test]
async fn icon_and_polish_enqueue_fast_jobs_without_running_a_provider() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/icons/generate",
        JSON,
        r#"{"title":"Algebra","short":"ALG","prompt":"triangle","course_id":"C"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["type"], "icon.generate");
    assert_eq!(job["title"], "Generating course icon: Algebra");
    assert_eq!(job["course"], "C");
    assert_eq!(job["params"]["title"], "Algebra");
    assert_eq!(job["params"]["short"], "ALG");
    assert_eq!(job["params"]["prompt"], "triangle");
    assert_eq!(job["status"], "queued");

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/ai/polish",
        JSON,
        r#"{"text":"Je mange .","kind":"mission","lang":"fr","course_id":"C"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["type"], "text.polish");
    assert_eq!(job["title"], "Polishing text");
    assert_eq!(job["params"]["text"], "Je mange .");
    assert_eq!(job["params"]["kind"], "mission");
    assert_eq!(job["params"]["lang"], "fr");
    // The text is not rewritten: execution is left to the unported AI path.
    assert!(job.get("result").is_none());

    for (uri, body) in [
        ("/api/icons/generate", r#"{"title":""}"#),
        ("/api/ai/polish", r#"{"text":""}"#),
        (
            "/api/icons/generate",
            r#"{"title":"x","course_id":"../evil"}"#,
        ),
    ] {
        let (status, _, _) = request(&router, "POST", uri, JSON, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} {body}");
    }
    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body).as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn post_course_response_equals_enriched_get_detail() {
    let (dir, root) = build_library();
    seed_enrichment(&root, "c1");
    let router = router(app_state(dir.path()));
    let (status, posted, _) = request(
        &router,
        "POST",
        "/api/courses",
        JSON,
        r#"{"folder":"c1","title":"Seeded"}"#,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&posted)
    );
    let (status, fetched, _) = request(&router, "GET", "/api/courses/c1", &[], "").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&fetched)
    );
    assert_eq!(value(&posted), value(&fetched));
    let detail = value(&fetched);
    assert_eq!(detail["stats"]["concepts"], 2);
    assert_eq!(detail["stats"]["due"], 1);
    assert!(!detail["weak_concepts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn put_course_response_equals_enriched_get_detail() {
    let (dir, root) = build_library();
    seed_enrichment(&root, "C");
    let router = router(app_state(dir.path()));
    let (status, updated, _) = request(
        &router,
        "PUT",
        "/api/courses/C",
        JSON,
        r#"{"title":"Renamed"}"#,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&updated)
    );
    let (status, fetched, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&fetched)
    );
    assert_eq!(value(&updated), value(&fetched));
    let detail = value(&fetched);
    assert_eq!(detail["title"], "Renamed");
    assert_eq!(detail["stats"]["due"], 1);
    assert_eq!(detail["stats"]["last_score"].as_f64(), Some(14.5));
    assert!(!detail["weak_concepts"].as_array().unwrap().is_empty());
    assert_eq!(detail["new_materials"], 1);
}

#[tokio::test]
async fn post_course_publishes_changed_course_event() {
    let (dir, _) = build_library();
    let events = Arc::new(api::event_hub::EventHub::default());
    let router = router_with_events(app_state(dir.path()), events.clone());
    let mut rx = events.subscribe();

    let (status, _, _) = request(
        &router,
        "POST",
        "/api/courses",
        JSON,
        r#"{"folder":"New One","title":"New"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let mut changed = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        let event: serde_json::Value = serde_json::from_str(&raw).unwrap();
        if event["type"] == "changed" {
            changed.push(event);
        }
    }
    assert_eq!(
        changed,
        vec![json!({"type": "changed", "course": "New One", "what": "course"})]
    );
}

#[tokio::test]
async fn put_course_publishes_changed_course_event() {
    let (dir, _) = build_library();
    let events = Arc::new(api::event_hub::EventHub::default());
    let router = router_with_events(app_state(dir.path()), events.clone());
    let mut rx = events.subscribe();

    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C",
        JSON,
        r#"{"title":"Renamed"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let mut changed = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        let event: serde_json::Value = serde_json::from_str(&raw).unwrap();
        if event["type"] == "changed" {
            changed.push(event);
        }
    }
    assert_eq!(
        changed,
        vec![json!({"type": "changed", "course": "C", "what": "course"})]
    );
}

#[tokio::test]
async fn files_classify_reuses_an_active_job_past_the_list_cap() {
    let (dir, root) = build_library();
    write(&root, "C/planning.pdf", "course");
    write(
        &root,
        "C/study/materials.json",
        r#"{"version":1,"files":{"planning.pdf":{"size":6,"first_seen":"t","planned":true}},"rules":[],"scanned":"t"}"#,
    );
    let store = JobStore::default();
    let router = router_with_store(app_state(dir.path()), store.clone());

    // The active classify job is oldest; 100 newer jobs push it past list()'s cap.
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"materials.classify","course":"C"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let active = value(&body)["id"].as_str().unwrap().to_owned();
    assert_eq!(store.list()[0].id, active);

    for _ in 0..100 {
        let (status, _, _) = request(
            &router,
            "POST",
            "/api/jobs",
            JSON,
            r#"{"type":"lesson.create","course":"C"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let listed = store.list();
    assert_eq!(listed.len(), 100);
    assert!(listed.iter().all(|job| job.kind == "lesson.create"));

    // planning.pdf has an auto role, so /files plans a classify job that must
    // reuse the active one even though it sits beyond the 100-job window.
    let (status, _, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let after = store.list();
    assert_eq!(after.len(), 100, "a duplicate classify job was queued");
    assert!(after.iter().all(|job| job.kind == "lesson.create"));
}
