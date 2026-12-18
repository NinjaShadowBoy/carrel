mod support;

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use support::*;
use tower::ServiceExt;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn write(root: &std::path::Path, rel: &str, data: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, data).unwrap();
}

async fn upload(
    api: &Router,
    uri: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> (StatusCode, Vec<u8>, HeaderMap) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, "localhost:4517")
        .header(header::CONTENT_LENGTH, body.len().to_string());
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct);
    }
    let req = builder.body(Body::from(body.to_vec())).unwrap();
    let resp = api.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, bytes, headers)
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn json_field(body: &[u8], name: &str) -> serde_json::Value {
    let doc: serde_json::Value = serde_json::from_slice(body).unwrap();
    doc.get(name).cloned().unwrap_or(serde_json::Value::Null)
}

fn zip_entries(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    let mut out = std::collections::BTreeMap::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut data = Vec::new();
        file.read_to_end(&mut data).unwrap();
        out.insert(name, data);
    }
    out
}

fn make_package(format: i64, course_json: &str) -> Vec<u8> {
    let files = vec![(
        "study/course.json".to_owned(),
        course_json.as_bytes().to_vec(),
    )];
    let entries: Vec<serde_json::Value> = files
        .iter()
        .map(|(path, data)| {
            serde_json::json!({"path": path, "sha256": sha(data), "size": data.len() as i64})
        })
        .collect();
    let manifest = serde_json::json!({
        "format": format,
        "kind": "course",
        "carrel_version": "test",
        "created": "2026-11-23T10:00:00Z",
        "course": {"title": "T", "languages": ["en"], "primary_language": "en", "mode": "materials"},
        "files": entries,
        "pdfs": []
    });
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for (name, data) in &files {
        writer.start_file(name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.start_file("carrel-package.json", options).unwrap();
    writer
        .write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    writer.finish().unwrap().into_inner()
}

#[tokio::test]
async fn offline_manifest() {
    let (dir, root) = build_library();
    write(&root, "C/study/lessons/0001-a/diagrams/flow.svg", b"<svg/>");
    write(&root, "C/study/lessons/0001-a/diagrams/a.png", b"png");
    write(
        &root,
        "C/study/lessons/0001-a/diagrams/flow.puml",
        b"@startuml",
    );
    write(&root, "C/study/lessons/0002-b/lesson.json", b"{}");
    write(&root, "C/study/reference/sql.en.md", b"# SQL reference\n");
    let pkg_router = router(app_state(dir.path()));

    let (status, body, headers) =
        request(&pkg_router, "GET", "/api/courses/C/offline", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/json; charset=utf-8"
    );
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["langs"], serde_json::json!(["en"]));
    assert_eq!(doc["lessons"].as_array().unwrap().len(), 1);
    assert_eq!(doc["lessons"][0]["id"], "0001-a");
    assert_eq!(
        doc["lessons"][0]["assets"],
        serde_json::json!(["diagrams/a.png", "diagrams/flow.svg"])
    );
    assert_eq!(doc["references"].as_array().unwrap().len(), 1);
    assert_eq!(doc["references"][0]["slug"], "sql");
    assert_eq!(doc["references"][0]["title"], "SQL reference");
    assert_eq!(doc["references"][0]["langs"], serde_json::json!(["en"]));

    let (status, _, _) = request(&pkg_router, "GET", "/api/courses/No/offline", &[], "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn export_course_allowlist_and_restricted_refusal() {
    let (dir, root) = build_library();
    write(&root, "C/study/notes.md", b"private");
    write(&root, "C/study/records/r1.md", b"record");
    write(&root, "C/study/.hidden", b"secret");
    write(
        &root,
        "C/study/lessons/0001-a/progress.json",
        b"{\"status\":\"done\"}",
    );
    write(&root, "C/study/lessons/0001-a/threads.json", b"{}");
    let pkg_router = router(app_state(dir.path()));

    let (status, body, headers) = request(
        &pkg_router,
        "GET",
        "/api/courses/C/export?kind=course",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/zip"
    );
    assert_eq!(
        headers.get(header::CONTENT_DISPOSITION).unwrap(),
        "attachment; filename=\"C.carrel\""
    );
    assert!(body.starts_with(b"PK"));
    let entries = zip_entries(&body);
    let names: Vec<&String> = entries.keys().collect();
    for want in [
        "carrel-package.json",
        "study/course.json",
        "study/syllabus.json",
        "study/exam/bank.json",
        "study/lessons/0001-a/lesson.json",
        "study/lessons/0001-a/lesson.en.md",
    ] {
        assert!(entries.contains_key(want), "missing {want}: {names:?}");
    }
    for bad in [
        "notes.md",
        "records/",
        ".hidden",
        "progress.json",
        "threads.json",
        "C/",
    ] {
        assert!(
            !names.iter().any(|n| n.contains(bad)),
            "package holds {bad}: {names:?}"
        );
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&entries["carrel-package.json"]).unwrap();
    assert_eq!(manifest["format"], 1);
    assert_eq!(manifest["kind"], "course");
    assert_eq!(manifest["carrel_version"], "test");
    assert_eq!(manifest["course"]["title"], "C");
    let files = manifest["files"].as_array().unwrap();
    assert_eq!(files.len(), names.len() - 1);
    for entry in files {
        let path = entry["path"].as_str().unwrap();
        let data = &entries[path];
        assert_eq!(entry["sha256"], sha(data), "hash for {path}");
        assert_eq!(entry["size"], data.len() as i64);
    }
    assert_eq!(manifest["pdfs"], serde_json::json!([]));

    let (status, _, _) = request(
        &pkg_router,
        "GET",
        "/api/courses/No/export?kind=course",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = request(
        &pkg_router,
        "GET",
        "/api/courses/C/export?kind=zip",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    write(&root, "carrel.json", b"{\"restricted_folders\":[\"C\"]}");
    let restricted_router = router(app_state(dir.path()));
    let (status, body, _) = request(
        &restricted_router,
        "GET",
        "/api/courses/C/export?kind=course",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("restricted courses cannot be shared"));
}

#[tokio::test]
async fn inspect_rejects_bad_packages_and_accepts_valid() {
    let (dir, _) = build_library();
    let pkg_router = router(app_state(dir.path()));

    let (status, body, _) = upload(
        &pkg_router,
        "/api/import/inspect",
        Some("application/zip"),
        b"junk",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("bad package"));

    let bad_format = make_package(2, r#"{"title":"T"}"#);
    let (status, body, _) = upload(
        &pkg_router,
        "/api/import/inspect",
        Some("application/zip"),
        &bad_format,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("format 2 is not supported"));

    let valid = make_package(1, r#"{"title":"T"}"#);
    let (status, body, headers) = upload(
        &pkg_router,
        "/api/import/inspect",
        Some("application/zip"),
        &valid,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/json; charset=utf-8"
    );
    assert_eq!(json_field(&body, "manifest")["kind"], "course");
    let targets = json_field(&body, "targets").as_array().unwrap().clone();
    assert_eq!(targets[0]["target"], "new");
    assert_eq!(targets[0]["possible"], true);
}

#[tokio::test]
async fn course_round_trip() {
    let (dir, root) = build_library();
    let pkg_router = router(app_state(dir.path()));
    let (_, pkg, _) = request(
        &pkg_router,
        "GET",
        "/api/courses/C/export?kind=course",
        &[],
        "",
    )
    .await;

    let (status, body, _) = upload(
        &pkg_router,
        "/api/import/inspect",
        Some("application/zip"),
        &pkg,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_field(&body, "manifest")["kind"], "course");

    let (status, body, headers) =
        upload(&pkg_router, "/api/import?target=new&name=Copy", None, &pkg).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/json; charset=utf-8"
    );
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["course"], "Copy");
    assert_eq!(doc["kind"], "course");
    assert_eq!(doc["created"], true);
    assert_eq!(
        doc["added"],
        serde_json::json!({"terms": 0, "concepts": 0, "topics": 0})
    );
    assert_eq!(doc["missing_pdfs"], serde_json::json!([]));
    assert_eq!(doc["found_pdfs"], serde_json::json!([]));
    assert_eq!(
        doc["validation"],
        serde_json::json!({"errors": [], "warnings": []})
    );
    assert!(root.join("Copy/study/course.json").is_file());
    assert_eq!(
        std::fs::read_to_string(root.join("Copy/study/lessons/0001-a/lesson.en.md")).unwrap(),
        "# A\n\nText.\n"
    );
    assert!(
        !root
            .join("Copy/study/lessons/0001-a/progress.json")
            .exists()
    );

    let cases = [
        (
            "NoTitle",
            r#"{"languages":["en"],"primary_language":"en","mode":"materials"}"#,
            vec!["course.json: title is required"],
        ),
        (
            "BlankTitle",
            r#"{"title":"  ","languages":["en"],"primary_language":"en","mode":"materials"}"#,
            vec!["course.json: title is required"],
        ),
        (
            "BadColor",
            r##"{"title":"C","color":"#12345","languages":["en"],"primary_language":"en","mode":"materials"}"##,
            vec!["course.json: color must be #RRGGBB"],
        ),
        (
            "UnknownLang",
            r#"{"title":"C","languages":["de"],"primary_language":"de","mode":"materials"}"#,
            vec!["course.json: unknown language \"de\""],
        ),
        (
            "DupLang",
            r#"{"title":"C","languages":["en","en"],"primary_language":"en","mode":"materials"}"#,
            vec!["course.json: language \"en\" listed twice"],
        ),
        (
            "BadPrimary",
            r#"{"title":"C","languages":["en"],"primary_language":"fr","mode":"materials"}"#,
            vec!["course.json: primary_language must be one of languages"],
        ),
        (
            "BadMode",
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"other"}"#,
            vec!["course.json: mode must be materials, sources or mixed"],
        ),
        (
            "BadDate",
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials","exam_date":"2026-13-40"}"#,
            vec!["course.json: exam_date must be YYYY-MM-DD"],
        ),
        (
            "BadTimestamps",
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials","created":"yesterday","updated":"also bad"}"#,
            vec!["course.json: timestamps must be RFC 3339"],
        ),
    ];
    for (name, body, want) in cases {
        let pkg = make_package(1, body);
        let (status, response, _) = upload(
            &pkg_router,
            &format!("/api/import?target=new&name=Invalid{name}"),
            Some("application/zip"),
            &pkg,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{name}: {}",
            String::from_utf8_lossy(&response)
        );
        assert_eq!(
            json_field(&response, "validation")["errors"],
            serde_json::json!(want),
            "{name}"
        );
    }
}

#[tokio::test]
async fn pending_finds_and_renames_after_import() {
    let (dir, root) = build_library();
    let pkg_router = router(app_state(dir.path()));
    let (_, pkg, _) = request(
        &pkg_router,
        "GET",
        "/api/courses/C/export?kind=course",
        &[],
        "",
    )
    .await;
    write(&root, "Friend.carrel", &pkg);
    write(&root, "broken.carrel", b"junk");
    write(&root, ".hidden.carrel", &pkg);
    write(&root, "Deep/Inner/Too.carrel", &pkg);

    let (status, body, _) = request(&pkg_router, "GET", "/api/imports/pending", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let list: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
    let paths: Vec<&str> = list.iter().map(|p| p["path"].as_str().unwrap()).collect();
    assert_eq!(paths, vec!["Friend.carrel", "broken.carrel"]);
    assert_eq!(list[0]["name"], "Friend.carrel");
    assert_eq!(list[0]["kind"], "course");
    assert_eq!(list[0]["title"], "C");
    assert_eq!(list[0]["carrel_version"], "test");
    assert!(!list[0]["created"].as_str().unwrap().is_empty());
    assert_eq!(list[0]["size"], pkg.len() as i64);
    assert!(!list[1]["error"].as_str().unwrap().is_empty());

    let (status, body, _) = request(
        &pkg_router,
        "POST",
        "/api/imports/pending/import",
        &[("Content-Type", "application/json")],
        r#"{"path":"Friend.carrel","target":"new","name":"Friend copy"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["marked"], "Friend.carrel.imported");
    assert_eq!(doc["course"], "Friend copy");
    assert!(!root.join("Friend.carrel").exists());
    assert!(root.join("Friend.carrel.imported").is_file());
    assert!(root.join("Friend copy/study/course.json").is_file());

    let (status, _, _) = request(
        &pkg_router,
        "POST",
        "/api/imports/pending/import",
        &[("Content-Type", "application/json")],
        r#"{"path":"../outside.carrel"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn lesson_import_renames_on_conflict_and_overwrites() {
    let (dir, root) = build_library();
    write(
        &root,
        "C/study/lessons/0001-a/progress.json",
        b"{\"status\":\"done\"}",
    );
    let pkg_router = router(app_state(dir.path()));
    let (_, lesson_pkg, headers) = request(
        &pkg_router,
        "GET",
        "/api/courses/C/export?kind=lesson&lesson=0001-a",
        &[],
        "",
    )
    .await;
    assert!(
        headers
            .get(header::CONTENT_DISPOSITION)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("C - 0001-a.carrel")
    );

    let (status, body, _) = upload(
        &pkg_router,
        "/api/import?target=C&overwrite=1",
        Some("application/zip"),
        &lesson_pkg,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["lesson"], "0001-a");
    assert!(doc["renamed_from"].is_null());
    let syl: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("C/study/syllabus.json")).unwrap())
            .unwrap();
    let ids: Vec<&str> = syl["modules"][0]["lessons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["0001-a"]);
    assert_eq!(
        std::fs::read_to_string(root.join("C/study/lessons/0001-a/progress.json")).unwrap(),
        "{\"status\":\"done\"}"
    );

    let (status, body, _) = upload(
        &pkg_router,
        "/api/import?target=C",
        Some("application/zip"),
        &lesson_pkg,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["course"], "C");
    assert_eq!(doc["kind"], "lesson");
    assert_eq!(doc["created"], false);
    assert_eq!(doc["lesson"], "0001-a-shared");
    assert_eq!(doc["renamed_from"], "0001-a");
    assert_eq!(doc["module"], "m1");
    let meta: serde_json::Value = serde_json::from_slice(
        &std::fs::read(root.join("C/study/lessons/0001-a-shared/lesson.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(meta["id"], "0001-a-shared");
    assert!(
        !root
            .join("C/study/lessons/0001-a-shared/progress.json")
            .exists()
    );
    assert_eq!(
        std::fs::read_to_string(root.join("C/study/lessons/0001-a/progress.json")).unwrap(),
        "{\"status\":\"done\"}"
    );
    let syl: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("C/study/syllabus.json")).unwrap())
            .unwrap();
    let ids: Vec<&str> = syl["modules"][0]["lessons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["0001-a", "0001-a-shared"]);

    let (_, exam_pkg, _) = request(
        &pkg_router,
        "GET",
        "/api/courses/C/export?kind=exam",
        &[],
        "",
    )
    .await;
    let (status, body, _) = upload(
        &pkg_router,
        "/api/import?target=C",
        Some("application/zip"),
        &exam_pkg,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_field(&body, "kind"), "exam");
    assert!(json_field(&body, "added")["concepts"].as_i64().unwrap() >= 0);
}

#[tokio::test]
async fn lesson_import_counts_new_glossary_and_bank_items() {
    let (src_dir, src_root) = build_library();
    write(
        &src_root,
        "C/study/glossary.json",
        br#"{"terms":[{"id":"t-new","term":"New term","lessons":["0001-a"]}]}"#,
    );
    let mut bank: serde_json::Value = serde_json::from_str(BANK_JSON).unwrap();
    bank["topics"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"id": "m-new", "title": "M new"}));
    bank["concepts"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "c-new", "topic": "m-new", "title": "C new", "sources": [], "variants": []
        }));
    write(
        &src_root,
        "C/study/exam/bank.json",
        &serde_json::to_vec(&bank).unwrap(),
    );
    write(
        &src_root,
        "C/study/lessons/0001-a/lesson.json",
        br#"{"id":"0001-a","module":"m1","title":"A","concepts":["c-new"]}"#,
    );

    let src_api = router(app_state(src_dir.path()));
    let (status, pkg, _) = request(
        &src_api,
        "GET",
        "/api/courses/C/export?kind=lesson&lesson=0001-a",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = zip_entries(&pkg);
    let part: serde_json::Value =
        serde_json::from_slice(&entries["share/glossary-part.json"]).unwrap();
    assert_eq!(part["terms"][0]["id"], "t-new");
    let part: serde_json::Value = serde_json::from_slice(&entries["share/bank-part.json"]).unwrap();
    assert_eq!(part["topics"][0]["id"], "m-new");
    assert_eq!(part["concepts"][0]["id"], "c-new");

    let (dst_dir, dst_root) = build_library();
    let dst_api = router(app_state(dst_dir.path()));
    let import = || {
        upload(
            &dst_api,
            "/api/import?target=C&overwrite=1",
            Some("application/zip"),
            &pkg,
        )
    };

    let (status, body, _) = import().await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(
        json_field(&body, "added"),
        serde_json::json!({"terms": 1, "concepts": 1, "topics": 1})
    );
    let glossary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dst_root.join("C/study/glossary.json")).unwrap())
            .unwrap();
    assert_eq!(
        glossary["terms"][0]["id"], "t-new",
        "term must be merged into the destination glossary"
    );
    let bank: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dst_root.join("C/study/exam/bank.json")).unwrap())
            .unwrap();
    assert_eq!(bank["topics"].as_array().unwrap().len(), 3);
    assert_eq!(bank["concepts"].as_array().unwrap().len(), 3);

    let (status, body, _) = import().await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(
        json_field(&body, "added"),
        serde_json::json!({"terms": 0, "concepts": 0, "topics": 0})
    );
    let glossary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dst_root.join("C/study/glossary.json")).unwrap())
            .unwrap();
    assert_eq!(glossary["terms"].as_array().unwrap().len(), 1);
    let bank: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dst_root.join("C/study/exam/bank.json")).unwrap())
            .unwrap();
    assert_eq!(bank["topics"].as_array().unwrap().len(), 3);
    assert_eq!(bank["concepts"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn lesson_import_skips_missing_pdf_mkdir_and_rewrites_renamed_bank_lessons() {
    let (src_dir, src_root) = build_library();
    write(&src_root, "C/sub/dir/missing.pdf", b"%PDF-1.4\nfake");
    let mut bank: serde_json::Value = serde_json::from_str(BANK_JSON).unwrap();
    bank["concepts"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "c-renamed",
            "topic": "m1",
            "title": "C renamed",
            "lessons": ["0001-a"],
            "sources": [],
            "variants": []
        }));
    write(
        &src_root,
        "C/study/exam/bank.json",
        &serde_json::to_vec(&bank).unwrap(),
    );
    write(
        &src_root,
        "C/study/lessons/0001-a/lesson.json",
        br#"{"id":"0001-a","module":"m1","title":"A","concepts":["c-renamed"],"sources":[{"file":"sub/dir/missing.pdf"}]}"#,
    );

    let src_api = router(app_state(src_dir.path()));
    let (status, pkg, _) = request(
        &src_api,
        "GET",
        "/api/courses/C/export?kind=lesson&lesson=0001-a",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&pkg));

    let (dst_dir, dst_root) = build_library();
    let dst_api = router(app_state(dst_dir.path()));
    let (status, body, _) = upload(
        &dst_api,
        "/api/import?target=C",
        Some("application/zip"),
        &pkg,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(json_field(&body, "lesson"), "0001-a-shared");
    assert_eq!(json_field(&body, "renamed_from"), "0001-a");

    // Checking missing_pdfs must NOT create empty parent directories.
    assert!(
        !dst_root.join("C/sub").exists(),
        "missing_pdfs check must not call create_dir_all"
    );

    let dst_bank: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dst_root.join("C/study/exam/bank.json")).unwrap())
            .unwrap();
    let concept = dst_bank["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "c-renamed")
        .expect("renamed concept imported");
    assert_eq!(concept["lessons"], serde_json::json!(["0001-a-shared"]));
}
