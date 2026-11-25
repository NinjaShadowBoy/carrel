// Persisted remote devices/invites and real guest AI readouts, offline and
// deterministic: temp dirs, injected paths and in-process router calls only.

use carrel_rs::{api, remote};
mod support;

use axum::{
    Router,
    body::{Body, BodyDataStream},
    http::{HeaderMap, Request, StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use support::*;
use tokio_stream::StreamExt;
use tower::ServiceExt;

type Shared = Arc<remote::RemoteState>;

fn devices_path(root: &Path) -> PathBuf {
    root.join("config").join("devices.json")
}

fn harness(
    lib: &tempfile::TempDir,
    devices: &Path,
) -> (Router, Shared, Arc<api::event_hub::EventHub>) {
    let state = app_state(lib.path());
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let remote = Arc::new(remote::RemoteState::open(devices));
    let events = Arc::new(api::event_hub::EventHub::default());
    let router = api::app_with_shared(state, web_dir, events.clone(), remote.clone());
    (router, remote, events)
}

fn enable(shared: &Shared) {
    shared
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
}

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

fn drain(rx: &mut tokio::sync::broadcast::Receiver<String>) -> Vec<Value> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        out.push(value(raw.as_bytes()));
    }
    out
}

fn assert_device_event(event: &Value, id: &str) {
    assert_eq!(event["type"], "changed");
    assert_eq!(event["what"], "devices");
    assert_eq!(event["id"], id);
    assert!(event.get("course").is_none(), "unexpected course: {event}");
    assert!(event.get("cookie").is_none(), "unexpected cookie: {event}");
    assert!(event.get("secret").is_none(), "unexpected secret: {event}");
}

async fn post(
    router: &Router,
    uri: &str,
    body: &str,
    extra: &[(&str, &str)],
) -> (StatusCode, Vec<u8>, HeaderMap) {
    let mut headers = vec![("Content-Type", "application/json")];
    headers.extend_from_slice(extra);
    request(router, "POST", uri, &headers, body).await
}

fn cookie(headers: &HeaderMap) -> String {
    headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .split_once('=')
        .unwrap()
        .1
        .to_owned()
}

fn cookie_header(value: &str) -> String {
    format!("{}={}", api::remote_routes::DEVICE_COOKIE, value)
}

fn auth_headers(value: &str) -> Vec<(&'static str, String)> {
    vec![("Cookie", cookie_header(value))]
}

