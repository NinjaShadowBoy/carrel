mod support;

use axum::http::{StatusCode, header};
use carrel_rs::{
    api::jobs::JobStore,
    api::listener,
    app::AppState,
    config::Config,
    doctor,
    fsutil::{self, FsError},
    lock::{LibraryLock, LibraryLockError},
    schema,
    trash::{self, RestoreOp, UndoManifest},
};
use serde_json::{Value, json};
use support::*;
use tempfile::TempDir;

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

fn parse_json(body: &[u8]) -> Value {
    serde_json::from_slice(body).expect("valid json")
}

fn etag_of(headers: &axum::http::HeaderMap) -> String {
    headers
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .expect("ETag present")
        .to_owned()
}

#[tokio::test]
async fn multi_client_concurrent_edit_409() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let state = app_state(&root);
    let router = router(state);

    // Both Tab A and Tab B read the same course & lesson
    let (s, _, h_course) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let course_etag = etag_of(&h_course);

    let (s, _, h_lesson) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let lesson_etag = etag_of(&h_lesson);

    // Tab A updates course with matching ETag -> succeeds
    let (s, _, h_new) = request(
        &router,
        "PUT",
        "/api/courses/C",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &course_etag),
        ],
        r#"{"title":"Tab A Title"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let fresh_course_etag = etag_of(&h_new);
    assert_ne!(fresh_course_etag, course_etag);

    // Tab B tries to save using stale ETag -> 409 STALE_VERSION with current_etag & hint
    let (s, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &course_etag),
        ],
        r#"{"title":"Tab B Stale"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let err = parse_json(&body);
    assert_eq!(err["code"], "STALE_VERSION");
    assert_eq!(err["current_etag"], fresh_course_etag);
    assert!(err["hint"].as_str().is_some_and(|h| !h.is_empty()));

    // Verify Tab A's edit was NOT silently overwritten
    let (_, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(parse_json(&body)["title"], "Tab A Title");

    // Tab B refreshes using current_etag and retries -> succeeds
    let (s, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &fresh_course_etag),
        ],
        r#"{"title":"Tab B Merged"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&body)["title"], "Tab B Merged");

    // Same concurrency check on lesson edits
    let (s, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C/lessons/0001-a",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &lesson_etag),
        ],
        r##"{"markdown":"# A\nTab A edit.\n"}"##,
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/lessons/0001-a",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &lesson_etag),
        ],
        r##"{"markdown":"# A\nTab B stale edit.\n"}"##,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "STALE_VERSION");

    // Same concurrency check on settings
    let (_, _, h_app) = request(&router, "GET", "/api/app", &[], "").await;
    let app_etag = etag_of(&h_app);
    let (s, _, _) = request(
        &router,
        "PUT",
        "/api/app/settings",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &app_etag),
        ],
        r#"{"theme":"dark"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, body, _) = request(
        &router,
        "PUT",
        "/api/app/settings",
        &[
            ("Content-Type", "application/json"),
            ("If-Match", &app_etag),
        ],
        r#"{"theme":"light"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "STALE_VERSION");
}

