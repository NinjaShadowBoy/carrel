mod support;

use axum::http::{StatusCode, header};
use serde_json::{Value, json};
use support::*;
use tempfile::TempDir;

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

fn parse_json(body: &[u8]) -> Value {
    serde_json::from_slice(body).expect("valid json response")
}

fn etag_of(headers: &axum::http::HeaderMap) -> String {
    headers
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .expect("ETag header present")
        .to_owned()
}

#[tokio::test]
async fn course_rename_delete_dependents_and_idempotency() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    let state = app_state(&root);
    let router = router(state);

    // Create a second course to test case-collision during rename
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

    // Creating a first lesson on a brand-new course (no study/lessons dir yet) must succeed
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

    // Delete without force must return 409 HAS_DEPENDENTS (lesson 0001-a exists)
    let (status, body, _) = request(&router, "DELETE", "/api/courses/RenamedCourse", &[], "").await;
    assert_eq!(status, StatusCode::CONFLICT);
    let err = parse_json(&body);
    assert_eq!(err["code"], "HAS_DEPENDENTS");
    assert!(!err["dependents"].as_array().unwrap().is_empty());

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
    assert_eq!(parse_json(&body)["ok"], true);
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

    // Delete "Other" with delete_folder=true deletes the folder completely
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
async fn lesson_and_module_crud_rename_and_undo() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    // Seed glossary, skipped, and bank referencing lesson "0001-a"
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

    let state = app_state(&root);
    let router = router(state);

    // Create a brand new lesson
    let (status, body, headers) = request(
        &router,
        "POST",
        "/api/courses/C/lessons",
        JSON,
        r##"{"title":"Two-Phase Commit","module":"m2","markdown":"# 2PC\n\nBody\n"}"##,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let created = parse_json(&body);
    let new_lid = created["meta"]["id"].as_str().unwrap().to_owned();
    let lesson_etag = etag_of(&headers);
    assert!(!lesson_etag.is_empty());

    // Update lesson content and rename 0001-a -> 0001-alpha, checking reference rewrites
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
    assert!(!root.join("C/study/lessons/0001-a").exists());
    assert!(
        root.join("C/study/lessons/0001-alpha/lesson.en.md")
            .is_file()
    );

    let syl = std::fs::read_to_string(root.join("C/study/syllabus.json")).unwrap();
    let gloss = std::fs::read_to_string(root.join("C/study/glossary.json")).unwrap();
    let skip = std::fs::read_to_string(root.join("C/study/skipped.json")).unwrap();
    let bank = std::fs::read_to_string(root.join("C/study/exam/bank.json")).unwrap();
    assert!(syl.contains("0001-alpha") && !syl.contains("0001-a\""));
    assert!(gloss.contains("0001-alpha"));
    assert!(skip.contains("0001-alpha"));
    assert!(bank.contains("0001-alpha"));

    // Delete 0001-alpha without force -> 409 HAS_DEPENDENTS (glossary + bank)
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/lessons/0001-alpha",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let err = parse_json(&body);
    assert_eq!(err["code"], "HAS_DEPENDENTS");
    assert!(err["dependents"].as_array().unwrap().len() >= 2);

    // Delete with force=true -> staged undo token
    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/lessons/0001-alpha?force=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let del_res = parse_json(&body);
    let token = del_res["undo_token"].as_str().unwrap().to_owned();
    assert!(!root.join("C/study/lessons/0001-alpha").exists());

    // Undo restores the lesson directory and syllabus/glossary/bank references
    let (status, body, _) =
        request(&router, "POST", &format!("/api/undo/{token}"), JSON, "{}").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["restored"]["id"], "0001-alpha");
    assert!(
        root.join("C/study/lessons/0001-alpha/lesson.en.md")
            .is_file()
    );

    // Delete the newly created lesson permanently and verify idempotency
    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/lessons/{new_lid}?force=true"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let tok2 = parse_json(&body)["undo_token"].as_str().unwrap().to_owned();
    let (status, _, _) = request(&router, "DELETE", &format!("/api/undo/{tok2}"), &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/lessons/{new_lid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&body)["already_deleted"], true);

    // Module rename + delete with dependents + force + undo
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/syllabus/modules/m1",
        JSON,
        r#"{"title":"Module One Renamed"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        parse_json(&body)["syllabus"]["modules"][0]["title"],
        "Module One Renamed"
    );

    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/syllabus/modules/m1",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(parse_json(&body)["code"], "HAS_DEPENDENTS");

    let (status, body, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/syllabus/modules/m1?force=true",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mod_tok = parse_json(&body)["undo_token"].as_str().unwrap().to_owned();
    let (status, _, _) =
        request(&router, "POST", &format!("/api/undo/{mod_tok}"), JSON, "{}").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        root.join("C/study/lessons/0001-alpha/lesson.en.md")
            .is_file()
    );
}

