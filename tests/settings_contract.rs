// Source modules are included wholesale by #[path]; unused helpers are expected here.
#![allow(dead_code)]

#[path = "../src/api/mod.rs"]
mod api;
#[path = "../src/app.rs"]
mod app;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/fsutil.rs"]
mod fsutil;
#[path = "../src/library.rs"]
mod library;
#[path = "../src/model.rs"]
mod model;

mod support;

use support::*;

#[tokio::test]
async fn settings_contract() {
    let cfg_dir = tempfile::TempDir::new().unwrap();
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", cfg_dir.path());
    }

    let (lib_dir, lib_root) = build_library();
    let _ = lib_dir;

    // 1. partial PUT returns full AppInfo with merged settings.
    let state = app_state(lib_root.as_path());
    let router = router(state);
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/app/settings",
        &[("Content-Type", "application/json")],
        r#"{"auto_grade":true,"ui_lang":"fr","custom_key":"kept"}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["settings"]["auto_grade"], true);
    assert_eq!(v["settings"]["ui_lang"], "fr");
    assert_eq!(v["settings"]["custom_key"], "kept");
    assert!(v.get("version").is_some());
    assert!(v.get("library").is_some());

    // 2. GET reflects persisted settings.
    let (status, body, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let got: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(got["settings"]["auto_grade"], true);
    assert_eq!(got["settings"]["ui_lang"], "fr");
    assert_eq!(got["settings"]["custom_key"], "kept");

    // reload proof
    let state2 = app_state(lib_root.as_path());
    let router2 = support::router(state2);
    let (status, body, _) = request(&router2, "GET", "/api/app", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let reloaded: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(reloaded["settings"]["auto_grade"], true);
    assert_eq!(reloaded["settings"]["ui_lang"], "fr");
    assert_eq!(reloaded["settings"]["custom_key"], "kept");

    // 3. config.json contains settings.
    let cfg_path = cfg_dir.path().join("config.json");
    assert!(cfg_path.is_file());
    let bytes = std::fs::read(&cfg_path).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["settings"]["auto_grade"], true);
    assert_eq!(doc["settings"]["ui_lang"], "fr");
    assert_eq!(doc["settings"]["custom_key"], "kept");

    // 4. invalid inputs.
    for payload in [r#"{"ui_lang":"de"}"#, r#"{"max_parallel_jobs":99}"#, "{"] {
        let (status, _, _) = request(
            &router2,
            "PUT",
            "/api/app/settings",
            &[("Content-Type", "application/json")],
            payload,
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
    }

    // 5. partial merge preserves other keys.
    let (status, body, _) = request(
        &router2,
        "PUT",
        "/api/app/settings",
        &[("Content-Type", "application/json")],
        r#"{"auto_grade":false}"#,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v5: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v5["settings"]["auto_grade"], false);
    assert_eq!(v5["settings"]["ui_lang"], "fr");
}