#[tokio::test]
async fn external_drift_detection_and_repair() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    std::fs::create_dir_all(root.join("C/study/digest")).unwrap();
    std::fs::write(root.join("C/study/digest/notes.pdf.md"), "# Notes\n").unwrap();
    std::fs::write(
        root.join("C/study/digest/index.json"),
        r#"{"files":{"notes.pdf":{"sha256":"abc","size":4,"pages":1}}}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("C/study/materials.json"),
        r#"{"version":1,"rules":[],"files":{"notes.pdf":{"size":4,"mtime":"t","first_seen":"t","planned":true}},"scanned":"t"}"#,
    )
    .unwrap();

    let state = app_state(&root);
    let router = router(state);

    // Externally delete notes.pdf and lesson 0001-a while server is running
    std::fs::remove_file(root.join("C/notes.pdf")).unwrap();
    std::fs::remove_dir_all(root.join("C/study/lessons/0001-a")).unwrap();

    // Reading course & missing lesson must not panic
    let (s, _, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // GET /files surfaces notes.pdf in missing_files
    let (s, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let files = parse_json(&body);
    assert_eq!(files["missing_files"], json!(["notes.pdf"]));

    // POST /repair cleans up stale digest and materials entries
    let (s, body, _) = request(&router, "POST", "/api/courses/C/repair", JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let rep = parse_json(&body);
    assert_eq!(rep["removed_digests"], json!(["notes.pdf"]));
    assert!(!root.join("C/study/digest/notes.pdf.md").exists());

    let (s, body, _) = request(&router, "GET", "/api/courses/C/files", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let after = parse_json(&body);
    assert!(
        after["missing_files"].is_null()
            || after["missing_files"]
                .as_array()
                .is_some_and(|a| a.is_empty())
    );
}

#[tokio::test]
async fn unavailable_library_returns_503() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let parent = TempDir::new().unwrap();
    let lib = parent.path().join("removable-drive-lib");
    std::fs::create_dir_all(&lib).unwrap();

    let state = AppState::new(&lib, "test").unwrap();
    let router = router(state);

    // Remove the library directory externally
    std::fs::remove_dir_all(&lib).unwrap();

    // GET /api/app stays reachable and reports library_status == "unavailable"
    let (s, body, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&body)["library_status"], "unavailable");

    // Library-dependent route answers 503 LIBRARY_UNAVAILABLE with hint
    let (s, body, _) = request(&router, "GET", "/api/courses", &[], "").await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    let err = parse_json(&body);
    assert_eq!(err["code"], "LIBRARY_UNAVAILABLE");
    assert!(err["hint"].as_str().is_some_and(|h| !h.is_empty()));
}

#[test]
fn schema_migration_and_downgrade_rejection() {
    let dir = TempDir::new().unwrap();

    // Legacy v0 file (no schema_version) -> backed up & migrated to v1
    let legacy = dir.path().join("course.json");
    std::fs::write(&legacy, r#"{"title":"Legacy"}"#).unwrap();
    let migrated = schema::load_checked_json(&legacy, true)
        .unwrap()
        .expect("document loaded");
    assert_eq!(migrated["schema_version"], schema::CURRENT_SCHEMA_VERSION);
    let backups: Vec<_> = std::fs::read_dir(dir.path().join(".carrel-backups"))
        .unwrap()
        .flatten()
        .collect();
    assert!(!backups.is_empty(), "backup created before migration");

    // Future v99 file -> rejected with SchemaTooNew and left untouched on disk
    let future = dir.path().join("future.json");
    let raw = r#"{"schema_version":99,"title":"From Future"}"#;
    std::fs::write(&future, raw).unwrap();
    let err = schema::load_checked_json(&future, true).unwrap_err();
    assert!(matches!(
        err,
        FsError::NewerSchema {
            found: 99,
            supported: 1,
            ..
        }
    ));
    assert_eq!(std::fs::read_to_string(&future).unwrap(), raw);
}

#[tokio::test]
async fn corrupt_json_backup_and_recovery() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;

    // Write corrupt config.json -> Config::load recovers cleanly & backs up bad file
    std::fs::write(cfg.path().join("config.json"), "{ this is not valid json").unwrap();
    let loaded = Config::load();
    assert_eq!(loaded.settings["theme"], "system");
    let cfg_backups: Vec<_> = std::fs::read_dir(cfg.path().join(".carrel-backups"))
        .unwrap()
        .flatten()
        .collect();
    assert!(!cfg_backups.is_empty(), "corrupt config.json backed up");

    // Write corrupt jobs/store.json -> JobStore::open recovers cleanly & backs up bad file
    let jobs_dir = cfg.path().join("jobs");
    std::fs::create_dir_all(&jobs_dir).unwrap();
    let jobs_file = jobs_dir.join("store.json");
    std::fs::write(&jobs_file, "{ broken").unwrap();
    let store = JobStore::open(&jobs_file);
    assert!(store.list().is_empty());
    let job_backups: Vec<_> = std::fs::read_dir(jobs_dir.join(".carrel-backups"))
        .unwrap()
        .flatten()
        .collect();
    assert!(!job_backups.is_empty(), "corrupt jobs/store.json backed up");
}

#[tokio::test]
async fn windows_and_path_edge_cases() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let state = app_state(&root);
    let router = router(state);

    // Windows reserved device names, trailing dot/space, overly long names
    for bad in [
        "CON",
        "nul",
        "COM1.txt",
        "LPT9",
        "trailing.",
        "trailing ",
        "..",
    ] {
        assert!(!fsutil::valid_name(bad), "{bad:?} must be rejected");
    }
    let too_long = "a".repeat(250);
    assert!(!fsutil::valid_name(&too_long));

    // API rejects reserved course folder name with 400
    let (s, _, _) = request(
        &router,
        "POST",
        "/api/courses",
        JSON,
        r##"{"folder":"CON","title":"Bad","color":"#2E6BD6","languages":["en"],"primary_language":"en","mode":"materials","mission":{"why":"w","goal":"g","constraints":"c"},"plan_now":false}"##,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Case-insensitive collision on course creation ("c" collides with "C")
    let (s, body, _) = request(
        &router,
        "POST",
        "/api/courses",
        JSON,
        r##"{"folder":"c","title":"Lower C","color":"#2E6BD6","languages":["en"],"primary_language":"en","mode":"materials","mission":{"why":"w","goal":"g","constraints":"c"},"plan_now":false}"##,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "CASE_COLLISION");

    // Path traversal via safe_join rejected
    assert!(matches!(
        fsutil::safe_join(&root, "../outside.txt"),
        Err(FsError::UnsafePath)
    ));

    // Stale temp file cleanup
    let stale = root.join(".carrel-old.tmp");
    std::fs::write(&stale, "half-written").unwrap();
    let removed = fsutil::cleanup_stale_temps(&root);
    assert!(removed >= 1);
    assert!(!stale.exists());
}

#[tokio::test]
async fn single_instance_lock_and_atomic_switch() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let lib_a = TempDir::new().unwrap();
    let lib_b = TempDir::new().unwrap();

    // Hold an external lock on lib_b
    let ext_lock = LibraryLock::acquire(lib_b.path(), 4599, "0.2.0").unwrap();
    let second = LibraryLock::acquire(lib_b.path(), 4600, "0.2.0");
    assert!(matches!(
        second,
        Err(LibraryLockError::AlreadyLocked { .. })
    ));

    // Open AppState on lib_a, acquire lock
    let state = AppState::new(lib_a.path(), "test").unwrap();
    state.enable_instance_lock(4517).unwrap();

    // Attempting to switch to locked lib_b fails AND keeps lib_a open & locked
    let err = state.set_library(&lib_b.path().to_string_lossy(), false);
    assert!(matches!(err, Err(FsError::Locked { .. })));
    assert_eq!(
        std::fs::canonicalize(state.library_root_display()).unwrap(),
        lib_a.path().canonicalize().unwrap()
    );

    // Release external lock on lib_b -> switching now succeeds atomically and frees lib_a
    drop(ext_lock);
    state
        .set_library(&lib_b.path().to_string_lossy(), false)
        .unwrap();
    let lib_b_canon = lib_b
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(state.library_root_display(), lib_b_canon);
    // lib_a can now be locked by another instance
    let a_lock = LibraryLock::acquire(lib_a.path(), 4518, "0.2.0").unwrap();
    drop(a_lock);
}

#[tokio::test]
async fn port_in_use_fallback() {
    let holder = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let busy_port = holder.local_addr().unwrap().port();

    let (listener, chosen_port) = listener::bind_loopback_with_fallback(busy_port)
        .await
        .expect("fallback port binding must succeed");
    assert_ne!(chosen_port, busy_port);
    assert_eq!(listener.local_addr().unwrap().port(), chosen_port);
    drop(listener);
    drop(holder);
}

#[tokio::test]
async fn fault_injection_crash_recovery() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    // 1. Interrupted delete ("staging") -> must roll back and restore file
    let staged_root = trash::staged_root(root);
    let e_staging = staged_root.join("u-crash-staging");
    std::fs::create_dir_all(e_staging.join("payload")).unwrap();
    std::fs::write(e_staging.join("payload/move-1"), "precious data").unwrap();
    fsutil::write_json_atomic(
        &e_staging.join("meta.json"),
        &UndoManifest {
            schema_version: schema::CURRENT_SCHEMA_VERSION,
            token: "u-crash-staging".into(),
            scope: "library".into(),
            kind: "record".into(),
            course: "C".into(),
            target_id: "r1".into(),
            label: "R1".into(),
            created: "2026-11-26T00:00:00Z".into(),
            expires_at: 9_999_999_999,
            state: "staging".into(),
            ops: vec![RestoreOp::MoveBack {
                slot: "move-1".into(),
                orig_rel: "C/study/records/r1.md".into(),
            }],
            changed_events: Vec::new(),
        },
    )
    .unwrap();

    // 2. Interrupted undo ("restoring") -> must complete restoration
    let e_restoring = staged_root.join("u-crash-restoring");
    std::fs::create_dir_all(e_restoring.join("payload")).unwrap();
    std::fs::write(e_restoring.join("payload/move-1"), "restored data").unwrap();
    fsutil::write_json_atomic(
        &e_restoring.join("meta.json"),
        &UndoManifest {
            schema_version: schema::CURRENT_SCHEMA_VERSION,
            token: "u-crash-restoring".into(),
            scope: "library".into(),
            kind: "record".into(),
            course: "C".into(),
            target_id: "r2".into(),
            label: "R2".into(),
            created: "2026-11-26T00:00:00Z".into(),
            expires_at: 9_999_999_999,
            state: "restoring".into(),
            ops: vec![RestoreOp::MoveBack {
                slot: "move-1".into(),
                orig_rel: "C/study/records/r2.md".into(),
            }],
            changed_events: Vec::new(),
        },
    )
    .unwrap();

    // 3. Committed delete ("staged") -> finalized on next startup
    let e_staged = staged_root.join("u-crash-staged");
    std::fs::create_dir_all(e_staged.join("payload")).unwrap();
    std::fs::write(e_staged.join("payload/move-1"), "deleted data").unwrap();
    fsutil::write_json_atomic(
        &e_staged.join("meta.json"),
        &UndoManifest {
            schema_version: schema::CURRENT_SCHEMA_VERSION,
            token: "u-crash-staged".into(),
            scope: "library".into(),
            kind: "record".into(),
            course: "C".into(),
            target_id: "r3".into(),
            label: "R3".into(),
            created: "2026-11-26T00:00:00Z".into(),
            expires_at: 9_999_999_999,
            state: "staged".into(),
            ops: vec![RestoreOp::MoveBack {
                slot: "move-1".into(),
                orig_rel: "C/study/records/r3.md".into(),
            }],
            changed_events: Vec::new(),
        },
    )
    .unwrap();

    let report = trash::reconcile(root, true);
    assert_eq!(report.rolled_back, 1);
    assert_eq!(report.restored, 1);
    assert_eq!(report.finalized, 1);
    assert_eq!(
        std::fs::read_to_string(root.join("C/study/records/r1.md")).unwrap(),
        "precious data"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("C/study/records/r2.md")).unwrap(),
        "restored data"
    );
    assert!(!root.join("C/study/records/r3.md").exists());
    assert_eq!(trash::count_pending(root), 0);

    // 4. Persisted active jobs recover as failed ("app restarted")
    let jobs_dir = cfg.path().join("jobs");
    std::fs::create_dir_all(&jobs_dir).unwrap();
    std::fs::write(
        jobs_dir.join("store.json"),
        json!({
            "schema_version": 1,
            "jobs": [
                {
                    "id": "j-running",
                    "type": "course.plan",
                    "course": "C",
                    "params": {},
                    "title": "Planning",
                    "status": "running",
                    "created": "2026-11-26T00:00:00Z",
                    "provider": "claude",
                    "model": "sonnet"
                },
                {
                    "id": "j-done",
                    "type": "course.plan",
                    "course": "C",
                    "params": {},
                    "title": "Done",
                    "status": "done",
                    "created": "2026-11-26T00:00:00Z",
                    "provider": "claude",
                    "model": "sonnet"
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let recovered = JobStore::open(jobs_dir.join("store.json"));
    let running = recovered.get("j-running").expect("recovered job present");
    assert_eq!(running.status, "failed");
    assert_eq!(running.error.as_deref(), Some("app restarted"));
    assert_eq!(recovered.get("j-done").unwrap().status, "done");
}

#[tokio::test]
async fn doctor_live_health_reports_storage_and_locks() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let _lock = LibraryLock::acquire(&root, 4517, "0.2.0").unwrap();
    let report = doctor::render_live_for(
        cfg.path(),
        Some(&root),
        "carrel.jsonl",
        "0.2.0",
        "windows",
        "x86_64",
    );
    assert!(report.contains("Schemas:"));
    assert!(report.contains("Lock:"));
    assert!(report.contains("LOCKED by PID"));
    assert!(report.contains("Staged:"));
}

#[tokio::test]
async fn instance_and_config_locks_protect_in_flight_temps_and_staged_entries() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();

    // Simulate a live Carrel instance holding both the library lock and config lock,
    // with an in-flight temp write and a live Undo entry.
    let holder = LibraryLock::acquire(&root, 4517, "test").unwrap();
    let cfg_holder = carrel_rs::lock::ConfigLock::try_acquire(cfg.path())
        .expect("first config lock must succeed");
    let live_tmp = root.join(".in-flight.tmp");
    std::fs::write(&live_tmp, "writing").unwrap();
    let mut tx =
        trash::StagingTx::begin(&root, "library", "record", "C", "r1", "Live undo").unwrap();
    std::fs::write(root.join("live.md"), "hello").unwrap();
    tx.move_path("live.md").unwrap();
    let manifest = tx.commit().unwrap();

    // A second instance attempting to lock the same library fails before running recovery.
    let second_state = app_state(&root);
    assert!(second_state.enable_instance_lock(4517).is_err());
    // A second instance sharing cfg_dir sees the config lock is held.
    assert!(carrel_rs::lock::ConfigLock::try_acquire(cfg.path()).is_none());
    // Neither the in-flight temp file nor the live staged entry was touched.
    assert!(live_tmp.is_file());
    assert!(trash::staged_root(&root).join(&manifest.token).is_dir());

    // Once the first instance exits, locks succeed and startup recovery cleans up.
    drop(holder);
    drop(cfg_holder);
    second_state.enable_instance_lock(4517).unwrap();
    assert!(carrel_rs::lock::ConfigLock::try_acquire(cfg.path()).is_some());
    assert_eq!(fsutil::cleanup_stale_temps(&root), 1);
    assert_eq!(trash::reconcile(&root, true).finalized, 1);
    assert!(!live_tmp.exists());
    assert_eq!(trash::count_pending(&root), 0);
}
