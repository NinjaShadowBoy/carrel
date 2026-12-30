// Offline contract for the persistent analytics log and GET /api/analytics.

use carrel_rs::{analytics, api, remote};
mod support;

use axum::http::StatusCode;
use carrel_rs::analytics::AnalyticsStore;
use carrel_rs::api::analytics::{AnalyticsEvent, event_from_job};
use carrel_rs::api::event_hub::EventHub;
use carrel_rs::api::jobs::{Job, JobExecutor, JobStore, JobUsage};
use carrel_rs::jobexec::{JobRuntime, OfflineProvider};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use support::{app_state, build_library, request};

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn event(id: &str, task: &str, category: &str, course: &str, timestamp: &str) -> AnalyticsEvent {
    AnalyticsEvent {
        id: id.to_owned(),
        job_id: format!("j-{id}"),
        timestamp: timestamp.to_owned(),
        started: timestamp.to_owned(),
        finished: timestamp.to_owned(),
        task: task.to_owned(),
        category: category.to_owned(),
        status: "done".to_owned(),
        course: course.to_owned(),
        ..Default::default()
    }
}

#[test]
fn store_appends_jsonl_and_skips_malformed_lines() {
    let dir = tempfile::tempdir().unwrap();
    let store = AnalyticsStore::new(dir.path().join("jobs"));
    store
        .append(&event(
            "an-1",
            "bank.build",
            "exam",
            "C",
            "2026-01-02T03:04:05Z",
        ))
        .unwrap();
    store
        .append(&event(
            "an-2",
            "exam.grade",
            "exam",
            "SD",
            "2026-01-03T04:05:06Z",
        ))
        .unwrap();

    let path = dir.path().join("jobs").join("analytics.jsonl");
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(raw.ends_with('\n'));
    std::fs::write(&path, format!("\u{feff}{raw}{{not json\n\n[]\n")).unwrap();

    let read = store.read();
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].id, "an-1");
    assert_eq!(read[0].task, "bank.build");
    assert_eq!(read[1].id, "an-2");
    assert_eq!(read[1].course, "SD");
    assert!(
        AnalyticsStore::new(dir.path().join("missing"))
            .read()
            .is_empty()
    );
}

