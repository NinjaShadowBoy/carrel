mod support;

use axum::{Extension, http::StatusCode};
use carrel_rs::agent::detect::{DetectProbe, TestOutcome};
use std::sync::Arc;
use support::*;

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];
const PLANTUML_VERSION: &str = carrel_rs::visual::PLANTUML_VERSION;

/// Every id in `model::PROVIDER_IDS`.
const KNOWN_PROVIDERS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("opencode", "OpenCode"),
];

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

async fn post(router: &axum::Router, path: &str) -> (StatusCode, Vec<u8>) {
    let (status, body, _) = request(router, "POST", path, JSON, "{}").await;
    (status, body)
}

async fn job_count(router: &axum::Router) -> usize {
    let (status, body, _) = request(router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    value(&body).as_array().map_or(0, Vec::len)
}

/// Recursive file/folder listing: a CLI side effect would add an entry.
fn tree(root: &std::path::Path) -> Vec<String> {
    fn walk(base: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
            if path.is_dir() {
                walk(base, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[tokio::test]
async fn plantuml_install_queues_go_shaped_job() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));

    let (status, body) = post(&router, "/api/tools/plantuml/install").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["type"], "tools.plantuml");
    assert_eq!(
        job["title"],
        format!("Installing PlantUML {PLANTUML_VERSION}")
    );
    assert_eq!(
        job["params"],
        serde_json::json!({"version": PLANTUML_VERSION})
    );
    assert_eq!(job["status"], "queued");
    assert_eq!(job["course"], "");
    assert!(job["id"].as_str().is_some_and(|id| id.starts_with("j-")));
    assert!(job["created"].as_str().is_some_and(|s| s.contains('T')));
    assert!(job.get("log").is_none());
    assert!(job.get("error").is_none());

    let (status, listed, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let jobs = value(&listed);
    assert_eq!(jobs.as_array().map(Vec::len), Some(1));
    assert_eq!(jobs[0]["id"], job["id"]);
}

#[tokio::test]
async fn managed_provider_installs_queue_go_shaped_jobs() {
    let cases = [(
        "/api/tools/opencode/install",
        "tools.opencode",
        "Setting up free AI models (OpenCode)",
        "opencode",
    )];
    for (path, kind, title, provider) in cases {
        let (dir, _) = build_library();
        let router = router(app_state(dir.path()));
        let before = tree(dir.path());

        let (status, body) = post(&router, path).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path}: {}",
            String::from_utf8_lossy(&body)
        );
        let job = value(&body);
        assert_eq!(job["type"], kind, "{path}");
        assert_eq!(job["title"], title, "{path}");
        assert_eq!(job["params"], serde_json::json!({}), "{path}");
        assert_eq!(job["provider"], provider, "{path}");
        assert_eq!(job["status"], "queued", "{path}");
        assert_eq!(job["course"], "", "{path}");
        assert!(
            job["id"].as_str().is_some_and(|id| id.starts_with("j-")),
            "{path}"
        );
        assert_eq!(job_count(&router).await, 1, "{path}");

        // Downloads are jobs for the unported executor; no CLI/file side effects.
        assert_eq!(tree(dir.path()), before, "{path}");
    }
}

#[tokio::test]
async fn provider_test_rejects_unknown_ids() {
    for id in ["nope", "unknown", "claude-3"] {
        let (dir, _) = build_library();
        let router = router(app_state(dir.path()));
        let uri = format!("/api/providers/{id}/test");
        let (status, body) = post(&router, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "id: {id}");
        assert_eq!(value(&body)["error"], format!("unknown provider {id}"));
        assert_eq!(job_count(&router).await, 0);
    }
}

#[tokio::test]
async fn provider_test_known_ids_return_not_installed_shape() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let before = tree(dir.path());

    for (id, name) in KNOWN_PROVIDERS {
        let uri = format!("/api/providers/{id}/test");
        let (status, body) = post(&router, &uri).await;
        assert_eq!(status, StatusCode::OK, "id: {id}");
        let result = value(&body);
        assert_eq!(result["ok"], false, "id: {id}");
        assert_eq!(
            result["message"],
            format!("{name} is not installed"),
            "id: {id}"
        );
        assert!(result.get("model").is_none(), "id: {id}");
        assert_eq!(result["seconds"], 0.0, "id: {id}");
    }

    assert_eq!(job_count(&router).await, 0);
    assert_eq!(tree(dir.path()), before);
}

#[tokio::test]
async fn provider_signin_returns_204_for_known_and_400_for_unknown() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let before = tree(dir.path());

    for (id, _) in KNOWN_PROVIDERS {
        let uri = format!("/api/providers/{id}/signin");
        let (status, body) = post(&router, &uri).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "id: {id}");
        assert!(body.is_empty(), "id: {id}");
    }

    let (status, body) = post(&router, "/api/providers/nope/signin").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value(&body)["error"], "unknown provider nope");

    assert_eq!(job_count(&router).await, 0);
    assert_eq!(tree(dir.path()), before);
}

