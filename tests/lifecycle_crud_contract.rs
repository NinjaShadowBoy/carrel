mod support;

use axum::http::StatusCode;
use carrel_rs::{api::jobs::JobStore, model, tutor};
use serde_json::{Value, json};
use std::sync::Arc;
use support::*;
use tempfile::TempDir;

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

fn parse_json(body: &[u8]) -> Value {
    serde_json::from_slice(body).expect("valid json response")
}

#[tokio::test]
async fn course_rename_delete_dependents_and_idempotency() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let router = router(app_state(&root));

    let create_body = json!({
        "folder": "Other",
        "title": "Other Course",
        "short": "OTH",
        "color": "#2E6BD6",
        "languages": ["en"],
        "primary_language": "en",
        "mode": "materials",
        "mission": {"why": "w", "goal": "g", "constraints": "c"},
        "plan_now": false
    })
    .to_string();
    let (status, _, _) = request(&router, "POST", "/api/courses", JSON, &create_body).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = request(
        &router,
        "POST",
        "/api/courses/Other/lessons",
        JSON,
        r##"{"title":"First Lesson","module":"m1","markdown":"# First\nBody\n"}"##,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Case-only collision rename on C -> "other" must fail with 409 CASE_COLLISION
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C",
        JSON,
        r#"{"folder":"other"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "CASE_COLLISION");

    // Valid rename C -> "RenamedCourse"
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C",
        JSON,
        r#"{"folder":"RenamedCourse","title":"Renamed"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let detail = parse_json(&body);
    assert_eq!(detail["id"], "RenamedCourse");
    assert_eq!(detail["title"], "Renamed");
    assert!(!root.join("C").exists());
    assert!(root.join("RenamedCourse/notes.pdf").is_file());

    // Delete without force returns 409 HAS_DEPENDENTS
    let (status, body, _) = request(&router, "DELETE", "/api/courses/RenamedCourse", &[], "").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "HAS_DEPENDENTS");

    // Delete with force=true removes study/ but keeps raw notes.pdf
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/RenamedCourse?force=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let del = parse_json(&body);
    assert_eq!(del["ok"], true);
    assert!(del.get("undo_token").is_none());
    assert!(!root.join("RenamedCourse/study").exists());
    assert!(root.join("RenamedCourse/notes.pdf").is_file());

    // Second delete is idempotent
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/RenamedCourse?force=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["already_deleted"], true);

    // Delete "Other" with delete_folder=true removes folder completely
    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/courses/Other?force=true&delete_folder=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!root.join("Other").exists());
}

#[tokio::test]
async fn lesson_module_move_rename_and_cascade_delete() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    std::fs::write(
        root.join("C/study/glossary.json"),
        r#"{"terms":[{"id":"t1","term":"Alpha","definition":"Def","lessons":["0001-a"]}]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("C/study/skipped.json"),
        r#"{"lessons":["0001-a"]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("C/study/exam/bank.json"),
        r#"{"course":"C","version":1,"topics":[{"id":"m1","title":"M1"}],"concepts":[{"id":"c1","topic":"m1","title":"C1","lessons":["0001-a"],"variants":[]}]}"#,
    )
    .unwrap();

    let events = Arc::new(carrel_rs::api::event_hub::EventHub::default());
    let store = JobStore::default();
    let executor: Arc<dyn carrel_rs::api::jobs::JobExecutor> =
        Arc::new(carrel_rs::api::jobs::InProcessExecutor {
            store: store.clone(),
            events: events.clone(),
        });
    let router = carrel_rs::api::app_with_job_parts(
        app_state(&root),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web/dist"),
        events,
        store.clone(),
        executor,
    );

    // Create a lesson in m2
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/courses/C/lessons",
        JSON,
        r##"{"title":"Two-Phase Commit","module":"m2","markdown":"# 2PC\n\nBody\n"}"##,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let new_lid = parse_json(&body)["meta"]["id"].as_str().unwrap().to_owned();

    // Update lesson module from m2 -> m3 updates syllabus.json placement
    let (status, _, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/lessons/{new_lid}"),
        JSON,
        r#"{"module":"m3"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let syl: Value =
        serde_json::from_slice(&std::fs::read(root.join("C/study/syllabus.json")).unwrap())
            .unwrap();
    let modules = syl["modules"].as_array().unwrap();
    let m2_has = modules
        .iter()
        .find(|m| m["id"] == "m2")
        .and_then(|m| m["lessons"].as_array())
        .is_some_and(|ls| ls.iter().any(|l| l["id"] == new_lid));
    let m3_has = modules
        .iter()
        .find(|m| m["id"] == "m3")
        .and_then(|m| m["lessons"].as_array())
        .is_some_and(|ls| ls.iter().any(|l| l["id"] == new_lid));
    assert!(!m2_has, "lesson must leave old module m2");
    assert!(m3_has, "lesson must move into new module m3");

    // Seed active job + tutor session for the moved lesson, then delete module m3
    let mut active_job = carrel_rs::api::jobs::Job::new(
        "lesson.create",
        "C",
        "Writing lesson",
        serde_json::Map::from_iter([("lesson".into(), Value::String(new_lid.clone()))]),
    );
    active_job.id = "j-mod-del".into();
    active_job.status = carrel_rs::jobs::JobStatus::Running;
    store.insert(active_job);
    let tkey = tutor::key(&root.canonicalize().unwrap().join("C"), &new_lid);
    tutor::put(
        &tkey,
        &model::TutorSession {
            provider: "claude".into(),
            id: "s-del".into(),
            stamp: "st".into(),
            turns: 1,
            started: "2026-12-01T00:00:00Z".into(),
            updated: "2026-12-01T00:00:00Z".into(),
        },
    )
    .unwrap();

    // Deleting m3 without force returns 409 HAS_DEPENDENTS
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/syllabus/modules/m3",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "HAS_DEPENDENTS");

    // Deleting m3 with force cancels active lesson job and deletes tutor session
    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/syllabus/modules/m3?force=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        store.get("j-mod-del").unwrap().status,
        carrel_rs::jobs::JobStatus::Cancelled
    );
    assert_eq!(tutor::get(&tkey).unwrap(), None);
    assert!(!root.join(format!("C/study/lessons/{new_lid}")).exists());

    // Rename 0001-a -> 0001-alpha rewrites references
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/lessons/0001-a",
        JSON,
        r##"{"new_id":"0001-alpha","title":"Alpha Lesson","markdown":"# Alpha\n\nUpdated.\n"}"##,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["meta"]["id"], "0001-alpha");
    assert!(
        std::fs::read_to_string(root.join("C/study/glossary.json"))
            .unwrap()
            .contains("0001-alpha")
    );

    // Delete 0001-alpha without force returns 409 HAS_DEPENDENTS
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/lessons/0001-alpha",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "HAS_DEPENDENTS");

    // Force delete removes lesson and creates pre-delete backup in .carrel-backups/
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/lessons/0001-alpha?force=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);
    assert!(!root.join("C/study/lessons/0001-alpha").exists());
    assert!(root.join("C/study/.carrel-backups").is_dir());

    // Repeat delete is idempotent
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/lessons/0001-alpha",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["already_deleted"], true);
}

