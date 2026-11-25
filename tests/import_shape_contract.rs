mod support;

use axum::{
    Router,
    body::Body,
    extract::Extension,
    http::{Request, StatusCode, header},
};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::sync::Arc;
use support::*;
use tower::ServiceExt;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use carrel_rs::api::upload::{PartData, ScriptedSpill, TempUploadSpill, UploadSpill};

async fn post_with_len(
    api: &Router,
    uri: &str,
    content_type: Option<&str>,
    body: Vec<u8>,
    declared_len: Option<u64>,
) -> (StatusCode, Vec<u8>) {
    let len = declared_len.unwrap_or(body.len() as u64);
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, "localhost:4517")
        .header(header::CONTENT_LENGTH, len.to_string());
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct);
    }
    let req = builder.body(Body::from(body)).unwrap();
    let resp = api.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, bytes)
}

async fn post(
    api: &Router,
    uri: &str,
    content_type: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, Vec<u8>) {
    post_with_len(api, uri, content_type, body, None).await
}

async fn export_package(api: &Router, uri: &str) -> Vec<u8> {
    let req = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, "localhost:4517")
        .body(Body::empty())
        .unwrap();
    let resp = api.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

async fn course_package(api: &Router) -> Vec<u8> {
    export_package(api, "/api/courses/C/export?kind=course").await
}

fn large_course_package() -> Vec<u8> {
    // Stored (not deflated) so the archive itself crosses the 1 MiB spill threshold.
    let padding = "x".repeat((1 << 20) + 4096);
    let course = format!(
        r#"{{"title":"SpilledImport","languages":["en"],"primary_language":"en","mode":"materials","padding":"{padding}"}}"#
    );
    let data = course.as_bytes();
    let digest = Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let manifest = serde_json::json!({
        "format": 1,
        "kind": "course",
        "carrel_version": "test",
        "created": "2026-11-24T10:00:00Z",
        "course": {"title": "SpilledImport", "languages": ["en"], "primary_language": "en", "mode": "materials"},
        "files": [{"path": "study/course.json", "sha256": digest, "size": data.len()}],
        "pdfs": []
    });
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("study/course.json", options).unwrap();
    writer.write_all(data).unwrap();
    writer.start_file("carrel-package.json", options).unwrap();
    writer
        .write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    writer.finish().unwrap().into_inner()
}

fn multipart(fields: &[(&str, &str)], zip: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----carrel-import-boundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"pack.carrel\"\r\nContent-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(zip);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn raw_zip_import_still_works() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let (status, body) = post(
        &api,
        "/api/import?target=new&name=RawImport",
        Some("application/zip"),
        package,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["course"], "RawImport");
    assert!(root.join("RawImport/study/course.json").is_file());
}

#[tokio::test]
async fn course_package_into_existing_course_is_conflict_and_preserves_study_files() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let lesson = root.join("C/study/lessons/0001-a/lesson.en.md");
    std::fs::write(&lesson, "LOCAL EDITS\n").unwrap();
    let before = std::fs::read(&lesson).unwrap();

    let (status, body) = post(
        &api,
        "/api/import?target=C",
        Some("application/zip"),
        package,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(
        doc["error"]
            .as_str()
            .unwrap()
            .contains("conflict: C is already a course")
    );
    assert_eq!(std::fs::read(&lesson).unwrap(), before);
}

#[tokio::test]
async fn course_package_into_plain_folder_creates_course_without_created_flag() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let target = root.join("SharedDraft");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("notes.txt"), "keep me").unwrap();

    let (status, body) = post(
        &api,
        "/api/import?target=SharedDraft",
        Some("application/zip"),
        package,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["course"], "SharedDraft");
    assert_eq!(doc["created"], false);
    assert!(target.join("study/course.json").is_file());
    assert_eq!(
        std::fs::read_to_string(target.join("notes.txt")).unwrap(),
        "keep me"
    );
}

#[tokio::test]
async fn restricted_course_is_stamped_from_library_config() {
    let (dir, root) = build_library();
    std::fs::write(
        root.join("carrel.json"),
        r#"{"restricted_folders":["Restricted"]}"#,
    )
    .unwrap();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let (status, body) = post(
        &api,
        "/api/import?target=new&name=Restricted",
        Some("application/zip"),
        package,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let course: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("Restricted/study/course.json")).unwrap())
            .unwrap();
    assert_eq!(course["restricted"], true);
}

