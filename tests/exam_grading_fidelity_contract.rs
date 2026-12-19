mod support;

use axum::http::StatusCode;
use carrel_rs::exam::grade::{
    GradeOutput, GradePoint as InputGradePoint, ItemGrade, Misconception, apply_grades,
    validate_grades,
};
use carrel_rs::exam::grading;
use carrel_rs::exam::store::Store;
use carrel_rs::exam::{Attempt, Auto, Contest, Item};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use support::*;

const JSON: (&str, &str) = ("Content-Type", "application/json");

fn attempt_for(n: i64, q: Value, answer: Value) -> Attempt {
    let points = q
        .get("choice_points")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    Attempt {
        status: carrel_rs::exam::AttemptStatus::Submitted,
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
        status: carrel_rs::exam::AttemptStatus::Submitted,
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
    assert_eq!(attempt.status, carrel_rs::exam::AttemptStatus::Submitted);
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
        status: carrel_rs::exam::AttemptStatus::Submitted,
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
async fn grade_enqueues_provider_job_for_rubric_and_preserves_closed_credit() {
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
    // Item order is drawn randomly, so answer the served items by their `n`.
    let (_, opened) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    let items = opened["items"].as_array().expect("attempt items");
    let mcq_n = items
        .iter()
        .find(|item| item["q"]["format"] == "mcq")
        .expect("mcq item")["n"]
        .as_i64()
        .unwrap();
    let short_n = items
        .iter()
        .find(|item| item["q"]["format"] == "short")
        .expect("short item")["n"]
        .as_i64()
        .unwrap();
    submit_attempt(
        &router,
        &aid,
        &format!(
            r#"{{"items":[{{"n":{mcq_n},"answer":{{"choice":1}}}},{{"n":{short_n},"answer":{{"text":"NEVER-LEAK"}}}}]}}"#
        ),
    )
    .await;

    let (status, body) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["type"], "exam.grade");
    assert_eq!(body["status"], "queued");
    assert!(!serde_json::to_string(&body).unwrap().contains("NEVER-LEAK"));

    let jobs = grade_jobs_for(&router, &aid).await;
    assert_eq!(jobs.len(), 1, "one exam.grade job must be queued");
    assert_eq!(jobs[0]["status"], "queued");
    assert!(jobs[0].get("result").is_none());
    assert!(jobs[0].get("error").is_none());

    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(attempt["status"], "submitted");
    assert_eq!(attempt["score"]["pts"], 1.0);
    assert_eq!(attempt["score"]["pending_items"], 1);
    let items = attempt["items"].as_array().expect("attempt items");
    let mcq = items
        .iter()
        .find(|item| item["n"] == mcq_n)
        .expect("mcq item");
    assert_eq!(mcq["auto"]["pts"], 1.0);
    let short = items
        .iter()
        .find(|item| item["n"] == short_n)
        .expect("short item");
    assert_eq!(short["grading"]["status"], "pending");
}

#[tokio::test]
async fn pure_closed_submit_grades_immediately_without_llm_job() {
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
    // Item order is drawn randomly; answer each served item by its concept.
    let (_, opened) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    let answers: Vec<serde_json::Value> = opened["items"]
        .as_array()
        .expect("attempt items")
        .iter()
        .map(|item| {
            let choice = if item["concept"] == "c1" { 1 } else { 2 };
            serde_json::json!({"n": item["n"], "answer": {"choice": choice}})
        })
        .collect();
    submit_attempt(
        &router,
        &aid,
        &serde_json::json!({ "items": answers }).to_string(),
    )
    .await;

    // Submit already auto-graded every MCQ and never enqueued an LLM job.
    assert!(grade_jobs_for(&router, &aid).await.is_empty());
    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(attempt["status"], "graded");
    assert_eq!(attempt["score"]["pts"], 2.0);
    assert_eq!(attempt["score"]["max"], 2.0);
    assert_eq!(attempt["score"]["on20"], 20.0);
    assert_eq!(attempt["score"]["pending_items"], 0);
    assert_eq!(attempt["items"][0]["auto"]["pts"], 1.0);
    assert_eq!(attempt["items"][1]["auto"]["pts"], 1.0);
    assert!(root.join("C/study/exam/progress.json").is_file());

    // Calling POST /grade on an already-graded attempt still skips LLM jobs.
    let (status, job) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(job["type"], "exam.grade");
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], "already graded");
    assert!(grade_jobs_for(&router, &aid).await.is_empty());
}

