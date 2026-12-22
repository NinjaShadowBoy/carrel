mod support;

use axum::http::StatusCode;
use support::*;

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn usage_zeroed_on_fresh_library() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let usage = value(&body);
    assert_eq!(usage["total"]["input_tokens"], 0);
    assert_eq!(usage["total"]["output_tokens"], 0);
    assert_eq!(usage["by_course"], serde_json::json!({}));
    assert_eq!(usage["by_provider"], serde_json::json!({}));
    assert_eq!(usage["by_type"], serde_json::json!({}));
}

#[tokio::test]
async fn analytics_zeroed_on_fresh_library() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/analytics", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let report = value(&body);
    assert!(
        report["generated_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert_eq!(report["totals"]["jobs"], 0);
    assert_eq!(report["totals"]["input"], 0);
    for key in [
        "by_category",
        "by_task",
        "by_model",
        "by_provider",
        "by_course",
    ] {
        assert_eq!(report[key], serde_json::json!({}), "key: {key}");
    }
    assert_eq!(report["series"], serde_json::json!([]));
    assert_eq!(report["events"], serde_json::json!([]));
    for key in ["courses", "tasks", "categories", "providers", "models"] {
        assert_eq!(report["facets"][key], serde_json::json!([]), "key: {key}");
    }
}

#[cfg(feature = "changelog")]
#[tokio::test]
async fn changelog_contract() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/changelog", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let changelog = value(&body);
    assert_eq!(changelog["version"], "test");
    let actual = changelog["markdown"].as_str().unwrap();
    let released = include_str!("../CHANGELOG.md");
    if env!("CARREL_VERSION") == env!("CARGO_PKG_VERSION") {
        assert_eq!(actual, released);
    } else {
        assert!(actual.contains(&format!("\n## {}\n", env!("CARREL_VERSION"))));
        assert!(actual.ends_with(&released[released.find("\n## ").unwrap()..]));
    }
}
