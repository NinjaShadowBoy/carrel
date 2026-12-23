//! Run unchanged against full, minimal and mixed builds.
mod support;
use axum::http::StatusCode;
use carrel_rs::{api, config::Config};
use support::*;

#[tokio::test]
async fn selected_routes_match_the_embedded_ui_and_preserve_shared_state() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (dir, root) = build_library();
    let make_router = || api::app(app_state(dir.path()), std::path::PathBuf::new());
    let app = make_router();
    let (status, stamp, _) = request(&app, "GET", "/slices.txt", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stamp, env!("CARREL_MASK").as_bytes());
    for (enabled, path) in [
        (cfg!(feature = "assistant"), "/api/chat/turn"),
        (cfg!(feature = "analytics"), "/api/learning-analytics"),
        (cfg!(feature = "packages"), "/api/imports/pending"),
        (cfg!(feature = "notebook"), "/api/courses/C/export/notebook"),
        (cfg!(feature = "changelog"), "/api/changelog"),
        (cfg!(feature = "rewards"), "/api/study-days"),
        (cfg!(feature = "quotas"), "/api/providers/quotas"),
    ] {
        // GET on a POST-only route checks its presence without running a provider.
        let (status, _, _) = request(&app, "GET", path, &[], "").await;
        let expected = if !enabled {
            StatusCode::NOT_FOUND
        } else if path == "/api/chat/turn" {
            StatusCode::METHOD_NOT_ALLOWED
        } else {
            StatusCode::OK
        };
        assert_eq!(status, expected, "{path}");
    }
    Config::update_settings(br#"{"daily_goal":5,"study_sounds":true,"future_option":{"a":1}}"#)
        .unwrap();
    let (status, _, _) = request(
        &app,
        "PUT",
        "/api/courses/C/lessons/0001-a/progress",
        &[("Content-Type", "application/json")],
        r#"{"quiz":{"q1":{"answer":"A","correct":true}}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let path = root.join("C/study/lessons/0001-a/progress.json");
    let before = std::fs::read(&path).unwrap();
    drop(app);
    let reopened = make_router();
    let settings = Config::update_settings(br#"{"ui_lang":"fr"}"#).unwrap();
    assert_eq!(settings["daily_goal"], 5);
    assert_eq!(settings["study_sounds"], true);
    assert_eq!(settings["future_option"]["a"], 1);
    let (status, _, _) = request(&reopened, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(std::fs::read(path).unwrap(), before);
}