#[tokio::test]
async fn glossary_clear_lessons_records_reference_and_direct_deletes() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let router = router(app_state(&root));

    // Create glossary term linked to lesson 0001-a
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/courses/C/glossary/terms",
        JSON,
        r#"{"term":"Consensus","definition":"Agreement","lessons":["0001-a"]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let tid = parse_json(&body)["id"].as_str().unwrap().to_owned();

    // PUT with lessons: [] must clear lessons instead of ignoring empty array
    let (status, body, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/glossary/terms/{tid}"),
        JSON,
        r#"{"lessons":[]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["lessons"], json!([]));

    // Delete glossary term creates backup and is idempotent
    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/glossary/terms/{tid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(parse_json(&body).get("undo_token").is_none());
    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/glossary/terms/{tid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["already_deleted"], true);

    // Records CRUD
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/courses/C/records",
        JSON,
        r#"{"title":"Midterm Notes","markdown":"Key ideas"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rid = parse_json(&body)["id"].as_str().unwrap().to_owned();
    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/records/{rid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Reference sheet CRUD
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/courses/C/reference",
        JSON,
        r##"{"title":"Cheat Sheet","lang":"en","markdown":"# Cheat\n"}"##,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let slug = parse_json(&body)["slug"].as_str().unwrap().to_owned();
    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/reference/{slug}?lang=en"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Removed /api/undo endpoint returns 404
    let (status, _, _) = request(&router, "POST", "/api/undo/any-token", JSON, "{}").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn library_switch_validates_target_before_cancelling_jobs() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let events = Arc::new(carrel_rs::api::event_hub::EventHub::default());
    let store = JobStore::default();
    let executor: Arc<dyn carrel_rs::api::jobs::JobExecutor> =
        Arc::new(carrel_rs::api::jobs::InProcessExecutor {
            store: store.clone(),
            events: events.clone(),
        });
    let router = carrel_rs::api::app_with_job_parts(
        app_state(&root),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web/dist"),
        events,
        store.clone(),
        executor,
    );

    let mut job =
        carrel_rs::api::jobs::Job::new("course.plan", "C", "Planning", serde_json::Map::new());
    job.id = "j-keep-alive".into();
    job.status = carrel_rs::jobs::JobStatus::Running;
    store.insert(job);

    // Without force -> 409 HAS_DEPENDENTS
    let missing = root.join("does-not-exist");
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": missing, "create": false}).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "HAS_DEPENDENTS");
    assert_eq!(
        store.get("j-keep-alive").unwrap().status,
        carrel_rs::jobs::JobStatus::Running
    );

    // With force=true against an invalid target -> fails WITHOUT killing active job!
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": missing, "create": false, "force": true}).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        store.get("j-keep-alive").unwrap().status,
        carrel_rs::jobs::JobStatus::Running,
        "invalid target library must not cancel active jobs"
    );

    // Valid target with force=true switches AND cancels active job
    let next = TempDir::new().unwrap();
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": next.path(), "create": false, "force": true}).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        store.get("j-keep-alive").unwrap().status,
        carrel_rs::jobs::JobStatus::Cancelled
    );
}
