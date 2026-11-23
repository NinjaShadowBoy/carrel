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

use api::exam_domain::grading;
use api::exam_domain::store::Store;
use api::exam_domain::{Attempt, Auto, Item};
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::path::Path;
use support::*;

const JSON: (&str, &str) = ("Content-Type", "application/json");

fn attempt_for(n: i64, q: Value, answer: Value) -> Attempt {
    let points = q
        .get("choice_points")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    Attempt {
        status: "submitted".to_owned(),
        items: vec![Item {
            n,
            points,
            q,
            answer,
            ..Item::default()
        }],
        ..Attempt::default()
    }
}

fn grade_auto(q: Value, answer: Value) -> Auto {
    let mut attempt = attempt_for(1, q, answer);
    grading::grade_locally(&mut attempt, "now").unwrap();
    attempt.items[0].auto.clone().expect("auto grade")
}

fn grade_error(n: i64, q: Value, answer: Value) -> String {
    let mut attempt = attempt_for(n, q, answer);
    grading::grade_locally(&mut attempt, "now")
        .unwrap_err()
        .to_string()
}

#[test]
fn code_trace_matches_go_norm_modes_keys_and_text_fallback() {
    for (name, mode, key, answer, want) in [
        (
            "default trimmed",
            "",
            json!("x = 1\ny = 2"),
            json!("x = 1   \ny = 2\t\n"),
            3.0,
        ),
        ("exact match", "exact", json!("a  b"), json!("a  b"), 3.0),
        ("exact mismatch", "exact", json!("a  b"), json!("a b"), 0.0),
        (
            "collapsed whitespace",
            "collapsed",
            json!("a   b\n c"),
            json!("a b c"),
            3.0,
        ),
        (
            "case insensitive",
            "case_insensitive",
            json!("X = 1\nY = 2"),
            json!(" x = 1   \ny = 2 "),
            3.0,
        ),
        (
            "crlf normalized",
            "",
            json!("x = 1\ny = 2"),
            json!("x = 1\r\ny = 2\r\n"),
            3.0,
        ),
        (
            "bare cr normalized",
            "trimmed",
            json!("x = 1\ny = 2"),
            json!("x = 1\ry = 2\r"),
            3.0,
        ),
    ] {
        let auto = grade_auto(
            json!({"format": "code_trace", "match": mode, "key": key, "choice_points": 3}),
            json!({"choice": answer}),
        );
        assert_eq!(auto.pts, want, "{name}");
        assert_eq!(auto.max, 3.0, "{name}");
    }

    let array_key = json!(["x = 1\ny = 2", "x=1; y=2"]);
    for (answer, want) in [("x=1; y=2", 2.0), ("x = 1\ny = 2", 2.0), ("nope", 0.0)] {
        let auto = grade_auto(
            json!({"format": "code_trace", "key": array_key.clone(), "choice_points": 2}),
            json!({"choice": answer}),
        );
        assert_eq!(auto.pts, want, "array key {answer:?}");
    }

    for (name, answer) in [
        ("text only", json!({"text": "x = 1\ny = 2"})),
        (
            "empty choice with text",
            json!({"choice": "", "text": "x = 1\ny = 2"}),
        ),
    ] {
        let auto = grade_auto(
            json!({"format": "code_trace", "key": "x = 1\ny = 2", "choice_points": 3}),
            answer,
        );
        assert_eq!(auto.pts, 3.0, "text fallback {name}");
    }
}

#[test]
fn parsons_matches_go_partial_indent_and_distractors() {
    let flat = json!([0, 2, 1]);
    let partial = json!([0, 2]);
    let indented = json!([
        {"line": 0, "indent": 0},
        {"line": 2, "indent": 1},
        {"line": 1, "indent": 2}
    ]);
    let wrong_indent = json!([
        {"line": 0, "indent": 0},
        {"line": 2, "indent": 2},
        {"line": 1, "indent": 2}
    ]);

    for (name, key, choice, points, want) in [
        ("flat exact", flat.clone(), json!([0, 2, 1]), 3, 3.0),
        ("flat one match", flat.clone(), json!([0, 1, 2]), 3, 1.0),
        ("flat no answer", flat.clone(), Value::Null, 3, 0.0),
        ("distractor in key", partial.clone(), json!([0, 2]), 2, 2.0),
        (
            "extra distractor penalized",
            partial.clone(),
            json!([0, 2, 1]),
            2,
            1.0,
        ),
        (
            "too many distractors",
            partial.clone(),
            json!([0, 2, 1, 1]),
            2,
            0.0,
        ),
        ("indented exact", indented.clone(), indented.clone(), 3, 3.0),
        (
            "indented wrong indent",
            indented.clone(),
            wrong_indent,
            3,
            2.0,
        ),
        (
            "indented needs indent objects",
            indented.clone(),
            json!([0, 2, 1]),
            3,
            0.0,
        ),
    ] {
        let auto = grade_auto(
            json!({"format": "parsons", "key": key, "choice_points": points}),
            if choice.is_null() {
                Value::Null
            } else {
                json!({"choice": choice})
            },
        );
        assert_eq!(auto.pts, want, "{name}");
        assert_eq!(auto.max, points as f64, "{name}");
    }
}