fn borrow_headers<'a>(headers: &'a [(&'a str, String)]) -> Vec<(&'a str, &'a str)> {
    headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

async fn open_events(router: &Router, issued: &str) -> BodyDataStream {
    let sse_request = Request::builder()
        .uri("/api/events")
        .header(header::HOST, "localhost:4517")
        .header(header::COOKIE, cookie_header(issued))
        .body(Body::empty())
        .unwrap();
    let stream: Response = router.clone().oneshot(sse_request).await.unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    let mut frames = stream.into_body().into_data_stream();
    let first = frames.next().await.unwrap().unwrap();
    assert_eq!(&text(&first), ": connected\n\n");
    frames
}

async fn pair_with_code(
    router: &Router,
    shared: &Shared,
    code: &str,
    scope: &str,
    learner: Option<&str>,
) -> (Value, String) {
    shared.set_codes([code]);
    let body = match learner {
        Some(learner) => format!(r#"{{"scope":"{scope}","learner":"{learner}"}}"#),
        None => format!(r#"{{"scope":"{scope}"}}"#),
    };
    let (status, body, _) = post(router, "/api/remote/pairing", &body, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let (status, body, headers) = post(
        router,
        "/api/remote/pair",
        &format!(r#"{{"code":"{code}","name":"Phone"}}"#),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    (value(&body), cookie(&headers))
}

async fn new_invite_code(router: &Router, shared: &Shared, code: &str, learner: &str) -> Value {
    shared.set_codes([code]);
    let body = format!(r#"{{"scope":"guest","learner":"{learner}"}}"#);
    let (status, body, _) = post(router, "/api/remote/invites", &body, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let invite = value(&body);
    assert_eq!(invite["code"], code);
    invite
}

#[tokio::test]
async fn missing_file_starts_empty_and_pair_writes_hash_only_json() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    assert!(!path.exists());

    let (router, shared, _) = harness(&lib, &path);
    let initial = shared.status();
    assert!(initial.error.is_none());
    assert!(initial.devices.is_empty());
    assert!(initial.invites.is_empty());

    enable(&shared);
    let (device, issued) = pair_with_code(&router, &shared, "persistpair", "study", None).await;
    let secret = issued.split_once('.').unwrap().1;

    let bytes = std::fs::read(&path).unwrap();
    let saved_file = value(&bytes);
    let devices = saved_file["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 1);
    let saved = &devices[0];
    assert_eq!(saved["id"], device["id"]);
    assert_eq!(saved["name"], "Phone");
    assert_eq!(saved["scope"], "study");
    assert!(saved["created"].is_string());
    assert!(saved["last_seen"].is_string());
    let hash = saved["hash"].as_str().unwrap();
    assert_eq!(hash.len(), 64);
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let snapshot = text(&bytes);
    assert!(!snapshot.contains(secret));
    assert!(!snapshot.contains("persistpair"));
    assert_eq!(shared.device_hashes(), vec![hash.to_owned()]);
}

#[tokio::test]
async fn restart_keeps_devices_invites_guest_and_codes() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, _) = harness(&lib, &path);
    enable(&shared);

    let (device, issued) = pair_with_code(&router, &shared, "qrold", "guest", Some("alice")).await;
    let invite = new_invite_code(&router, &shared, "guestinvite", "alice").await;
    assert_eq!(shared.status().invites.len(), 1);
    drop(router);
    drop(shared);

    let (router, shared, _) = harness(&lib, &path);
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let snapshot = value(&body);
    assert!(snapshot.get("error").is_none_or(Value::is_null));
    assert_eq!(snapshot["devices"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["invites"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["invites"][0]["id"], invite["id"]);

    let (_, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    let guests = value(&body);
    let list = guests["guests"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["learner"], "alice");
    assert_eq!(list[0]["devices"].as_array().unwrap().len(), 1);

    let headers = auth_headers(&issued);
    let (status, body, _) =
        request(&router, "GET", "/api/app", &borrow_headers(&headers), "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let app = value(&body);
    assert_eq!(app["device"]["id"], device["id"]);
    assert_eq!(app["device"]["learner"], "alice");

    let (status, body, _) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"guestinvite","name":"Tablet"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["learner"], "alice");

    let (status, body, _) = post(&router, "/api/remote/pair", r#"{"code":"qrold"}"#, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", text(&body));
    assert_eq!(shared.status().invites.len(), 0);
}

#[tokio::test]
async fn corrupt_store_fails_closed_and_bom_invalid_records_load() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();

    std::fs::write(&path, b"{").unwrap();
    let (router, shared, _) = harness(&lib, &path);
    let broken = shared.status();
    assert!(
        broken
            .error
            .is_some_and(|error| error.contains("devices.json"))
    );
    assert!(broken.devices.is_empty());
    assert!(matches!(
        shared.new_invite("study", ""),
        Err(remote::RemoteError::Store)
    ));
    assert!(matches!(
        shared.delete_guest("alice"),
        Err(remote::RemoteError::Store)
    ));
    let (status, body, _) = post(&router, "/api/remote/pair", r#"{"code":"any"}"#, &[]).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{}", text(&body));
    assert!(text(&body).contains("store"));

    for bad in [b"[]".as_slice(), br#"{"devices":{}}"#.as_slice()] {
        std::fs::write(&path, bad).unwrap();
        let opened = remote::RemoteState::open(&path);
        assert!(opened.status().error.is_some());
    }

    std::fs::write(&path, br#"{"invites":[]}"#).unwrap();
    let opened = remote::RemoteState::open(&path);
    assert!(opened.status().error.is_none());
    assert!(opened.status().devices.is_empty());

    let valid_path = lib.path().join("config").join("valid.json");
    let (valid_router, valid_shared, _) = harness(&lib, &valid_path);
    enable(&valid_shared);
    let (device, issued) =
        pair_with_code(&valid_router, &valid_shared, "validcode", "study", None).await;
    let mut document = value(&std::fs::read(&valid_path).unwrap());
    let devices = document["devices"].as_array_mut().unwrap();
    let valid = devices[0].clone();
    let mut no_id = valid.clone();
    no_id["id"] = json!("");
    let mut bad_scope = valid.clone();
    bad_scope["scope"] = json!("weird");
    devices.insert(0, json!({"id": "junk"}));
    devices.insert(1, no_id);
    devices.insert(2, bad_scope);
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(serde_json::to_string(&document).unwrap().as_bytes());
    std::fs::write(&path, &bytes).unwrap();

    let (router, shared, _) = harness(&lib, &path);
    let reloaded = shared.status();
    assert!(reloaded.error.is_none(), "{:?}", reloaded.error);
    assert_eq!(reloaded.devices.len(), 1);
    assert_eq!(reloaded.devices[0].id, device["id"]);
    let headers = auth_headers(&issued);
    let (status, body, _) =
        request(&router, "GET", "/api/app", &borrow_headers(&headers), "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["device"]["id"], device["id"]);
}

#[tokio::test]
async fn revoked_device_stays_revoked_after_restart_and_sse_ends() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, events) = harness(&lib, &path);
    enable(&shared);
    let (device, issued) = pair_with_code(&router, &shared, "ssecode", "study", None).await;

    let mut frames = open_events(&router, &issued).await;

    let device_id = device["id"].as_str().unwrap();
    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/remote/devices/{device_id}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    events.ping();
    assert!(
        frames.next().await.is_none(),
        "revoked device stream should end on tick"
    );

    drop(router);
    drop(shared);
    let (router, shared, _) = harness(&lib, &path);
    let headers = auth_headers(&issued);
    let (status, body, _) =
        request(&router, "GET", "/api/app", &borrow_headers(&headers), "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert!(value(&body).get("device").is_none());
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["devices"].as_array().unwrap().len(), 0);
    assert!(!shared.has_device(device_id));
}

#[tokio::test]
async fn guest_delete_revokes_devices_and_invites_across_restart() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, _) = harness(&lib, &path);
    enable(&shared);

    let (_, alice_cookie) =
        pair_with_code(&router, &shared, "alicepair", "guest", Some("alice")).await;
    let alice_invite = new_invite_code(&router, &shared, "aliceinvite", "alice").await;
    let bob_invite = new_invite_code(&router, &shared, "bobinvite", "bob").await;

    let (status, body, _) = request(&router, "DELETE", "/api/remote/guests/alice", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["ok"], true);
    let (_, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    let snapshot = value(&body);
    assert_eq!(snapshot["devices"].as_array().unwrap().len(), 0);
    assert_eq!(snapshot["invites"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["invites"][0]["id"], bob_invite["id"]);
    let saved = text(&std::fs::read(&path).unwrap());
    assert!(!saved.contains(alice_invite["id"].as_str().unwrap()));
    assert!(saved.contains(bob_invite["id"].as_str().unwrap()));

    drop(router);
    drop(shared);
    let (router, _, _) = harness(&lib, &path);
    let (_, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    assert_eq!(value(&body)["guests"].as_array().unwrap().len(), 0);

    let headers = auth_headers(&alice_cookie);
    let (status, body, _) =
        request(&router, "GET", "/api/app", &borrow_headers(&headers), "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert!(value(&body).get("device").is_none());

    let (status, _, _) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"aliceinvite"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body, _) = post(&router, "/api/remote/pair", r#"{"code":"bobinvite"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["learner"], "bob");
}

#[tokio::test]
async fn auto_generated_guest_id_passes_the_full_guest_path() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;

    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, _) = harness(&lib, &path);
    enable(&shared);

    let (device, cookie) = pair_with_code(&router, &shared, "autoguestcode", "guest", None).await;
    let learner = device["learner"].as_str().unwrap().to_owned();
    assert!(remote::valid_learner(&learner), "{learner}");
    assert!(learner.starts_with("g-"));
    assert_eq!(learner.len(), 14);

    let headers = auth_headers(&cookie);
    let borrowed = borrow_headers(&headers);
    let (status, body, _) = request(&router, "GET", "/api/app", &borrowed, "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let app = value(&body);
    assert_eq!(app["device"]["scope"], "guest");
    assert_eq!(app["device"]["learner"], learner);

    // The generated id must also survive as a real guest profile path.
    let write_headers = vec![
        ("Cookie", cookie_header(&cookie)),
        ("Content-Type", "application/json".to_owned()),
    ];
    let borrowed = borrow_headers(&write_headers);
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/courses/C/lessons/0001-a/progress",
        &borrowed,
        r#"{"status":"reading"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["status"], "reading");

    let (_, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    let guests = value(&body);
    let list = guests["guests"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["learner"], learner);
    assert_eq!(list[0]["has_data"], true);

    let uri = format!("/api/remote/guests/{learner}");
    let (status, body, _) = request(&router, "DELETE", &uri, &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["ok"], true);
}

#[tokio::test]
async fn failed_guest_delete_save_still_removes_profile_data() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;

    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, _) = harness(&lib, &path);
    enable(&shared);
    let (device, _) = pair_with_code(&router, &shared, "deletefail", "guest", Some("alice")).await;

    let data_dir = config.path().join("guests").join("alice");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(data_dir.join("progress.json"), "{}").unwrap();

    // Make the next save fail: devices.json is now a directory, so the
    // atomic rename cannot replace it.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();

    assert!(matches!(
        shared.delete_guest("alice"),
        Err(remote::RemoteError::Store)
    ));
    assert!(
        !data_dir.exists(),
        "guest data was orphaned by a failed save"
    );
    let (_, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    let devices = value(&body)["devices"].as_array().unwrap().clone();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0]["id"], device["id"]);
}

fn job(learner: &str, created: &str) -> api::jobs::Job {
    let mut params = serde_json::Map::new();
    params.insert("learner".to_owned(), Value::String(learner.to_owned()));
    api::jobs::Job {
        id: format!("j-{learner}-{created}"),
        kind: "lesson.create".to_owned(),
        course: "C".to_owned(),
        params,
        title: String::new(),
        status: "queued".to_owned(),
        created: created.to_owned(),
        started: None,
        finished: None,
        provider: String::new(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: None,
        usage_by_provider: None,
        usage_by_model: None,
    }
}

#[tokio::test]
async fn settings_driven_daily_ai_and_guest_ai_left_use_todays_jobs() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;
    let config_file = config.path().join("config.json");
    std::fs::write(&config_file, r#"{"settings":{"guest_daily_ai":3}}"#).unwrap();

    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, _) = harness(&lib, &path);
    enable(&shared);
    let (_, alice_cookie) =
        pair_with_code(&router, &shared, "aicode", "guest", Some("alice")).await;
    let (_, bob_cookie) = pair_with_code(&router, &shared, "bobcode", "guest", Some("bob")).await;

    for learner in ["alice", "alice", "bob"] {
        let body = format!(
            r#"{{"type":"lesson.create","course":"C","params":{{"learner":"{learner}"}}}}"#
        );
        let (status, body, _) = post(&router, "/api/jobs", &body, &[]).await;
        assert_eq!(status, StatusCode::OK, "{}", text(&body));
    }

    let (_, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    let guests = value(&body);
    assert_eq!(guests["daily_ai"], 3);
    let list = guests["guests"].as_array().unwrap();
    assert_eq!(list[0]["learner"], "alice");
    assert_eq!(list[0]["ai_used_today"], 2);
    assert_eq!(list[1]["learner"], "bob");
    assert_eq!(list[1]["ai_used_today"], 1);

    for (cookie, left) in [(&alice_cookie, 1), (&bob_cookie, 2)] {
        let headers = auth_headers(cookie);
        let (status, body, _) =
            request(&router, "GET", "/api/app", &borrow_headers(&headers), "").await;
        assert_eq!(status, StatusCode::OK, "{}", text(&body));
        let app = value(&body);
        assert_eq!(app["device"]["scope"], "guest");
        assert_eq!(app["guest_ai_left"], left);
    }

    std::fs::write(&config_file, r#"{"settings":{"guest_daily_ai":-5}}"#).unwrap();
    let (_, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    assert_eq!(value(&body)["daily_ai"], 0);
    let headers = auth_headers(&alice_cookie);
    let (_, body, _) = request(&router, "GET", "/api/app", &borrow_headers(&headers), "").await;
    assert_eq!(value(&body)["guest_ai_left"], 0);

    let store = api::jobs::JobStore::default();
    let today = api::jobs::now_iso();
    store.insert(job("alice", "2000-01-01T00:00:00Z"));
    store.insert(job("alice", &today));
    assert_eq!(store.count_today_for_learner("alice"), 1);
    assert_eq!(store.count_today_for_learner("bob"), 0);
}

#[tokio::test]
async fn fourth_guest_question_is_refused_and_owner_still_enqueues() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;
    std::fs::write(
        config.path().join("config.json"),
        r#"{"settings":{"guest_daily_ai":3}}"#,
    )
    .unwrap();

    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, _) = harness(&lib, &path);
    enable(&shared);
    let (_, alice_cookie) =
        pair_with_code(&router, &shared, "quotaalice", "guest", Some("alice")).await;
    let headers = auth_headers(&alice_cookie);
    let borrowed = borrow_headers(&headers);
    let question = r#"{"type":"thread.answer","course":"C","params":{"lesson":"0001-a","thread":"t-quota","learner":"alice"}}"#;

    for _ in 0..3 {
        let (status, body, _) = post(&router, "/api/jobs", question, &borrowed).await;
        assert_eq!(status, StatusCode::OK, "{}", text(&body));
    }

    let (status, body, _) = post(&router, "/api/jobs", question, &borrowed).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", text(&body));
    assert_eq!(
        value(&body)["error"],
        "today's AI questions for guests are used up; they come back tomorrow"
    );

    let (status, body, _) = request(&router, "GET", "/api/jobs", &borrowed, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        value(&body).as_array().unwrap().len(),
        3,
        "the refused question must not be queued"
    );

    let owner_question =
        r#"{"type":"thread.answer","course":"C","params":{"lesson":"0001-a","thread":"t-owner"}}"#;
    let (status, body, _) = post(&router, "/api/jobs", owner_question, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let (_, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(
        value(&body).as_array().unwrap().len(),
        4,
        "the owner is not subject to the guest quota"
    );
}

#[tokio::test]
async fn pair_publishes_changed_devices_with_paired_device_id() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, events) = harness(&lib, &path);
    enable(&shared);
    let mut rx = events.subscribe();

    let code = "devpaircode";
    let (device, issued) = pair_with_code(&router, &shared, code, "study", None).await;
    let device_id = device["id"].as_str().unwrap();
    let secret = issued.split_once('.').unwrap().1;

    let published = drain(&mut rx);
    assert_eq!(published.len(), 1, "unexpected events: {published:?}");
    assert_device_event(&published[0], device_id);
    let raw = published[0].to_string();
    assert!(!raw.contains(code), "pairing code leaked: {raw}");
    assert!(!raw.contains(secret), "cookie secret leaked: {raw}");
}

#[tokio::test]
async fn session_delete_publishes_changed_devices_with_caller_device_id() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, events) = harness(&lib, &path);
    enable(&shared);
    let (device, issued) = pair_with_code(&router, &shared, "sessioncode", "study", None).await;
    let device_id = device["id"].as_str().unwrap().to_owned();
    let mut rx = events.subscribe();

    let headers = auth_headers(&issued);
    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/remote/session",
        &borrow_headers(&headers),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let published = drain(&mut rx);
    assert_eq!(published.len(), 1, "unexpected events: {published:?}");
    assert_device_event(&published[0], &device_id);

    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/remote/session",
        &borrow_headers(&headers),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        drain(&mut rx).is_empty(),
        "revoked retry should not publish"
    );
}

#[tokio::test]
async fn guest_delete_publishes_changed_devices_for_each_revoked_device() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, events) = harness(&lib, &path);
    enable(&shared);

    let (alice1, _) = pair_with_code(&router, &shared, "alicecode1", "guest", Some("alice")).await;
    let (alice2, _) = pair_with_code(&router, &shared, "alicecode2", "guest", Some("alice")).await;
    let (bob, _) = pair_with_code(&router, &shared, "bobcode1", "guest", Some("bob")).await;
    let alice1_id = alice1["id"].as_str().unwrap().to_owned();
    let alice2_id = alice2["id"].as_str().unwrap().to_owned();
    let bob_id = bob["id"].as_str().unwrap().to_owned();
    let mut rx = events.subscribe();

    let (status, body, _) = request(&router, "DELETE", "/api/remote/guests/alice", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let published = drain(&mut rx);
    assert_eq!(published.len(), 2, "unexpected events: {published:?}");
    let mut ids: Vec<&str> = published
        .iter()
        .map(|event| event["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    let mut expected = vec![alice1_id.as_str(), alice2_id.as_str()];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    for event in &published {
        let id = event["id"].as_str().unwrap().to_owned();
        assert_device_event(event, &id);
    }
    assert!(!ids.contains(&bob_id.as_str()), "bob's id must not publish");

    let (status, body, _) = request(&router, "DELETE", "/api/remote/guests/nobody", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["ok"], true);
    assert!(
        drain(&mut rx).is_empty(),
        "unknown guest should not publish"
    );
}

#[tokio::test]
async fn invite_and_owner_device_revoke_publish_no_devices_event() {
    let _guard = lock_config_env().await;
    let (lib, _) = build_library();
    let path = devices_path(lib.path());
    let (router, shared, events) = harness(&lib, &path);
    enable(&shared);
    let (device, _) = pair_with_code(&router, &shared, "ownercode", "study", None).await;
    let mut rx = events.subscribe();

    let invite = new_invite_code(&router, &shared, "invitecode", "alice").await;
    assert!(drain(&mut rx).is_empty(), "invite should not publish");

    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/remote/invites/{}", invite["id"].as_str().unwrap()),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let (status, body, _) = request(
        &router,
        "DELETE",
        &format!("/api/remote/devices/{}", device["id"].as_str().unwrap()),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert!(
        drain(&mut rx).is_empty(),
        "invite revoke and owner device revoke must not publish"
    );
}

#[tokio::test]
async fn put_remote_persists_through_later_settings_and_library_writes() {
    let (lib, _) = build_library();
    let config_dir = lib.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _config_env = AsyncConfigEnv::set(&config_dir).await;

    // The devices store lives in the same temp config dir, so PUT /api/remote
    // has a real config.json to persist into.
    let (router, shared, _) = harness(&lib, &devices_path(lib.path()));
    let update =
        json!({"enabled": true, "port": 5123, "hosts": [" pc.local "], "local_only": false});
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/remote",
        &[("content-type", "application/json")],
        &update.to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["port"], 5123);
    assert!(shared.runtime().enabled);

    let config_file = config_dir.join("config.json");
    let saved = value(&std::fs::read(&config_file).unwrap());
    assert_eq!(saved["remote"]["enabled"], true);
    assert_eq!(saved["remote"]["port"], 5123);
    assert_eq!(saved["remote"]["hosts"], json!(["pc.local"]));
    assert_eq!(saved["remote"]["local_only"], false);

    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/app/settings",
        &[("content-type", "application/json")],
        r#"{"ui_lang":"fr","custom_key":"kept"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let saved = value(&std::fs::read(&config_file).unwrap());
    assert_eq!(saved["settings"]["custom_key"], "kept");
    assert_eq!(saved["remote"]["port"], 5123);
    assert_eq!(saved["remote"]["hosts"], json!(["pc.local"]));

    let other = tempfile::tempdir().unwrap();
    let (status, body, _) = request(
        &router,
        "POST",
        "/api/app/library",
        &[("content-type", "application/json")],
        &json!({"path": other.path().to_string_lossy()}).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let saved = value(&std::fs::read(&config_file).unwrap());
    assert_eq!(
        saved["recent_libraries"][0],
        json!(other.path().canonicalize().unwrap().to_string_lossy())
    );
    assert_eq!(saved["remote"]["enabled"], true);
    assert_eq!(saved["remote"]["port"], 5123);
    assert_eq!(saved["remote"]["hosts"], json!(["pc.local"]));
    assert_eq!(saved["remote"]["local_only"], false);
    assert_eq!(saved["settings"]["custom_key"], "kept");
}

#[tokio::test]
async fn put_remote_rolls_back_runtime_when_config_write_fails() {
    let (lib, _) = build_library();
    let config_dir = lib.path().join("config");
    // A directory at config.json makes the atomic rename fail deterministically.
    std::fs::create_dir_all(config_dir.join("config.json")).unwrap();
    let _config_env = AsyncConfigEnv::set(&config_dir).await;

    let (router, shared, _) = harness(&lib, &devices_path(lib.path()));
    let before = shared.runtime();
    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/remote",
        &[("content-type", "application/json")],
        r#"{"enabled":true,"port":5199}"#,
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{}", text(&body));
    let after = shared.runtime();
    assert_eq!(after.enabled, before.enabled);
    assert_eq!(after.port, before.port);
    assert_eq!(after.hosts, before.hosts);
    assert_eq!(after.local_only, before.local_only);
}

#[tokio::test]
async fn guest_directory_is_listed_with_data_and_deleted() {
    let config = tempfile::tempdir().unwrap();
    let _config_env = AsyncConfigEnv::set(config.path()).await;
    let guests_dir = config.path().join("guests");
    std::fs::create_dir_all(guests_dir.join("alice")).unwrap();
    std::fs::create_dir_all(guests_dir.join("Bad_Name")).unwrap();
    std::fs::write(guests_dir.join("bob"), "not a directory").unwrap();

    let state = remote::RemoteState::default();
    let listed = state.guests();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].learner, "alice");
    assert!(listed[0].has_data);
    assert!(listed[0].devices.is_empty());

    let (lib, _) = build_library();
    let (router, _, _) = harness(&lib, &devices_path(lib.path()));
    let (status, body, _) = request(&router, "DELETE", "/api/remote/guests/alice", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["ok"], true);
    assert!(!guests_dir.join("alice").exists());
    assert!(state.guests().is_empty());
    assert!(guests_dir.join("Bad_Name").is_dir());
    assert!(guests_dir.join("bob").is_file());
}
