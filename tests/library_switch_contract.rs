use carrel_rs::config;
mod support;

use axum::http::StatusCode;
use serde_json::json;
use support::*;

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn canonical(path: &std::path::Path) -> String {
    path.canonicalize().unwrap().to_string_lossy().into_owned()
}

async fn post(router: &axum::Router, body: &str) -> (StatusCode, Vec<u8>) {
    let (status, body, _) = request(router, "POST", "/api/app/library", JSON, body).await;
    (status, body)
}

async fn course_ids(router: &axum::Router) -> Vec<String> {
    let (status, body, _) = request(router, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    value(&body)
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn library_switch_contract() {
    let _guard = ENV_LOCK.lock().await;
    let cfg_dir = tempfile::TempDir::new().unwrap();
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", cfg_dir.path());
    }

    let (first_dir, first_root) = build_library();
    let (second_dir, second_root) = build_library();
    std::fs::rename(second_root.join("C"), second_root.join("D")).unwrap();
    let router = router(app_state(first_root.as_path()));
    assert_eq!(course_ids(&router).await, vec!["C"]);

    // Switching to a second library makes its courses current and returns AppInfo.
    let second_display = canonical(&second_root);
    let (status, body) = post(&router, &json!({ "path": second_display }).to_string()).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let switched = value(&body);
    assert_eq!(switched["library"]["path"], second_display);
    let (status, app_body, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&app_body), switched);
    assert_eq!(course_ids(&router).await, vec!["D"]);

    // create: true materialises a missing library; without it the path is refused.
    let created = cfg_dir.path().join("created-library");
    assert!(!created.exists());
    let (status, body) = post(
        &router,
        &json!({ "path": created.to_string_lossy(), "create": true }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(created.is_dir());
    assert!(course_ids(&router).await.is_empty());

    let missing = cfg_dir.path().join("no-such-library");
    let (status, _) = post(
        &router,
        &json!({ "path": missing.to_string_lossy() }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!missing.exists());

    // Empty, relative and file paths are all invalid.
    let file = cfg_dir.path().join("not-a-folder.txt");
    std::fs::write(&file, "x").unwrap();
    for body in [
        json!({ "path": "" }).to_string(),
        json!({ "path": "relative/path" }).to_string(),
        json!({ "path": file.to_string_lossy() }).to_string(),
    ] {
        let (status, response) = post(&router, &body).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "body: {body}, response: {}",
            String::from_utf8_lossy(&response)
        );
    }

    // The extractor and the Content-Type middleware reject malformed requests.
    let (status, _) = post(&router, r#"{"path":"#).await;
    assert!(status.is_client_error(), "bad JSON status: {status}");
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/app/library",
        &[],
        &json!({ "path": second_display }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    // The last successful switch is persisted and reported by /api/app.
    let expected = canonical(&created);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(cfg_dir.path().join("config.json")).unwrap())
            .unwrap();
    assert_eq!(saved["recent_libraries"][0], expected);
    assert!(
        saved["recent_libraries"]
            .as_array()
            .unwrap()
            .contains(&json!(second_display))
    );
    let (status, app_body, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let info = value(&app_body);
    assert_eq!(info["library"]["path"], expected);
    assert_eq!(info["recent_libraries"], saved["recent_libraries"]);

    drop(second_dir);
    drop(first_dir);
}

#[tokio::test]
async fn recent_library_dedupe_cleans_paths_and_preserves_spelling() {
    let _guard = ENV_LOCK.lock().await;
    let cfg_dir = tempfile::TempDir::new().unwrap();
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", cfg_dir.path());
    }

    let (lib, root) = build_library();
    let (other_lib, other_root) = build_library();
    let stored = canonical(root.as_path());
    let other = canonical(other_root.as_path());
    // Windows compares paths case-insensitively; elsewhere a redundant `.` is
    // the spelling variant that must compare equal after cleaning.
    let variant = if cfg!(windows) {
        stored.to_uppercase()
    } else {
        format!("{stored}/./")
    };
    std::fs::write(
        cfg_dir.path().join("config.json"),
        json!({"recent_libraries": [variant, other.clone()]}).to_string(),
    )
    .unwrap();

    config::Config::add_recent_library(&stored).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(cfg_dir.path().join("config.json")).unwrap())
            .unwrap();
    let list = saved["recent_libraries"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!(list[0], json!(stored));
    assert_eq!(list[1], json!(other));

    drop(other_lib);
    drop(lib);
}