#[test]
fn hotspot_and_label_partial_credit() {
    for (name, q, answer, want) in [
        (
            "hotspot array partial",
            json!({"format": "hotspot", "key": ["a", "b", "c"], "choice_points": 3}),
            json!({"choice": ["a", "b", "x"]}),
            1.0,
        ),
        (
            "hotspot region fallback",
            json!({"format": "hotspot", "key": "a", "choice_points": 2}),
            json!({"region": "a"}),
            2.0,
        ),
        (
            "label partial",
            json!({"format": "label_diagram", "key": [0, 1, 2], "choice_points": 3}),
            json!({"choice": [0, 9, 9]}),
            1.0,
        ),
    ] {
        let auto = grade_auto(q, answer);
        assert_eq!(auto.pts, want, "{name}");
    }
}

#[test]
fn rubric_items_stay_pending_without_answer_leak() {
    let mut attempt = Attempt {
        status: "submitted".to_owned(),
        items: vec![
            Item {
                n: 1,
                points: 1.0,
                q: json!({"format": "mcq", "key": 1, "choice_points": 1}),
                answer: json!({"choice": 1}),
                ..Item::default()
            },
            Item {
                n: 2,
                points: 2.0,
                q: json!({
                    "format": "short",
                    "rubric": [{"id": "r1", "pts": 2, "point": "x"}],
                    "model_answer": "SECRET-EXACT"
                }),
                answer: json!({"text": "SECRET-EXACT"}),
                ..Item::default()
            },
            Item {
                n: 3,
                points: 3.0,
                q: json!({
                    "format": "open",
                    "rubric": [{"id": "r1", "pts": 3, "point": "x"}],
                    "model_answer": "SECRET-PARAPHRASE"
                }),
                answer: json!({"text": "a different wording"}),
                ..Item::default()
            },
        ],
        ..Attempt::default()
    };

    let error = grading::grade_locally(&mut attempt, "now")
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "item(s) [2 3] need AI grading: rubric points require a provider"
    );
    for leak in ["SECRET-EXACT", "SECRET-PARAPHRASE", "model_answer"] {
        assert!(!error.contains(leak), "error leaked {leak}: {error}");
    }
    assert_eq!(attempt.items[0].auto.as_ref().map(|a| a.pts), Some(1.0));
    assert!(attempt.items[1].grading.is_none());
    assert!(attempt.items[2].grading.is_none());
    let score = attempt.score.as_ref().expect("partial credit finalized");
    assert_eq!(score.pts, 1.0);
    assert_eq!(score.max, 6.0);
    assert_eq!(score.pending_items, 2);
    assert_eq!(attempt.status, "submitted");
}

#[test]
fn missing_keys_report_item_numbers() {
    for (n, q, answer) in [
        (
            7,
            json!({"format": "mcq", "choice_points": 1}),
            json!({"choice": 1}),
        ),
        (
            9,
            json!({"format": "multi", "choice_points": 2}),
            json!({"choice": [0]}),
        ),
    ] {
        let error = grade_error(n, q, answer);
        assert!(error.contains(&format!("item {n}")), "{error}");
        assert!(error.contains("no key or rubric"), "{error}");
    }
}

#[test]
fn store_persists_closed_credit_before_provider_error() {
    let dir = tempfile::tempdir().unwrap();
    let exam = dir.path().join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    let store = Store::new(exam, "C".to_owned(), "en".to_owned());
    let attempt = Attempt {
        id: "att-1".to_owned(),
        status: "submitted".to_owned(),
        items: vec![
            Item {
                n: 1,
                points: 1.0,
                q: json!({"format": "mcq", "key": 1, "choice_points": 1}),
                answer: json!({"choice": 1}),
                ..Item::default()
            },
            Item {
                n: 2,
                points: 2.0,
                q: json!({
                    "format": "open",
                    "rubric": [{"id": "r1", "pts": 2, "point": "x"}],
                    "model_answer": "SECRET"
                }),
                answer: json!({"text": "SECRET"}),
                ..Item::default()
            },
        ],
        ..Attempt::default()
    };
    store.save_attempt(&attempt).unwrap();

    let error = store.grade_locally("att-1").unwrap_err().to_string();
    assert!(
        error.contains("rubric points require a provider"),
        "{error}"
    );

    let saved = store.load_attempt("att-1").unwrap();
    assert_eq!(saved.items[0].auto.as_ref().map(|a| a.pts), Some(1.0));
    assert_eq!(saved.score.as_ref().map(|s| s.pts), Some(1.0));
    assert_eq!(saved.score.as_ref().map(|s| s.pending_items), Some(1));
}