#[test]
fn event_from_job_maps_go_categories_and_derives_tokens_and_duration() {
    let mut params = Map::new();
    params.insert("lesson".to_owned(), Value::String("0001-a".to_owned()));
    let job = Job {
        id: "j-abc123".to_owned(),
        kind: "thread.answer".to_owned(),
        course: "SD".to_owned(),
        params,
        title: String::new(),
        status: carrel_rs::jobs::JobStatus::Done,
        created: String::new(),
        started: Some("2026-01-02T03:04:00Z".to_owned()),
        finished: Some("2026-01-02T03:05:30Z".to_owned()),
        provider: "opencode".to_owned(),
        model: "big-pickle".to_owned(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: Some(JobUsage {
            input_tokens: 100,
            output_tokens: 20,
            cache_read_tokens: Some(30),
            cache_write_tokens: Some(5),
            cached_output: Some(4),
            turns: Some(2),
            tool_calls: Some(3),
            duration_ms: Some(9000),
            cost_usd: Some(0.125),
            cost_estimated: Some(true),
            ..Default::default()
        }),
        usage_by_provider: None,
        usage_by_model: None,
    };

    let ev = event_from_job(&job);
    assert_eq!(ev.id, "an-abc123");
    assert_eq!(ev.job_id, "j-abc123");
    assert_eq!(ev.timestamp, "2026-01-02T03:05:30Z");
    assert_eq!(ev.started, "2026-01-02T03:04:00Z");
    assert_eq!(ev.finished, "2026-01-02T03:05:30Z");
    assert_eq!(ev.task, "thread.answer");
    assert_eq!(ev.category, "question");
    assert_eq!(ev.status, "done");
    assert_eq!(ev.course, "SD");
    assert_eq!(ev.lesson, "0001-a");
    assert_eq!(ev.provider, "opencode");
    assert_eq!(ev.model, "big-pickle");
    assert_eq!(ev.duration_ms, 90_000, "timestamps beat usage duration");
    assert_eq!(ev.llm_trips, 2, "trips fall back to turns");
    assert_eq!(ev.turns, 2);
    assert_eq!(ev.tool_calls, 3);
    assert_eq!(ev.input, 100);
    assert_eq!(ev.output, 20);
    assert_eq!(ev.cache_read, 30);
    assert_eq!(ev.cache_write, 5);
    assert_eq!(ev.cached_output, 4);
    assert_eq!(ev.total_tokens, 154, "cache writes are not double counted");
    assert!((ev.cost_usd - 0.125).abs() < f64::EPSILON);
    assert!(ev.cost_estimated);

    let mut estimated = job.clone();
    estimated.provider = "opencode".to_owned();
    estimated.model = "openai/gpt-5-20250807".to_owned();
    if let Some(usage) = estimated.usage.as_mut() {
        usage.input_tokens = 1000;
        usage.output_tokens = 100;
        usage.cache_read_tokens = None;
        usage.cache_write_tokens = None;
        usage.cached_output = None;
        usage.cost_usd = None;
        usage.cost_estimated = None;
    }
    let estimated_ev = event_from_job(&estimated);
    assert!(
        (estimated_ev.cost_usd - 0.00225).abs() < 1e-9,
        "estimated cost {}",
        estimated_ev.cost_usd
    );
    assert!(estimated_ev.cost_estimated);

    let mut unknown = estimated.clone();
    unknown.model = "totally-unknown-model".to_owned();
    let unknown_ev = event_from_job(&unknown);
    assert_eq!(unknown_ev.cost_usd, 0.0);
    assert!(!unknown_ev.cost_estimated);

    for (task, category) in [
        ("thread.answer", "question"),
        ("lesson.create", "lesson"),
        ("lesson.translate", "lesson"),
        ("diagram.redraw", "lesson"),
        ("reference.create", "lesson"),
        ("resources.find", "lesson"),
        ("course.plan", "course"),
        ("bank.build", "exam"),
        ("bank.extend", "exam"),
        ("exam.grade", "exam"),
        ("materials.digest", "digest"),
        ("materials.classify", "digest"),
        ("tools.plantuml", "other"),
    ] {
        let mut variant = job.clone();
        variant.kind = task.to_owned();
        assert_eq!(event_from_job(&variant).category, category, "task {task}");
    }
}

#[tokio::test]
async fn finished_jobs_reach_the_filtered_report() {
    let cfg = tempfile::tempdir().unwrap();
    analytics::init(cfg.path().join("jobs"));

    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let events = Arc::new(EventHub::default());
    let store = JobStore::default();
    let executor: Arc<dyn JobExecutor> = Arc::new(JobRuntime::new(
        state.clone(),
        store.clone(),
        events.clone(),
        Arc::new(OfflineProvider),
    ));
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let router = api::app_with_shared_parts(
        state,
        web_dir,
        events,
        store,
        executor,
        Arc::new(remote::RemoteState::default()),
    );

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"bank.build","course":"C","params":{}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let created = value(&body);
    assert_eq!(created["status"], "done");

    let (status, body, _) = request(&router, "GET", "/api/analytics", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let report = value(&body);
    assert_eq!(report["totals"]["jobs"], 1);
    assert_eq!(report["by_category"]["exam"]["jobs"], 1);
    assert_eq!(report["by_task"]["bank.build"]["jobs"], 1);
    assert_eq!(report["events"].as_array().unwrap().len(), 1);
    let ev = &report["events"][0];
    assert_eq!(
        ev["id"],
        format!(
            "an-{}",
            created["id"].as_str().unwrap().strip_prefix("j-").unwrap()
        )
    );
    assert_eq!(ev["job_id"], created["id"]);
    assert_eq!(ev["status"], "done");
    assert_eq!(ev["course"], "C");
    assert_eq!(ev["total_tokens"], 0);
    assert_eq!(ev["input"], 0);
    assert_eq!(ev["output"], 0);
    assert_eq!(ev["cost_usd"], 0.0);
    assert_eq!(report["facets"]["courses"], json!(["C"]));
    assert_eq!(report["facets"]["categories"], json!(["exam"]));
    let timestamp = ev["timestamp"].as_str().unwrap();
    let series = report["series"].as_array().unwrap();
    assert_eq!(series.len(), 1);
    assert_eq!(series[0]["bucket"], &timestamp[..10]);
    assert_eq!(series[0]["category"], "exam");
    assert_eq!(series[0]["runs"], 1);

    let (_, body, _) = request(&router, "GET", "/api/analytics?bucket=week", &[], "").await;
    let week = value(&body);
    let week_series = week["series"].as_array().unwrap();
    assert_eq!(week_series.len(), 1);
    let week_bucket = week_series[0]["bucket"].as_str().unwrap();
    assert_eq!(week_bucket.len(), 10, "week buckets are Monday dates");
    assert!(
        week_bucket <= &timestamp[..10],
        "week starts on or before the event day"
    );

    let (status, body, _) =
        request(&router, "POST", "/api/tools/plantuml/install", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK);
    let failed = value(&body);
    assert_eq!(failed["status"], "failed");
    let (_, body, _) = request(&router, "GET", "/api/analytics", &[], "").await;
    let report = value(&body);
    assert_eq!(report["totals"]["jobs"], 2, "failed jobs count too");
    assert_eq!(report["by_category"]["other"]["jobs"], 1);
    assert_eq!(
        report["by_course"]["other"]["jobs"], 1,
        "empty keys become other"
    );
    assert_eq!(report["facets"]["categories"], json!(["exam", "other"]));

    let (_, body, _) = request(&router, "GET", "/api/analytics?course=ZZZ", &[], "").await;
    let empty = value(&body);
    assert_eq!(empty["totals"]["jobs"], 0);
    assert_eq!(empty["by_category"], json!({}));
    assert_eq!(empty["events"], json!([]));
    assert_eq!(empty["series"], json!([]));
    assert_eq!(
        empty["facets"]["courses"],
        json!(["C"]),
        "facets come from all events, not the filtered set"
    );

    let (_, body, _) = request(&router, "GET", "/api/analytics?from=2999-01-01", &[], "").await;
    assert_eq!(value(&body)["totals"]["jobs"], 0);

    let (_, body, _) = request(
        &router,
        "GET",
        "/api/analytics?bucket=run&task=bank.build",
        &[],
        "",
    )
    .await;
    let runs = value(&body);
    assert_eq!(runs["totals"]["jobs"], 1);
    assert_eq!(runs["events"].as_array().unwrap().len(), 1);
    let series = runs["series"].as_array().unwrap();
    assert_eq!(series.len(), 1);
    assert_eq!(series[0]["bucket"], timestamp);
    assert_eq!(series[0]["task"], "bank.build");
    assert!(series[0].get("category").is_none());
    assert_eq!(series[0]["runs"], 1);
}

#[test]
fn backfill_dedupes_seeded_jobs_by_event_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = AnalyticsStore::new(dir.path().join("jobs"));
    store
        .append(&event(
            "an-existing",
            "bank.build",
            "exam",
            "C",
            "2026-01-01T00:00:00Z",
        ))
        .unwrap();

    let usage = JobUsage {
        input_tokens: 12,
        output_tokens: 3,
        ..JobUsage::default()
    };
    let seed = |id: &str, finished: bool, usage: Option<JobUsage>| Job {
        id: id.to_owned(),
        kind: "bank.build".to_owned(),
        course: "C".to_owned(),
        params: Map::new(),
        title: String::new(),
        status: carrel_rs::jobs::JobStatus::Done,
        created: String::new(),
        started: None,
        finished: finished.then(|| "2026-01-02T00:00:00Z".to_owned()),
        provider: "codex".to_owned(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage,
        usage_by_provider: None,
        usage_by_model: None,
    };
    let jobs = vec![
        seed("j-existing", true, Some(usage.clone())),
        seed("j-new", true, Some(usage.clone())),
        seed("j-open", false, None),
    ];
    carrel_rs::jobs::analytics::startup_backfill(&store, &jobs).unwrap();

    let events = store.read();
    let ids: Vec<&str> = events.iter().map(|ev| ev.id.as_str()).collect();
    assert_eq!(ids, ["an-existing", "an-new"]);
    assert_eq!(events[1].job_id, "j-new");
    assert_eq!(events[1].input, 12);
}

#[tokio::test]
async fn learning_analytics_route_skips_restricted_courses_and_forbids_direct_query() {
    let (dir, _) = build_library();
    let sec_study = dir.path().join("SEC").join("study");
    std::fs::create_dir_all(sec_study.join("exam")).unwrap();
    std::fs::write(
        sec_study.join("course.json"),
        serde_json::to_vec(&json!({
            "id": "SEC",
            "title": "Restricted Course",
            "primary_language": "en",
            "restricted": true
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        sec_study.join("exam").join("bank.json"),
        serde_json::to_vec(&json!({
            "concepts": [{"id": "secret-c", "topic": "t1", "title": "Secret Concept"}]
        }))
        .unwrap(),
    )
    .unwrap();

    let state = app_state(dir.path());
    let events = Arc::new(EventHub::default());
    let store = JobStore::default();
    let executor: Arc<dyn JobExecutor> = Arc::new(JobRuntime::new(
        state.clone(),
        store.clone(),
        events.clone(),
        Arc::new(OfflineProvider),
    ));
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web/dist");
    let router = api::app_with_shared_parts(
        state,
        web_dir,
        events,
        store,
        executor,
        Arc::new(remote::RemoteState::default()),
    );

    let (status, body, _) = request(&router, "GET", "/api/learning-analytics", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let report = value(&body);
    let course_ids: Vec<&str> = report["courses"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["id"].as_str())
        .collect();
    assert!(course_ids.contains(&"C"));
    assert!(!course_ids.contains(&"SEC"));
    let all_concepts = report["overview"]["total_concepts"].as_i64().unwrap();
    assert_eq!(report["forecast"].as_array().unwrap().len(), 30);
    assert_eq!(report["activity"].as_array().unwrap().len(), 90);

    let (status, body, _) = request(
        &router,
        "GET",
        "/api/learning-analytics?course=C&days=30",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let filtered = value(&body);
    assert_eq!(filtered["days"], 30);
    assert_eq!(filtered["activity"].as_array().unwrap().len(), 30);
    assert_eq!(
        all_concepts,
        filtered["overview"]["total_concepts"].as_i64().unwrap(),
        "restricted course SEC concepts must not contribute to aggregate total"
    );

    let (status, _, _) = request(
        &router,
        "GET",
        "/api/learning-analytics?course=SEC",
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