#[tokio::test]
async fn legacy_unautograded_mcq_attempt_recovers_locally_without_llm() {
    let (dir, root) = build_library();
    let exam_dir = root.join("C/study/exam");
    std::fs::create_dir_all(exam_dir.join("attempts")).unwrap();
    let aid = "att-legacy-mcq";
    std::fs::write(
        exam_dir.join("attempts").join(format!("{aid}.json")),
        r#"{
            "id": "att-legacy-mcq",
            "course": "C",
            "mode": "screen",
            "kind": "exam",
            "status": "submitted",
            "created": "2026-11-28T01:36:34Z",
            "finished": "2026-11-28T01:43:58Z",
            "limit_min": 5,
            "bank_version": 1,
            "lang": "fr",
            "items": [
                {
                    "n": 1, "concept": "c1", "concept_title": "C1", "topic": "m1",
                    "variant": "c1.a", "points": 1.0, "sources": [],
                    "q": {"format": "mcq", "key": 1, "choice_points": 1},
                    "answer": {"choice": 1, "confidence": "sure"},
                    "grading": {"status": "error", "error": "the grader returned no grade for this item"}
                },
                {
                    "n": 2, "concept": "c2", "concept_title": "C2", "topic": "m2",
                    "variant": "c2.a", "points": 1.0, "sources": [],
                    "q": {"format": "mcq", "key": 0, "choice_points": 1},
                    "answer": {"choice": 2, "confidence": "unsure"},
                    "grading": {"status": "error", "error": "the grader returned no grade for this item"}
                }
            ],
            "score": {"pts": 0.0, "max": 2.0, "on20": 0.0, "pending_items": 2}
        }"#,
    )
    .unwrap();
    let router = router(app_state(dir.path()));

    let (status, job) = post_json(
        &router,
        &format!("/api/courses/C/exam/attempts/{aid}/grade"),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], "graded 2 item(s) locally");
    assert!(grade_jobs_for(&router, aid).await.is_empty());

    let (status, attempt) = get_json(&router, &format!("/api/courses/C/exam/attempts/{aid}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(attempt["status"], "graded");
    assert_eq!(attempt["score"]["pts"], 1.0);
    assert_eq!(attempt["score"]["max"], 2.0);
    assert_eq!(attempt["score"]["on20"], 10.0);
    assert_eq!(attempt["score"]["pending_items"], 0);
    assert_eq!(attempt["items"][0]["auto"]["pts"], 1.0);
    assert_eq!(attempt["items"][1]["auto"]["pts"], 0.0);
    assert!(attempt["items"][0].get("grading").is_none());
    assert!(attempt["items"][1].get("grading").is_none());
    assert!(exam_dir.join("progress.json").is_file());
}

#[test]
fn apply_grades_autogrades_legacy_screen_mcq_when_answers_map_is_empty() {
    let temp = tempfile::tempdir().unwrap();
    let store = grade_store(&temp);
    let attempt = Attempt {
        id: "att-screen-mcq".to_owned(),
        course: "C".to_owned(),
        mode: "screen".to_owned(),
        status: carrel_rs::exam::AttemptStatus::Submitted,
        created: "2026-11-28T01:36:34Z".to_owned(),
        finished: Some("2026-11-28T01:43:58Z".to_owned()),
        items: vec![Item {
            n: 1,
            concept: "c1".to_owned(),
            points: 1.0,
            q: json!({"format": "mcq", "key": 1, "choice_points": 1}),
            answer: json!({"choice": 1}),
            ..Item::default()
        }],
        ..Attempt::default()
    };
    store.save_attempt(&attempt).unwrap();

    let output: GradeOutput = serde_json::from_value(json!({
        "answers": {},
        "items": {"1": {"feedback": "Correct.", "points": []}},
        "misconceptions": [],
        "summary": "1/1"
    }))
    .unwrap();
    let res = apply_grades(&store, "att-screen-mcq", &output).unwrap();
    assert!(res.missing.is_empty());
    assert_eq!(res.attempt.status, carrel_rs::exam::AttemptStatus::Graded);
    assert_eq!(res.attempt.items[0].auto.as_ref().map(|a| a.pts), Some(1.0));
    assert_eq!(res.attempt.score.as_ref().map(|s| s.pts), Some(1.0));
}

#[test]
fn store_pending_lists_submitted_attempts_with_pending_items_only() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("C");
    let exam = course.join("study").join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::create_dir_all(exam.join("diagrams")).unwrap();
    std::fs::write(exam.join("diagrams").join("arch.d2"), "a -> b\n").unwrap();

    let write_attempt = |name: &str, body: &str| {
        std::fs::write(exam.join("attempts").join(name), body).unwrap();
    };
    write_attempt(
        "old.json",
        r#"{
            "id":"att-old","course":"C","mode":"screen","kind":"exam","status":"submitted",
            "created":"2026-01-01T00:00:00Z","limit_min":0,"bank_version":{},
            "items":[]
        }"#,
    );
    write_attempt(
        "main.json",
        r#"{
            "id":"att-main","course":"C","mode":"paper","kind":"exam","status":"submitted",
            "created":"2026-01-02T00:00:00Z","limit_min":0,"bank_version":{},
            "lang":"fr","needs_transcription":true,
            "items":[
                {"n":1,"concept":"c1","concept_title":{"en":"Architecture"},"topic":"m1",
                 "variant":"v1","points":2,"sources":["Cours1.pdf"],
                 "q":{"format":"short","prompt":{"en":"Describe"},
                      "rubric":[{"id":"r1","pts":2,"point":"x"}],"model_answer":"SECRET",
                      "diagram":{"src":"exam/diagrams/arch"}},
                 "answer":{"text":"SECRET"}},
                {"n":2,"concept":"c2","concept_title":"C2","topic":"m1","variant":"v2","points":1,"sources":[],
                 "q":{"format":"mcq","prompt":"Pick","options":[1,2],"key":1,"choice_points":1},
                 "answer":{"choice":1},"auto":{"pts":1.0,"max":1.0},"grading":{"status":"graded"}},
                {"n":3,"concept":"c3","concept_title":"C3","topic":"m1","variant":"v3","points":1,"sources":[],
                 "q":{"format":"open"},"answer":{"text":"no rubric"},"auto":{"pts":1,"max":1},
                 "contest":{"note":"challenge","at":"2026-01-03T00:00:00Z","resolution":""}}
            ]
        }"#,
    );
    write_attempt(
        "later.json",
        r#"{"id":"att-live","course":"C","mode":"screen","kind":"exam","status":"in_progress",
            "created":"2026-01-03T00:00:00Z","limit_min":0,"bank_version":{},"items":[]}"#,
    );

    let store = Store::new(exam.clone(), "C".to_owned(), "en".to_owned());
    let pending = store.pending().unwrap();
    assert_eq!(pending.len(), 2, "in_progress attempts are excluded");
    assert_eq!(pending[0].attempt, "att-old");
    assert!(
        pending[0].items.is_empty(),
        "zero-item attempts are still emitted"
    );
    assert_eq!(pending[0].lang, "");
    assert!(!pending[0].needs_transcription);

    assert_eq!(pending[1].attempt, "att-main");
    assert_eq!(pending[1].mode, "paper");
    assert_eq!(pending[1].lang, "fr");
    assert!(pending[1].needs_transcription);
    assert_eq!(pending[1].scans, store.scans_dir("att-main").unwrap());
    assert_eq!(pending[1].items.len(), 2, "done item 2 is excluded");

    let first = &pending[1].items[0];
    assert_eq!(first.n, 1);
    assert_eq!(first.concept_id, "c1");
    assert_eq!(first.format, "short");
    assert_eq!(first.concept, json!({"en": "Architecture"}));
    assert_eq!(first.diagram, Some(json!({"src": "exam/diagrams/arch"})));
    assert_eq!(first.diagram_source, "a -> b\n");
    assert_eq!(first.prompt, json!({"en": "Describe"}));
    assert!(first.options.is_null());
    assert!(first.key.is_null());
    assert_eq!(first.rubric, json!([{"id": "r1", "pts": 2, "point": "x"}]));
    assert_eq!(first.model_answer, json!("SECRET"));
    assert_eq!(first.sources, vec!["Cours1.pdf"]);
    assert_eq!(first.answer, json!({"text": "SECRET"}));
    assert!(first.auto.is_none());
    assert!(first.contest.is_none());

    let third = &pending[1].items[1];
    assert_eq!(third.n, 3);
    assert!(third.diagram.is_none());
    assert_eq!(third.diagram_source, "");
    assert_eq!(third.contest.as_ref().unwrap().resolution, "");
    let shape = serde_json::to_value(&pending).unwrap();
    let third_shape = &shape[1]["items"][1];
    for field in ["prompt", "options", "key", "rubric", "model_answer"] {
        assert!(
            third_shape[field].is_null(),
            "{field} must be present and null"
        );
    }
    assert_eq!(third_shape["auto"]["pts"], json!(1));
    assert_eq!(third_shape["auto"]["max"], json!(1));
    assert!(third_shape["contest"].is_object());

    let compact = serde_json::to_string(&pending).unwrap();
    let expected_prefix = "[{\"attempt\":\"att-old\",\"mode\":\"screen\",\"lang\":\"\",\"needs_transcription\":false,\"scans\":";
    assert!(compact.starts_with(expected_prefix), "{compact}");
    let item_text = &compact[compact.find("{\"n\":1,\"concept\":").unwrap()..];
    let mut last = 0;
    for field in [
        "\"n\":",
        "\"concept\":",
        "\"concept_id\":",
        "\"format\":",
        "\"diagram\":",
        "\"diagram_source\":",
        "\"prompt\":",
        "\"options\":",
        "\"key\":",
        "\"rubric\":",
        "\"model_answer\":",
        "\"sources\":",
        "\"answer\":",
        "\"auto\":",
        "\"contest\":",
    ] {
        let at = item_text
            .find(field)
            .unwrap_or_else(|| panic!("missing {field} in {item_text}"));
        assert!(at > last, "field {field} out of order in {item_text}");
        last = at;
    }
    let third_text = &compact[compact.find("{\"n\":3,").unwrap()..];
    assert!(!third_text.contains("\"diagram\""));
    assert!(!third_text.contains("\"diagram_source\""));
    assert!(!compact.contains("\"grading\""));
    assert!(!compact.contains("\"score\""));

    assert!(store.scans_dir("bad/id").is_err());
}