async fn post_json(router: &axum::Router, uri: &str, body: &str) -> (StatusCode, Value) {
    let (status, bytes, _) = request(router, "POST", uri, &[JSON], body).await;
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn get_json(router: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let (status, bytes, _) = request(router, "GET", uri, &[], "").await;
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn create_attempt(router: &axum::Router) -> String {
    let (status, value) = post_json(
        router,
        "/api/courses/C/exam/attempts",
        r#"{"count":2,"lang":"both"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    value["id"].as_str().expect("attempt id").to_owned()
}

async fn submit_attempt(router: &axum::Router, aid: &str, answers: &str) {
    let (status, _) = post_json(
        router,
        &format!("/api/courses/C/exam/attempts/{aid}/submit"),
        answers,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

fn write_bank(root: &Path, bank: &str) {
    std::fs::write(
        root.join("C").join("study").join("exam").join("bank.json"),
        bank,
    )
    .unwrap();
}

async fn grade_jobs_for(router: &axum::Router, aid: &str) -> Vec<Value> {
    let (status, jobs) = get_json(router, "/api/jobs").await;
    assert_eq!(status, StatusCode::OK);
    jobs.as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|job| job["type"] == "exam.grade" && job["params"]["attempt"] == aid)
        .collect()
}

#[tokio::test]
async fn grade_returns_400_error_shape_with_one_retained_retry_job() {
    let (dir, root) = build_library();
    write_bank(
        &root,
        r#"{"course":"C","version":1,"topics":[],"concepts":[
            {"id":"c1","topic":"m1","title":"C1","sources":[],"variants":[
                {"id":"c1.a","format":"mcq","key":1,"choice_points":1,"model_answer":"M"}]},
            {"id":"c2","topic":"m2","title":"C2","sources":[],"variants":[
                {"id":"c2.a","format":"short","rubric":[{"id":"r1","pts":2,"point":"x"}],"model_answer":"NEVER-LEAK"}]}]}"#,
    );
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":1}},{"n":2,"answer":{"text":"NEVER-LEAK"}}]}"#,
    )
    .await;

    let (status, body) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body.as_object().map(|map| map.len()), Some(1));
    let error = body["error"].as_str().expect("error string");
    assert_eq!(
        error,
        "item(s) [2] need AI grading: rubric points require a provider"
    );
    assert!(!error.contains("NEVER-LEAK"), "error leaked the answer");

    let jobs = grade_jobs_for(&router, &aid).await;
    assert_eq!(jobs.len(), 1, "the retry job must remain");
    assert_eq!(jobs[0]["status"], "queued");
    assert!(jobs[0].get("result").is_none());
    assert!(jobs[0].get("error").is_none());

    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(attempt["status"], "submitted");
    assert_eq!(attempt["score"]["pts"], 1.0);
    assert_eq!(attempt["score"]["pending_items"], 1);
    assert_eq!(attempt["items"][0]["auto"]["pts"], 1.0);
    assert!(attempt["items"][1]["grading"].is_null());
}

#[tokio::test]
async fn grade_returns_200_result_on_pure_closed_success() {
    let (dir, root) = build_library();
    write_bank(
        &root,
        r#"{"course":"C","version":1,"topics":[],"concepts":[
            {"id":"c1","topic":"m1","title":"C1","sources":[],"variants":[
                {"id":"c1.a","format":"mcq","key":1,"choice_points":1}]},
            {"id":"c2","topic":"m2","title":"C2","sources":[],"variants":[
                {"id":"c2.a","format":"mcq","key":2,"choice_points":1}]}]}"#,
    );
    let state = app_state(dir.path());
    let router = router(state);
    let aid = create_attempt(&router).await;
    submit_attempt(
        &router,
        &aid,
        r#"{"items":[{"n":1,"answer":{"choice":1}},{"n":2,"answer":{"choice":2}}]}"#,
    )
    .await;

    let (status, job) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(job["type"], "exam.grade");
    assert_eq!(job["result"]["summary"], "graded 2 item(s) locally");
    assert_eq!(job["result"]["changed"], json!([]));

    let jobs = grade_jobs_for(&router, &aid).await;
    assert_eq!(jobs.len(), 1);
    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(attempt["status"], "graded");
    assert_eq!(attempt["score"]["pts"], 2.0);
    assert_eq!(attempt["score"]["max"], 2.0);
    assert_eq!(attempt["score"]["pending_items"], 0);
}