#[tokio::test]
async fn provider_test_uses_an_injected_probe_without_spawning_a_cli() {
    struct FakeProbe;

    impl DetectProbe for FakeProbe {
        fn find(&self, id: &str) -> Option<std::path::PathBuf> {
            (id == "codex").then(|| std::path::PathBuf::from("C:/fake/codex.exe"))
        }

        fn version(&self, _bin: &std::path::Path) -> String {
            "1.2.3".to_owned()
        }

        fn models(&self, _id: &str) -> Vec<String> {
            Vec::new()
        }

        fn test(&self, id: &str) -> TestOutcome {
            assert_eq!(id, "codex");
            TestOutcome::answered("ready".to_owned(), "gpt-5".to_owned(), 0.25)
        }
    }

    let (dir, _) = build_library();
    let router =
        router(app_state(dir.path())).layer(Extension(Arc::new(FakeProbe) as Arc<dyn DetectProbe>));
    let (status, body) = post(&router, "/api/providers/codex/test").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let result = value(&body);
    assert_eq!(result["ok"], true);
    assert_eq!(result["message"], "ready");
    assert_eq!(result["model"], "gpt-5");
    assert_eq!(result["seconds"], 0.25);
    assert_eq!(job_count(&router).await, 0);
}

#[cfg(feature = "quotas")]
#[tokio::test]
async fn quota_routes_only_call_the_probe_on_supported_explicit_refreshes() {
    use carrel_rs::agent::quota::QuotaWindow;
    use std::{
        path::{Path, PathBuf},
        sync::Mutex,
    };

    #[derive(Default)]
    struct QuotaProbe(Mutex<Vec<String>>);

    impl DetectProbe for QuotaProbe {
        fn find(&self, _id: &str) -> Option<PathBuf> {
            None
        }

        fn version(&self, _bin: &Path) -> String {
            String::new()
        }

        fn models(&self, _id: &str) -> Vec<String> {
            Vec::new()
        }

        fn refresh_quota(&self, id: &str) -> Vec<QuotaWindow> {
            self.0.lock().unwrap().push(id.to_owned());
            Vec::new()
        }
    }

    let probe = Arc::new(QuotaProbe::default());
    let (dir, _) = build_library();
    let router =
        router(app_state(dir.path())).layer(Extension(probe.clone() as Arc<dyn DetectProbe>));

    let (status, body, _) = request(&router, "GET", "/api/providers/quotas", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body), serde_json::json!({}));

    let (status, body) = post(&router, "/api/providers/aider/quota").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body), serde_json::json!([]));
    assert!(probe.0.lock().unwrap().is_empty());

    for id in ["codex", "copilot", "opencode"] {
        let (status, body) = post(&router, &format!("/api/providers/{id}/quota")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value(&body), serde_json::json!([]));
    }
    assert_eq!(*probe.0.lock().unwrap(), ["codex", "copilot", "opencode"]);
}

#[tokio::test]
async fn provider_signin_uses_injected_launcher_and_maps_errors() {
    use carrel_rs::agent::detect::SignInLauncher;
    use std::sync::Mutex;

    struct FakeLauncher(Mutex<Vec<String>>);

    impl SignInLauncher for FakeLauncher {
        fn sign_in(&self, id: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(id.to_owned());
            if id == "opencode" {
                Err("OpenCode needs no sign-in".to_owned())
            } else {
                Ok(())
            }
        }
    }

    let launcher = Arc::new(FakeLauncher(Mutex::new(Vec::new())));
    let (dir, _) = build_library();
    let router =
        router(app_state(dir.path())).layer(Extension(launcher.clone() as Arc<dyn SignInLauncher>));

    let (status, _) = post(&router, "/api/providers/codex/signin").await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = post(&router, "/api/providers/opencode/signin").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value(&body)["error"], "OpenCode needs no sign-in");
    assert_eq!(
        *launcher.0.lock().unwrap(),
        vec!["codex".to_owned(), "opencode".to_owned()]
    );
}

#[tokio::test]
async fn d2_and_pdf_install_queue_go_shaped_jobs() {
    let cases = [
        (
            "/api/tools/d2/install",
            "tools.d2",
            "Installing D2 diagram engine",
        ),
        (
            "/api/tools/pdf/install",
            "tools.pdf",
            "Installing PDF tools (Poppler)",
        ),
    ];
    for (path, kind, title) in cases {
        let (dir, _) = build_library();
        let router = router(app_state(dir.path()));
        let before = tree(dir.path());

        let (status, body) = post(&router, path).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path}: {}",
            String::from_utf8_lossy(&body)
        );
        let job = value(&body);
        assert_eq!(job["type"], kind);
        assert_eq!(job["title"], title);
        assert_eq!(job["status"], "queued");
        assert_eq!(job["course"], "");
        assert!(job["id"].as_str().is_some_and(|id| id.starts_with("j-")));
        assert_eq!(tree(dir.path()), before);
    }
}