fn grade_store(temp: &tempfile::TempDir) -> Store {
    let exam = temp.path().join("C").join("study").join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        exam.join("bank.json"),
        json!({
            "course": "C",
            "version": 1,
            "concepts": [
                {"id": "c1", "title": "C1", "misconceptions": ["Known"]},
                {"id": "c2", "title": "C2"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    Store::new(exam, "C".to_owned(), "en".to_owned())
}

fn answer_map(fields: &[(&str, Value)]) -> BTreeMap<String, BTreeMap<String, Value>> {
    [(
        "1".to_owned(),
        fields
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )]
    .into_iter()
    .collect()
}

fn valid_grades() -> GradeOutput {
    GradeOutput {
        answers: answer_map(&[("choice", json!(1))]),
        items: [(
            "1".to_owned(),
            ItemGrade {
                points: vec![
                    InputGradePoint {
                        id: "r1".to_owned(),
                        award: 0.5,
                        ..InputGradePoint::default()
                    },
                    InputGradePoint {
                        id: "r2".to_owned(),
                        award: 1.0,
                        ..InputGradePoint::default()
                    },
                ],
                ..ItemGrade::default()
            },
        )]
        .into_iter()
        .collect(),
        misconceptions: Vec::new(),
        summary: String::new(),
    }
}

#[test]
fn grade_output_validation_rejects_bad_output_before_any_write() {
    let temp = tempfile::tempdir().unwrap();
    let store = grade_store(&temp);
    let attempt = Attempt {
        id: "att-validate".to_owned(),
        course: "C".to_owned(),
        status: carrel_rs::exam::AttemptStatus::Submitted,
        created: "2026-01-01T00:00:00Z".to_owned(),
        items: vec![Item {
            n: 1,
            points: 3.0,
            q: json!({"format": "short", "rubric": [
                {"id": "r1", "pts": 2}, {"id": "r2", "pts": 1}
            ]}),
            answer: json!({"text": "draft"}),
            ..Item::default()
        }],
        ..Attempt::default()
    };
    store.save_attempt(&attempt).unwrap();
    let path = store.attempts_dir().join("att-validate.json");
    let before = std::fs::read(&path).unwrap();
    let bank_before = std::fs::read(store.bank_path()).unwrap();

    let valid = valid_grades();
    assert!(validate_grades(&attempt, &valid).is_ok());

    let mut bad_award = valid.clone();
    bad_award.items.get_mut("1").unwrap().points[0].award = 0.3;
    let mut bad_rubric_id = valid.clone();
    bad_rubric_id.items.get_mut("1").unwrap().points[0].id = "zz".to_owned();
    let mut missing_point = valid.clone();
    missing_point.items.get_mut("1").unwrap().points.pop();
    let mut answers_item = valid.clone();
    answers_item.answers.insert(
        "99".to_owned(),
        [("choice".to_owned(), json!(1))].into_iter().collect(),
    );
    let mut items_item = valid.clone();
    items_item
        .items
        .insert("99".to_owned(), ItemGrade::default());
    let mut sorted_items = valid.clone();
    sorted_items
        .items
        .insert("99".to_owned(), ItemGrade::default());
    sorted_items
        .items
        .insert("88".to_owned(), ItemGrade::default());

    for (output, want) in [
        (bad_award, "item 1: award must be 0, 0.5 or 1"),
        (bad_rubric_id, "item 1: unknown rubric point \"zz\""),
        (missing_point, "item 1: rubric points not graded: [r2]"),
        (answers_item, "answers: no item 99"),
        (items_item, "no item 99"),
        (sorted_items, "no item 88"),
    ] {
        let error = apply_grades(&store, "att-validate", &output)
            .unwrap_err()
            .to_string();
        assert_eq!(error, want);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "rejected output wrote"
        );
        assert_eq!(
            std::fs::read(store.bank_path()).unwrap(),
            bank_before,
            "rejected output changed bank.json"
        );
    }
    assert!(
        !store.progress_path().exists(),
        "rejected output recomputed"
    );
}

#[test]
fn grade_output_shape_deserializes_with_optional_fields_absent() {
    let value = json!({
        "answers": {"1": {"choice": 2}},
        "items": {"2": {"points": [{"id": "r1", "award": 1}], "feedback": "ok",
                           "contest_resolution": "accepted"}},
        "misconceptions": [{"concept": "c1", "text": "wrong"}],
        "summary": "done"
    });
    let output: GradeOutput = serde_json::from_value(value).unwrap();
    assert_eq!(output.items["2"].points[0].evidence, "");
    assert_eq!(output.items["2"].feedback.as_deref(), Some("ok"));
    assert_eq!(
        output.items["2"].contest_resolution.as_deref(),
        Some("accepted")
    );
    assert_eq!(
        output.misconceptions,
        vec![Misconception {
            concept: "c1".to_owned(),
            text: "wrong".to_owned(),
        }]
    );
}

#[test]
fn grade_output_rejects_non_object_answers_at_decode_time() {
    for value in [
        json!({"answers": {"1": [1]}}),
        json!({"answers": {"1": "choice"}}),
        json!({"answers": []}),
    ] {
        assert!(
            serde_json::from_value::<GradeOutput>(value.clone()).is_err(),
            "invalid answers decoded: {value}"
        );
    }
}

#[test]
fn grade_apply_merges_answers_regrades_finalizes_and_records_misconceptions() {
    let temp = tempfile::tempdir().unwrap();
    let store = grade_store(&temp);
    let attempt = Attempt {
        id: "att-manual".to_owned(),
        course: "C".to_owned(),
        mode: "paper".to_owned(),
        status: carrel_rs::exam::AttemptStatus::Submitted,
        created: "2026-01-01T00:00:00Z".to_owned(),
        finished: Some("2026-01-01T00:10:00Z".to_owned()),
        needs_transcription: true,
        items: vec![
            Item {
                n: 1,
                concept: "c1".to_owned(),
                points: 2.0,
                q: json!({"format": "mcq", "key": 2, "choice_points": 2}),
                answer: json!({"choice": 1}),
                ..Item::default()
            },
            Item {
                n: 2,
                concept: "c2".to_owned(),
                points: 3.25,
                q: json!({"format": "short", "rubric": [
                    {"id": "r1", "pts": 2}, {"id": "r2", "pts": 1.25}
                ]}),
                answer: json!({"text": "draft"}),
                contest: Some(Contest {
                    note: "challenge".to_owned(),
                    at: "2026-01-02T00:00:00Z".to_owned(),
                    resolution: String::new(),
                }),
                ..Item::default()
            },
        ],
        ..Attempt::default()
    };
    store.save_attempt(&attempt).unwrap();

    let output: GradeOutput = serde_json::from_value(json!({
        "answers": {"1": {"choice": 2, "confidence": "sure"}},
        "items": {"2": {"points": [
            {"id": "r1", "award": 0.5, "evidence": "e"}, {"id": "r2", "award": 0.5}
        ], "feedback": "good", "contest_resolution": "accepted"}},
        "misconceptions": [
            {"concept": "c1", "text": "  Wrong idea  "},
            {"concept": "c1", "text": "wrong idea"},
            {"concept": "missing", "text": "ignored"}
        ],
        "summary": "done"
    }))
    .unwrap();

    let result = apply_grades(&store, "att-manual", &output).unwrap();
    assert!(result.missing.is_empty());
    let a = result.attempt;
    let score = a.score.as_ref().expect("finalized score");
    let line = format!(
        "{}: {}, {:.2}/20, pending {}",
        a.id, a.status, score.on20, score.pending_items
    );
    assert_eq!(line, "att-manual: graded, 13.83/20, pending 0");

    let saved = store.load_attempt("att-manual").unwrap();
    assert_eq!(
        saved.items[0].answer,
        json!({"choice": 2, "confidence": "sure"})
    );
    assert_eq!(saved.items[0].auto.as_ref().map(|auto| auto.pts), Some(2.0));
    assert!(saved.items[0].grading.is_none());
    let grading = saved.items[1].grading.as_ref().expect("rubric grade");
    assert_eq!(grading.status, carrel_rs::exam::GradingStatus::Graded);
    assert_eq!(grading.pts, Some(1.63));
    assert_eq!(grading.max, Some(3.25));
    assert_eq!(grading.points.as_ref().map(Vec::len), Some(2));
    assert_eq!(grading.feedback.as_deref(), Some("good"));
    assert_eq!(grading.grader.as_deref(), Some("manual"));
    assert!(
        grading
            .graded_at
            .as_deref()
            .is_some_and(|stamp| stamp.len() == 20 && stamp.ends_with('Z'))
    );
    assert_eq!(
        saved.items[1]
            .contest
            .as_ref()
            .map(|contest| contest.resolution.as_str()),
        Some("accepted")
    );
    assert!(!saved.needs_transcription);
    assert_eq!(score.pts, 3.63);
    assert_eq!(score.max, 5.25);

    let progress: Value =
        serde_json::from_slice(&std::fs::read(store.progress_path()).unwrap()).unwrap();
    assert_eq!(progress["concepts"]["c1"]["seen"], json!(1));
    assert_eq!(progress["concepts"]["c2"]["seen"], json!(1));

    let bank: Value = serde_json::from_slice(&std::fs::read(store.bank_path()).unwrap()).unwrap();
    assert_eq!(
        bank["concepts"][0]["misconceptions"],
        json!(["Known", "Wrong idea"])
    );
    assert_eq!(bank["concepts"][0]["updated"].as_str().unwrap().len(), 20);
    assert!(bank["concepts"][1].get("misconceptions").is_none());
}

#[test]
fn grade_apply_marks_items_without_a_grade_as_errors_and_lists_them() {
    let temp = tempfile::tempdir().unwrap();
    let store = grade_store(&temp);
    let attempt = Attempt {
        id: "att-partial".to_owned(),
        status: carrel_rs::exam::AttemptStatus::Submitted,
        created: "2026-01-01T00:00:00Z".to_owned(),
        items: (1..=2)
            .map(|n| Item {
                n,
                concept: "c1".to_owned(),
                points: 1.0,
                q: json!({"format": "short", "rubric": [{"id": "r1", "pts": 1}]}),
                answer: json!({"text": "draft"}),
                ..Item::default()
            })
            .collect(),
        ..Attempt::default()
    };
    store.save_attempt(&attempt).unwrap();

    let output: GradeOutput = serde_json::from_value(json!({
        "items": {"1": {"points": [{"id": "r1", "award": 1}]}}
    }))
    .unwrap();
    let result = apply_grades(&store, "att-partial", &output).unwrap();
    assert_eq!(result.missing, vec![2]);
    let skipped = if result.missing.is_empty() {
        String::new()
    } else {
        format!("not graded: {:?}", result.missing)
    };
    assert_eq!(skipped, "not graded: [2]");

    let saved = store.load_attempt("att-partial").unwrap();
    let error = saved.items[1].grading.as_ref().expect("error grading");
    assert_eq!(error.status, carrel_rs::exam::GradingStatus::Error);
    assert_eq!(
        error.error.as_deref(),
        Some("the grader returned no grade for this item")
    );
    assert!(error.pts.is_none());
    assert_eq!(saved.status, carrel_rs::exam::AttemptStatus::Submitted);
    assert_eq!(saved.score.as_ref().map(|score| score.pts), Some(1.0));
    assert_eq!(
        saved.score.as_ref().map(|score| score.pending_items),
        Some(1)
    );
}

#[test]
fn grade_apply_rejects_bad_attempt_id_without_writes() {
    let temp = tempfile::tempdir().unwrap();
    let store = grade_store(&temp);
    let bank_before = std::fs::read(store.bank_path()).unwrap();
    let output = GradeOutput {
        items: [("1".to_owned(), ItemGrade::default())]
            .into_iter()
            .collect(),
        ..GradeOutput::default()
    };
    let error = apply_grades(&store, "../att", &output).unwrap_err();
    assert_eq!(error.to_string(), "bad attempt id");
    assert_eq!(std::fs::read(store.bank_path()).unwrap(), bank_before);
    assert_eq!(std::fs::read_dir(store.attempts_dir()).unwrap().count(), 0);
    assert!(!store.progress_path().exists());
}

#[test]
fn finalize_keeps_the_score_max_unrounded() {
    let mut attempt = attempt_for(1, json!({"format": "short"}), json!({"text": "ok"}));
    attempt.items[0].points = 0.125;
    attempt.items[0].auto = Some(Auto {
        pts: 0.125,
        max: 0.125,
    });
    grading::finalize(&mut attempt);

    let score = attempt.score.as_ref().expect("score");
    assert_eq!(score.max, 0.125, "Go stores the raw maximum");
    assert_eq!(score.pts, 0.13);
}

#[test]
fn misconception_deduplication_folds_unicode_case() {
    let temp = tempfile::tempdir().unwrap();
    let store = grade_store(&temp);
    assert_eq!(
        store
            .add_misconceptions(&[("c1".to_owned(), " ÉCHEC ".to_owned())])
            .unwrap(),
        1
    );
    assert_eq!(
        store
            .add_misconceptions(&[("c1".to_owned(), "échec".to_owned())])
            .unwrap(),
        0
    );
    let bank: Value = serde_json::from_slice(&std::fs::read(store.bank_path()).unwrap()).unwrap();
    assert_eq!(
        bank["concepts"][0]["misconceptions"],
        json!(["Known", "ÉCHEC"])
    );
}