#[tokio::test]
async fn multipart_file_and_form_options_import() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    let (content_type, body) = multipart(
        &[
            ("target", "new"),
            ("name", "FormImport"),
            ("overwrite", "1"),
        ],
        &package,
    );
    let (status, response) = post(&api, "/api/import", Some(&content_type), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let doc: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(doc["course"], "FormImport");
    assert!(root.join("FormImport/study/course.json").is_file());

    // Go gives a non-empty query value priority over the same multipart field.
    let (content_type, body) = multipart(&[("target", "new"), ("name", "FormName")], &package);
    let (status, response) = post(
        &api,
        "/api/import?target=new&name=QueryWins",
        Some(&content_type),
        body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let doc: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(doc["course"], "QueryWins");
}

#[tokio::test]
async fn multipart_duplicate_form_options_take_the_first_value() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    // Last values would send the course package into the existing course C
    // (409) and name it SecondOption; Go keeps the first value of each field.
    let (content_type, body) = multipart(
        &[
            ("target", "new"),
            ("target", "C"),
            ("name", "FirstOption"),
            ("name", "SecondOption"),
        ],
        &package,
    );
    let (status, response) = post(&api, "/api/import", Some(&content_type), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let doc: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(doc["course"], "FirstOption");
    assert_eq!(doc["created"], true);
    assert!(root.join("FirstOption/study/course.json").is_file());
}

#[tokio::test]
async fn lesson_import_omits_false_module_added() {
    let (dir, _) = build_library();
    let api = router(app_state(dir.path()));
    let package = export_package(&api, "/api/courses/C/export?kind=lesson&lesson=0001-a").await;

    let (status, body) = post(
        &api,
        "/api/import?target=C",
        Some("application/zip"),
        package,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["module"], "m1");
    assert!(
        doc.get("module_added").is_none(),
        "Go omits module_added when false: {doc}"
    );
}

#[tokio::test]
async fn unsupported_content_type_is_415() {
    let (dir, _) = build_library();
    let api = router(app_state(dir.path()));

    let (status, body) = post(&api, "/api/import", Some("text/plain"), b"PK".to_vec()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        doc["error"].as_str().unwrap(),
        "expected application/zip, application/octet-stream or multipart/form-data"
    );

    let (status, _) = post(
        &api,
        "/api/import/inspect",
        Some("text/plain"),
        b"PK".to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn over_cap_content_length_is_413_without_reading_the_body() {
    let (dir, _) = build_library();
    let api = router(app_state(dir.path()));

    // A tiny body with an over-cap declared length: the handler must reject it
    // before reading or allocating anything near 300 MB.
    let (status, body) = post_with_len(
        &api,
        "/api/import",
        Some("application/zip"),
        b"PK".to_vec(),
        Some((300u64 << 20) + 1),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(doc["error"].as_str().unwrap().contains("300 MB"));
}

#[tokio::test]
async fn multipart_import_over_32mib_is_accepted() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;

    // The import route keeps its own 300 MiB cap; the API-wide 32 MiB default
    // must not reject a large multipart upload before the handler sees it.
    let pad = "x".repeat(33 * 1024 * 1024);
    let (content_type, body) = multipart(
        &[("target", "new"), ("name", "BigImport"), ("pad", &pad)],
        &package,
    );
    let (status, response) = post(&api, "/api/import", Some(&content_type), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    assert!(root.join("BigImport/study/course.json").is_file());
}

fn multipart_two_files(first: &[u8], second: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----carrel-import-two-files";
    let mut body = Vec::new();
    for (index, zip) in [first, second].into_iter().enumerate() {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"pack{index}.carrel\"\r\nContent-Type: application/zip\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(zip);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn multipart_package_first_file_field_wins() {
    let (dir, root) = build_library();
    let api = router(app_state(dir.path()));
    let package = course_package(&api).await;
    let (content_type, body) = multipart_two_files(&package, b"NOT-A-ZIP");

    let (status, response) = post(
        &api,
        "/api/import?target=new&name=FirstFileWins",
        Some(&content_type),
        body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let doc: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(doc["course"], "FirstFileWins");
    assert!(root.join("FirstFileWins/study/course.json").is_file());
}

#[tokio::test]
async fn multipart_package_spill_decision_is_observable_through_injected_seam() {
    let (dir, _) = build_library();
    let scripted = Arc::new(ScriptedSpill::default());
    let spill: Arc<dyn UploadSpill> = scripted.clone();
    let api = router(app_state(dir.path())).layer(Extension(spill));
    let package = course_package(&api).await;

    let (content_type, body) = multipart(&[], &package);
    let (status, _) = post(
        &api,
        "/api/import?target=new&name=SmallSpill",
        Some(&content_type),
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let small = scripted
        .recorded()
        .into_iter()
        .find(|part| part.field == "file")
        .expect("file part was not seen by the seam");
    assert!(!small.spilled, "a small package must stay in memory");
    assert_eq!(small.bytes, package);

    // Inspect accepts any zip-shaped body, so a padded part exercises the
    // 1 MiB spill threshold without needing a valid large archive.
    let big = vec![b'x'; (1 << 20) + 1];
    let (content_type, body) = multipart(&[], &big);
    let _ = post(&api, "/api/import/inspect", Some(&content_type), body).await;
    let large = scripted
        .recorded()
        .into_iter()
        .rev()
        .find(|part| part.field == "file")
        .expect("large file part was not seen by the seam");
    assert!(large.spilled, "a part over 1 MiB must spill");
    assert_eq!(large.bytes.len(), big.len());
}

#[tokio::test]
async fn multipart_spilled_file_part_is_read_back_and_imports() {
    let (dir, root) = build_library();
    let spill_dir = tempfile::tempdir().unwrap();
    let spill = Arc::new(TempUploadSpill::new(spill_dir.path()));
    let injected: Arc<dyn UploadSpill> = spill.clone();
    let api = router(app_state(dir.path())).layer(Extension(injected));
    let package = large_course_package();
    assert!(package.len() > 1 << 20);

    let (content_type, body) = multipart(&[("target", "new"), ("name", "SpilledImport")], &package);
    let (status, response) = post(&api, "/api/import", Some(&content_type), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    assert!(root.join("SpilledImport/study/course.json").is_file());
    assert_eq!(
        std::fs::read_dir(spill_dir.path()).unwrap().count(),
        1,
        "the file part must really spill to a temp file"
    );
}

#[tokio::test]
async fn temp_spill_keeps_small_parts_in_memory_and_cleans_up_large_ones() {
    let dir = tempfile::tempdir().unwrap();
    let spill = TempUploadSpill::new(dir.path());

    let mut small = spill.begin("small", 8);
    small.push(b"tiny").unwrap();
    match small.finish().unwrap() {
        PartData::Memory(bytes) => assert_eq!(bytes, b"tiny"),
        PartData::Disk(_) => panic!("a part below the threshold must stay in memory"),
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    drop(small);

    let mut large = spill.begin("large", 8);
    large.push(b"12345678").unwrap();
    large.push(b"EXTRA").unwrap();
    let spilled = match large.finish().unwrap() {
        PartData::Disk(part) => part,
        PartData::Memory(_) => panic!("a part over the threshold must spill"),
    };
    assert_eq!(spilled.len, 13);
    assert_eq!(std::fs::read(&spilled.path).unwrap(), b"12345678EXTRA");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

    drop(large);
    drop(spill);
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "temp files must be removed when the spiller is dropped"
    );
}

#[test]
fn temp_spill_file_is_registered_and_owner_only_on_unix() {
    let dir = tempfile::tempdir().unwrap();
    let spill = TempUploadSpill::new(dir.path());
    let mut part = spill.begin("part", 0);
    part.push(b"x").unwrap();
    let spilled = match part.finish().unwrap() {
        PartData::Disk(part) => part,
        PartData::Memory(_) => panic!("a zero threshold must spill"),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&spilled.path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "spill files must be owner-only");
    }
    drop(part);
    drop(spill);
    assert!(
        !spilled.path.exists(),
        "spill file was not registered for cleanup"
    );
}