#[tokio::test]
async fn glossary_resources_records_reference_and_digest_crud_undo() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    std::fs::create_dir_all(root.join("C/study/digest")).unwrap();
    std::fs::write(
        root.join("C/study/digest/notes.pdf.md"),
        "# Notes\n## p. 1\nHi\n",
    )
    .unwrap();
    std::fs::write(
        root.join("C/study/digest/index.json"),
        r#"{"files":{"notes.pdf":{"sha256":"abc","size":4,"pages":1}}}"#,
    )
    .unwrap();

    let state = app_state(&root);
    let router = router(state);

    // Glossary C/U/D + Undo + idempotency
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/courses/C/glossary/terms",
        JSON,
        r#"{"term":"Consensus","definition":"Agreement among nodes"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tid = parse_json(&b)["id"].as_str().unwrap().to_owned();

    let (s, b, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/glossary/terms/{tid}"),
        JSON,
        r#"{"definition":"Updated consensus def"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["definition"], "Updated consensus def");

    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/glossary/terms/{tid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/glossary/terms/{tid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["already_deleted"], true);
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let (_, b, _) = request(&router, "GET", "/api/courses/C/glossary", &[], "").await;
    assert_eq!(parse_json(&b)["terms"].as_array().unwrap().len(), 1);

    // Resources U/D + Undo
    let (s, _, _) = request(
        &router,
        "PUT",
        "/api/courses/C/resources",
        JSON,
        r##"{"markdown":"# Sources\n- Textbook"}"##,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, b, _) = request(&router, "DELETE", "/api/courses/C/resources", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    assert!(!root.join("C/study/resources.md").exists());
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    assert!(root.join("C/study/resources.md").is_file());

    // Records C/U/D + Undo
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/courses/C/records",
        JSON,
        r#"{"title":"Checkpoint 1","markdown":"Struggled with quorum."}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let rid = parse_json(&b)["id"].as_str().unwrap().to_owned();
    let (s, b, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/records/{rid}"),
        JSON,
        r#"{"title":"Checkpoint 1","markdown":"Mastered quorum."}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        parse_json(&b)["markdown"]
            .as_str()
            .unwrap()
            .contains("Mastered quorum")
    );
    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/records/{rid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let (_, b, _) = request(&router, "GET", "/api/courses/C/records", &[], "").await;
    assert_eq!(parse_json(&b).as_array().unwrap().len(), 1);

    // Reference sheet C/U (with rename)/D + Undo
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/courses/C/reference",
        JSON,
        r##"{"title":"Isolation Levels","markdown":"# Isolation\n- Serializable"}"##,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let slug = parse_json(&b)["slug"].as_str().unwrap().to_owned();
    let (s, b, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/reference/{slug}"),
        JSON,
        r##"{"new_slug":"tx-isolation","markdown":"# TX Isolation\nUpdated"}"##,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["slug"], "tx-isolation");
    let (s, b, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/reference/tx-isolation?lang=en",
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    assert!(root.join("C/study/reference/tx-isolation.en.md").is_file());

    // Digest D + Undo + idempotent
    let (s, b, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/digests?path=notes.pdf",
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    assert!(!root.join("C/study/digest/notes.pdf.md").exists());
    let (s, b, _) = request(
        &router,
        "DELETE",
        "/api/courses/C/digests?path=notes.pdf",
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["already_deleted"], true);
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    assert!(root.join("C/study/digest/notes.pdf.md").is_file());
}

#[tokio::test]
async fn threads_attempts_scans_pending_settings_jobs_tools_and_devices() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir, root) = build_library();
    // Seed a pending .carrel file at library root
    std::fs::write(root.join("sample.carrel"), b"PK\x03\x04dummy").unwrap();
    // Seed a managed D2 binary to verify DELETE /tools/d2 removes it
    let tools_dir = cfg.path().join("tools");
    let d2_dir = tools_dir.join("d2");
    std::fs::create_dir_all(d2_dir.join("bin")).unwrap();
    std::fs::write(d2_dir.join("bin").join("d2"), b"d2").unwrap();

    let state = app_state(&root);
    let router = router(state);

    // 1. Thread create -> edit -> delete (with undo_token) -> undo
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/courses/C/lessons/0001-a/threads",
        JSON,
        r#"{"kind":"ask","lang":"en","anchor":null,"text":"Original question?"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tid = parse_json(&b)["id"].as_str().unwrap().to_owned();

    let (s, b, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/lessons/0001-a/threads/{tid}"),
        JSON,
        r#"{"text":"Edited question?"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["messages"][0]["text"], "Edited question?");

    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/lessons/0001-a/threads/{tid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let th_tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{th_tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let (_, b, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(parse_json(&b)["threads"].as_array().unwrap().len(), 1);

    // 2. Exam attempt create -> start -> PUT draft -> scans list/delete/undo -> DELETE attempt + Undo
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        JSON,
        r#"{"count":1,"mode":"paper","kind":"exam"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let aid = parse_json(&b)["id"].as_str().unwrap().to_owned();
    let (s, _, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/start"),
        JSON,
        "{}",
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, b, _) = request(
        &router,
        "PUT",
        &format!("/api/courses/C/exam/attempts/{aid}"),
        JSON,
        r#"{"items":[{"n":1,"answer":{"text":"draft work","confidence":"unsure"}}]}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["items"][0]["answer"]["text"], "draft work");

    // Seed a scan file on disk and test GET /scans + DELETE /scans/:file + Undo
    let scan_dir = root.join("C/study/exam/scans").join(&aid);
    std::fs::create_dir_all(&scan_dir).unwrap();
    std::fs::write(scan_dir.join("page-01.jpg"), b"jpegbytes").unwrap();
    let (s, b, _) = request(
        &router,
        "GET",
        &format!("/api/courses/C/exam/attempts/{aid}/scans"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["files"], json!(["page-01.jpg"]));

    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/exam/attempts/{aid}/scans/page-01.jpg"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let scan_tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    assert!(!scan_dir.join("page-01.jpg").exists());
    let (s, _, _) = request(
        &router,
        "POST",
        &format!("/api/undo/{scan_tok}"),
        JSON,
        "{}",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(scan_dir.join("page-01.jpg").is_file());

    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/exam/attempts/{aid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let att_tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/courses/C/exam/attempts/{aid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["already_deleted"], true);
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{att_tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = request(
        &router,
        "GET",
        &format!("/api/courses/C/exam/attempts/{aid}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // 3. Pending .carrel delete + Undo
    let (s, b, _) = request(
        &router,
        "DELETE",
        "/api/imports/pending?path=sample.carrel",
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let pkg_tok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    assert!(!root.join("sample.carrel").exists());
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{pkg_tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    assert!(root.join("sample.carrel").is_file());

    // 4. Settings update -> reset (with Undo) -> restore
    let (s, _, _) = request(
        &router,
        "PUT",
        "/api/app/settings",
        JSON,
        r#"{"theme":"dark","max_parallel_jobs":4}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, b, _) = request(&router, "DELETE", "/api/app/settings", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    let set_res = parse_json(&b);
    assert_eq!(set_res["settings"]["theme"], "system");
    let set_tok = set_res["undo_token"].as_str().unwrap().to_owned();
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{set_tok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let (_, b, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(parse_json(&b)["settings"]["theme"], "dark");

    // 5. Recent library removal
    let other_lib = TempDir::new().unwrap();
    let other_canon = other_lib
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (s, _, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": other_canon, "create": false, "force": true}).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": root.to_string_lossy(), "create": false, "force": true}).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let encoded_path = other_canon.replace('\\', "%5C").replace('?', "%3F");
    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/app/library/recent?path={encoded_path}"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["removed"], true);

    // 6. Jobs cancel -> delete + Undo -> clear finished
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"course.plan","course":"C","params":{}}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let jid = parse_json(&b)["id"].as_str().unwrap().to_owned();
    // Active job blocks delete without force
    let (s, b, _) = request(&router, "DELETE", &format!("/api/jobs/{jid}"), &[], "").await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(parse_json(&b)["code"], "HAS_DEPENDENTS");
    // Force delete stages undo
    let (s, b, _) = request(
        &router,
        "DELETE",
        &format!("/api/jobs/{jid}?force=true"),
        &[],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let jtok = parse_json(&b)["undo_token"].as_str().unwrap().to_owned();
    let (s, _, _) = request(&router, "POST", &format!("/api/undo/{jtok}"), JSON, "{}").await;
    assert_eq!(s, StatusCode::OK);
    let (s, b, _) = request(&router, "DELETE", "/api/jobs", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["ok"], true);

    // 7. Tools uninstall + idempotency
    let (s, b, _) = request(&router, "DELETE", "/api/tools/d2", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["removed"], true);
    assert!(!d2_dir.exists());
    let (s, b, _) = request(&router, "DELETE", "/api/tools/d2", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["removed"], false);

    // 8. Paired device rename
    let (s, _, _) = request(&router, "PUT", "/api/remote", JSON, r#"{"enabled":true}"#).await;
    assert_eq!(s, StatusCode::OK);
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/remote/pairing",
        JSON,
        r#"{"scope":"study"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let code = parse_json(&b)["code"].as_str().unwrap().to_owned();
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/remote/pair",
        JSON,
        &json!({"code": code, "name": "Old Phone"}).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let did = parse_json(&b)["id"].as_str().unwrap().to_owned();
    let (s, b, _) = request(
        &router,
        "PUT",
        &format!("/api/remote/devices/{did}"),
        JSON,
        r#"{"name":"Pixel 9"}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let devs = parse_json(&b)["devices"].as_array().unwrap().clone();
    assert!(
        devs.iter()
            .any(|d| d["id"] == did && d["name"] == "Pixel 9")
    );
}

#[tokio::test]
async fn library_switch_active_job_gate() {
    let cfg = TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (_dir1, root1) = build_library();
    let dir2 = TempDir::new().unwrap();
    let state = app_state(&root1);
    let router = router(state);

    // Enqueue a queued job so active jobs are non-empty
    let (s, _, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"course.plan","course":"C","params":{}}"#,
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Switching library without force returns 409 HAS_DEPENDENTS
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": dir2.path().to_string_lossy(), "create": false}).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(parse_json(&b)["code"], "HAS_DEPENDENTS");

    // Switching with force=true cancels active jobs and succeeds
    let (s, b, _) = request(
        &router,
        "POST",
        "/api/app/library",
        JSON,
        &json!({"path": dir2.path().to_string_lossy(), "create": false, "force": true}).to_string(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let dir2_canon = dir2
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(parse_json(&b)["library"]["path"], dir2_canon);

    // Closing library cleanly
    let (s, b, _) = request(&router, "DELETE", "/api/app/library", &[], "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse_json(&b)["ok"], true);
}
