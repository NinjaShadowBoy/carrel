// Offline contract for GET /api/usage: Go's jobs.Summarize over the in-process store.

use carrel_rs::{api, app};
mod support;

use axum::{Router, http::StatusCode};
use carrel_rs::api::event_hub::EventHub;
use carrel_rs::api::jobs::{InProcessExecutor, Job, JobStore, JobUsage};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use support::{app_state, build_library, request};

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn router_with_store(state: app::AppState, store: JobStore) -> Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    api::app_with_job_parts(
        state,
        web_dir,
        Arc::new(EventHub::default()),
        store.clone(),
        Arc::new(InProcessExecutor {
            store,
            events: Arc::new(EventHub::default()),
        }),
    )
}

fn job(
    id: &str,
    kind: &str,
    course: &str,
    provider: &str,
    status: &str,
    usage: Option<JobUsage>,
    usage_by_provider: Option<BTreeMap<String, JobUsage>>,
) -> Job {
    Job {
        id: id.to_owned(),
        kind: kind.to_owned(),
        course: course.to_owned(),
        params: Map::new(),
        title: id.to_owned(),
        status: serde_json::from_value(serde_json::Value::String(status.to_owned()))
            .expect("valid job status"),
        created: String::new(),
        started: None,
        finished: None,
        provider: provider.to_owned(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage,
        usage_by_provider,
        usage_by_model: None,
    }
}

/// The four-job fixture from Go's `TestSummarizeUsage`, with a cost estimate
/// flagged on `a` and `b` so the OR across groups is observable.
fn seeded() -> (tempfile::TempDir, Router) {
    let (dir, _) = build_library();
    let store = JobStore::default();

    let split = BTreeMap::from([
        (
            "claude".to_owned(),
            JobUsage {
                input_tokens: 60,
                output_tokens: 4,
                turns: Some(1),
                cost_estimated: Some(true),
                ..JobUsage::default()
            },
        ),
        (
            "codex".to_owned(),
            JobUsage {
                input_tokens: 40,
                output_tokens: 6,
                turns: Some(1),
                ..JobUsage::default()
            },
        ),
    ]);
    store.insert(job(
        "a",
        "lesson.create",
        "SD",
        "codex",
        "done",
        Some(JobUsage {
            input_tokens: 100,
            output_tokens: 10,
            turns: Some(2),
            cost_estimated: Some(true),
            ..JobUsage::default()
        }),
        Some(split),
    ));
    store.insert(job(
        "b",
        "thread.answer",
        "GDGE",
        "opencode",
        "failed",
        Some(JobUsage {
            input_tokens: 7,
            output_tokens: 1,
            cost_usd: Some(0.0),
            cost_estimated: Some(true),
            ..JobUsage::default()
        }),
        None,
    ));
    store.insert(job(
        "c",
        "thread.answer",
        "SD",
        "opencode",
        "done",
        Some(JobUsage {
            input_tokens: 3,
            output_tokens: 2,
            cache_read_tokens: Some(9),
            ..JobUsage::default()
        }),
        None,
    ));
    store.insert(job("d", "course.plan", "SD", "claude", "done", None, None));

    let router = router_with_store(app_state(dir.path()), store);
    (dir, router)
}

#[tokio::test]
async fn usage_sums_usage_bearing_jobs_by_course_provider_and_type() {
    let (_dir, router) = seeded();
    let (status, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let doc = value(&body);

    let total = &doc["total"];
    assert_eq!(total["input_tokens"], 110);
    assert_eq!(total["output_tokens"], 13);
    assert_eq!(total["cache_read_tokens"], 9);
    assert_eq!(total["turns"], 2);
    assert_eq!(total["cost_estimated"], true);
    assert_eq!(total["jobs"], 3, "failed b counts, nil-usage d does not");
    assert!(
        total.get("cost_usd").is_none(),
        "a zero cost sum must stay omitted"
    );

    let courses = &doc["by_course"];
    assert_eq!(courses.as_object().unwrap().len(), 2);
    assert_eq!(courses["SD"]["input_tokens"], 103);
    assert_eq!(courses["SD"]["output_tokens"], 12);
    assert_eq!(courses["SD"]["cache_read_tokens"], 9);
    assert_eq!(courses["SD"]["jobs"], 2);
    assert_eq!(courses["GDGE"]["input_tokens"], 7);
    assert_eq!(courses["GDGE"]["output_tokens"], 1);
    assert_eq!(courses["GDGE"]["cost_estimated"], true);
    assert_eq!(courses["GDGE"]["jobs"], 1, "failed b is included");

    let types = &doc["by_type"];
    assert_eq!(types.as_object().unwrap().len(), 2);
    assert_eq!(types["lesson.create"]["input_tokens"], 100);
    assert_eq!(types["lesson.create"]["output_tokens"], 10);
    assert_eq!(types["lesson.create"]["turns"], 2);
    assert_eq!(types["lesson.create"]["jobs"], 1);
    assert_eq!(types["thread.answer"]["input_tokens"], 10);
    assert_eq!(types["thread.answer"]["output_tokens"], 3);
    assert_eq!(types["thread.answer"]["cache_read_tokens"], 9);
    assert_eq!(types["thread.answer"]["jobs"], 2);
    assert!(
        types.get("course.plan").is_none(),
        "nil-usage d must not create a group"
    );

    let providers = &doc["by_provider"];
    assert_eq!(providers.as_object().unwrap().len(), 3);
    assert_eq!(providers["claude"]["input_tokens"], 60);
    assert_eq!(providers["claude"]["output_tokens"], 4);
    assert_eq!(providers["claude"]["turns"], 1);
    assert_eq!(providers["claude"]["cost_estimated"], true);
    assert_eq!(providers["claude"]["jobs"], 1);
    assert_eq!(providers["codex"]["input_tokens"], 40);
    assert_eq!(providers["codex"]["output_tokens"], 6);
    assert_eq!(providers["codex"]["turns"], 1);
    assert_eq!(providers["codex"]["jobs"], 1);
    assert!(
        providers["codex"].get("cost_estimated").is_none(),
        "an unset estimate stays omitted"
    );
    assert_eq!(providers["opencode"]["input_tokens"], 10);
    assert_eq!(providers["opencode"]["output_tokens"], 3);
    assert_eq!(providers["opencode"]["cache_read_tokens"], 9);
    assert_eq!(providers["opencode"]["cost_estimated"], true);
    assert_eq!(providers["opencode"]["jobs"], 2);
    let split_inputs = providers["claude"]["input_tokens"].as_i64().unwrap()
        + providers["codex"]["input_tokens"].as_i64().unwrap()
        + providers["opencode"]["input_tokens"].as_i64().unwrap();
    assert_eq!(split_inputs, total["input_tokens"].as_i64().unwrap());
}

#[tokio::test]
async fn usage_counts_jobs_past_the_list_cap() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    store.insert(job(
        "old",
        "thread.answer",
        "SD",
        "codex",
        "done",
        Some(JobUsage {
            input_tokens: 5,
            output_tokens: 2,
            ..JobUsage::default()
        }),
        None,
    ));
    for i in 0..100 {
        store.insert(job(
            &format!("fill-{i}"),
            "course.plan",
            "SD",
            "opencode",
            "done",
            None,
            None,
        ));
    }
    let router = router_with_store(app_state(dir.path()), store);

    let (status, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let doc = value(&body);
    assert_eq!(doc["total"]["input_tokens"], 5);
    assert_eq!(doc["by_provider"]["codex"]["jobs"], 1);
    assert!(doc["by_provider"].get("opencode").is_none());
}

#[tokio::test]
async fn usage_course_filter_limits_totals_and_all_groups() {
    let (_dir, router) = seeded();
    let (status, body, _) = request(&router, "GET", "/api/usage?course=SD", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let doc = value(&body);

    assert_eq!(doc["total"]["input_tokens"], 103);
    assert_eq!(doc["total"]["output_tokens"], 12);
    assert_eq!(doc["total"]["cache_read_tokens"], 9);
    assert_eq!(doc["total"]["cost_estimated"], true);
    assert_eq!(doc["total"]["jobs"], 2);
    assert_eq!(doc["by_course"].as_object().unwrap().len(), 1);
    assert_eq!(doc["by_course"]["SD"]["jobs"], 2);
    assert!(doc["by_course"].get("GDGE").is_none());
    assert_eq!(doc["by_type"].as_object().unwrap().len(), 2);
    assert_eq!(doc["by_type"]["lesson.create"]["input_tokens"], 100);
    assert_eq!(doc["by_type"]["thread.answer"]["input_tokens"], 3);
    assert_eq!(doc["by_type"]["thread.answer"]["jobs"], 1);
    assert_eq!(doc["by_provider"].as_object().unwrap().len(), 3);
    assert_eq!(doc["by_provider"]["claude"]["input_tokens"], 60);
    assert_eq!(doc["by_provider"]["codex"]["input_tokens"], 40);
    assert_eq!(doc["by_provider"]["opencode"]["input_tokens"], 3);
    assert_eq!(doc["by_provider"]["opencode"]["jobs"], 1);
    assert!(
        doc["by_provider"]["opencode"]
            .get("cost_estimated")
            .is_none(),
        "only b carried an estimate and it was filtered out"
    );

    let (status, body, _) = request(&router, "GET", "/api/usage?course=NOPE", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let empty = value(&body);
    assert_eq!(
        empty["total"],
        json!({"input_tokens": 0, "output_tokens": 0})
    );
    assert!(
        empty["total"].get("jobs").is_none(),
        "Go omits a zero jobs count"
    );
    assert_eq!(empty["by_course"], json!({}));
    assert_eq!(empty["by_provider"], json!({}));
    assert_eq!(empty["by_type"], json!({}));
}

#[tokio::test]
async fn usage_empty_provider_key_becomes_unknown() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    let split = BTreeMap::from([(
        String::new(),
        JobUsage {
            input_tokens: 5,
            output_tokens: 1,
            ..JobUsage::default()
        },
    )]);
    store.insert(job(
        "split",
        "lesson.create",
        "SD",
        "",
        "done",
        Some(JobUsage {
            input_tokens: 100,
            output_tokens: 10,
            ..JobUsage::default()
        }),
        Some(split),
    ));
    store.insert(job(
        "fallback",
        "thread.answer",
        "SD",
        "",
        "done",
        Some(JobUsage {
            input_tokens: 7,
            output_tokens: 2,
            ..JobUsage::default()
        }),
        Some(BTreeMap::new()),
    ));

    let router = router_with_store(app_state(dir.path()), store);
    let (status, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let doc = value(&body);
    assert_eq!(doc["by_provider"].as_object().unwrap().len(), 1);
    assert_eq!(doc["by_provider"]["unknown"]["input_tokens"], 12);
    assert_eq!(doc["by_provider"]["unknown"]["output_tokens"], 3);
    assert_eq!(doc["by_provider"]["unknown"]["jobs"], 2);
}

#[tokio::test]
async fn usage_by_model_split_does_not_double_count_provider_groups() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    let mut seeded = job(
        "split",
        "bank.build",
        "SD",
        "codex",
        "done",
        Some(JobUsage {
            input_tokens: 100,
            output_tokens: 10,
            ..JobUsage::default()
        }),
        Some(BTreeMap::from([(
            "codex".to_owned(),
            JobUsage {
                input_tokens: 60,
                output_tokens: 6,
                ..JobUsage::default()
            },
        )])),
    );
    seeded.usage_by_model = Some(BTreeMap::from([(
        "gpt-5".to_owned(),
        JobUsage {
            input_tokens: 60,
            output_tokens: 6,
            ..JobUsage::default()
        },
    )]));
    store.insert(seeded);

    let router = router_with_store(app_state(dir.path()), store);
    let (status, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let doc = value(&body);
    assert_eq!(doc["total"]["input_tokens"], 100);
    assert_eq!(doc["by_provider"]["codex"]["input_tokens"], 60);
    assert_eq!(doc["by_provider"].as_object().unwrap().len(), 1);
}
