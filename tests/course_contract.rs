use carrel_rs::api;
mod support;

use axum::Router;
use carrel_rs::api::event_hub::EventHub;
use carrel_rs::api::jobs::{InProcessExecutor, Job, JobStore};
use carrel_rs::exam::store::now_iso;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use support::*;

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn router_with_store(state: carrel_rs::app::AppState, store: JobStore) -> Router {
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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

fn seeded_job(id: &str, course: &str, status: &str) -> Job {
    Job {
        id: id.to_owned(),
        kind: "lesson.create".to_owned(),
        course: course.to_owned(),
        params: serde_json::Map::new(),
        title: id.to_owned(),
        status: serde_json::from_value(serde_json::Value::String(status.to_owned()))
            .expect("valid job status"),
        created: "2026-11-20T10:00:00Z".to_owned(),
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

fn today_str() -> String {
    now_iso().chars().take(10).collect()
}

fn set_exam_date(root: &Path, date: &str) {
    let path = root.join("C").join("study").join("course.json");
    let mut course: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    course["exam_date"] = json!(date);
    std::fs::write(path, serde_json::to_vec(&course).unwrap()).unwrap();
}

fn write_progress(root: &Path, concepts: Value, today: &str) {
    let progress =
        json!({"course": "C", "updated": format!("{today}T12:00:00Z"), "concepts": concepts});
    std::fs::write(
        root.join("C")
            .join("study")
            .join("exam")
            .join("progress.json"),
        progress.to_string(),
    )
    .unwrap();
}

fn write_graded_attempt(root: &Path, today: &str, on20: f64) {
    let attempt = json!({
        "id": "att-graded", "course": "C", "mode": "exam", "kind": "exam", "status": "graded",
        "created": format!("{today}T10:00:00Z"), "limit_min": 20, "bank_version": 1,
        "items": [],
        "score": {"pts": on20, "max": 20.0, "on20": on20, "pending_items": 0},
    });
    let dir = root.join("C").join("study").join("exam").join("attempts");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("att-graded.json"), attempt.to_string()).unwrap();
}

fn write_materials(root: &Path, today: &str) {
    let materials = json!({
        "version": 1,
        "files": {
            "Cours1.pdf": {"size": 10, "first_seen": format!("{today}T08:00:00Z"), "planned": false},
            "Cours2.pdf": {"size": 10, "first_seen": format!("{today}T08:00:00Z"), "planned": true}
        },
        "rules": [
            {"path": "Cours1.pdf", "role": "course", "by": "ai", "why": "test"},
            {"path": "Cours2.pdf", "role": "course", "by": "ai", "why": "test"}
        ],
        "scanned": format!("{today}T08:00:00Z")
    });
    std::fs::write(
        root.join("C").join("study").join("materials.json"),
        materials.to_string(),
    )
    .unwrap();
}

#[test]
fn course_card_mastery_rounds_like_go() {
    use carrel_rs::api::course_cards::mastery;
    assert!((mastery(1, 3) - 0.067).abs() < 1e-9);
    assert!((mastery(4, 2) - 0.4).abs() < 1e-9);
    assert_eq!(mastery(0, 0), 0.0);
}

#[test]
#[allow(clippy::type_complexity)] // one tuple per Go pacing_test.go vector
fn course_card_daily_target_matches_go_cases() {
    use carrel_rs::api::course_cards::daily_target;
    let today = "2026-11-20";
    for date in ["", "2026-11-31", "20/11/2026", "2026-1-2"] {
        assert!(daily_target(date, today, 5, 2, 3).is_none(), "date {date}");
    }
    // name, exam date, lessons, due, new, days, left, today, due_today, reviews, minutes, status
    let cases: &[(
        &str,
        &str,
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
        &str,
    )] = &[
        ("past", "2026-11-19", 4, 2, 3, -1, 4, 0, 2, 2, 4, "past"),
        (
            "exam day",
            "2026-11-20",
            2,
            1,
            0,
            0,
            2,
            2,
            1,
            1,
            32,
            "exam_day",
        ),
        (
            "complete",
            "2026-12-20",
            0,
            0,
            0,
            30,
            0,
            0,
            0,
            0,
            0,
            "complete",
        ),
        (
            "on track",
            "2026-11-30",
            1,
            0,
            2,
            10,
            1,
            1,
            0,
            2,
            19,
            "on_track",
        ),
        (
            "tight by pace",
            "2026-11-21",
            3,
            2,
            0,
            1,
            3,
            3,
            2,
            2,
            49,
            "tight",
        ),
        (
            "tight by minutes",
            "2026-11-21",
            0,
            30,
            0,
            1,
            0,
            0,
            30,
            30,
            60,
            "tight",
        ),
        (
            "no due no new",
            "2026-11-30",
            2,
            0,
            0,
            10,
            2,
            1,
            0,
            0,
            15,
            "on_track",
        ),
        (
            "few new concepts",
            "2026-11-30",
            1,
            0,
            2,
            10,
            1,
            1,
            0,
            2,
            19,
            "on_track",
        ),
        (
            "review floor",
            "2026-11-30",
            5,
            0,
            30,
            10,
            5,
            1,
            0,
            3,
            21,
            "on_track",
        ),
        (
            "spread new",
            "2026-11-30",
            1,
            0,
            100,
            10,
            1,
            1,
            0,
            10,
            35,
            "on_track",
        ),
        (
            "last day",
            "2026-11-21",
            1,
            0,
            10,
            1,
            1,
            1,
            0,
            10,
            35,
            "on_track",
        ),
    ];
    for (name, date, lessons, due, new, days, left, l_today, due_today, reviews, minutes, status) in
        cases
    {
        let got = daily_target(date, today, *lessons, *due, *new)
            .unwrap_or_else(|| panic!("{name}: nil target"));
        assert_eq!(got.days_left, *days, "{name}");
        assert_eq!(got.lessons_left, *left, "{name}");
        assert_eq!(got.lessons_today, *l_today, "{name}");
        assert_eq!(got.due_today, *due_today, "{name}");
        assert_eq!(got.reviews_today, *reviews, "{name}");
        assert_eq!(got.minutes_today, *minutes, "{name}");
        assert_eq!(got.exam_date, *date, "{name}");
        assert_eq!(got.status.as_str(), *status, "{name}");
    }
    assert!(daily_target("2024-02-29", "2024-02-28", 1, 0, 0).is_some());
    assert!(daily_target("2026-02-29", today, 1, 0, 0).is_none());
}

#[tokio::test]
async fn courses_cards_derive_exam_and_material_stats() {
    let (dir, root) = build_library();
    let today = today_str();
    set_exam_date(&root, &today);
    write_progress(
        &root,
        json!({"c1": {"box": 4, "lapses": 0, "seen": 1, "confident_error": false, "history": [], "due": today}}),
        &today,
    );
    write_graded_attempt(&root, &today, 14.5);
    write_materials(&root, &today);

    let store = JobStore::default();
    store.insert(seeded_job("j-1", "C", "queued"));
    store.insert(seeded_job("j-2", "C", "done"));
    let router = router_with_store(app_state(dir.path()), store);
    let (status, body, _) = request(&router, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let cards = value(&body);
    let card = &cards[0];
    assert_eq!(card["stats"]["concepts"], 2);
    assert_eq!(card["stats"]["due"], 1);
    assert!((card["stats"]["mastery"].as_f64().unwrap() - 0.4).abs() < 1e-9);
    assert_eq!(card["stats"]["last_score"].as_f64(), Some(14.5));
    assert_eq!(card["running_jobs"], 1);
    assert_eq!(card["new_materials"], 1);
    assert_eq!(
        card["daily_target"],
        json!({
            "days_left": 0, "lessons_left": 1, "lessons_today": 1, "due_today": 1,
            "reviews_today": 1, "minutes_today": 17, "exam_date": today, "status": "exam_day"
        })
    );
}

#[tokio::test]
async fn course_detail_derives_weak_concepts() {
    let (dir, root) = build_library();
    let today = today_str();
    let concepts: Vec<Value> = (1..=13)
        .map(|i| {
            json!({"id": format!("c{i}"), "topic": "m1", "title": format!("C{i}"), "variants": []})
        })
        .collect();
    let bank = json!({"course": "C", "version": 1, "topics": [{"id": "m1", "title": "M1"}], "concepts": concepts});
    std::fs::write(
        root.join("C").join("study").join("exam").join("bank.json"),
        bank.to_string(),
    )
    .unwrap();
    let mut states = serde_json::Map::new();
    for i in 1..=13 {
        let box_index = if i == 13 { 5 } else { i % 3 + 1 };
        states.insert(
            format!("c{i}"),
            json!({
                "box": box_index, "lapses": i, "seen": i,
                "confident_error": i == 13,
                "history": [{"r": if i == 13 { 0.9 } else { 0.5 }}], "due": ""
            }),
        );
    }
    write_progress(&root, Value::Object(states), &today);

    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let detail = value(&body);
    let weak = detail["weak_concepts"].as_array().unwrap();
    let ids: Vec<&str> = weak.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        [
            "c13", "c12", "c9", "c6", "c3", "c10", "c7", "c4", "c1", "c11", "c8", "c5"
        ]
    );
    assert_eq!(weak[0]["box"], 5);
    assert_eq!(weak[0]["confident_error"], true);
    assert_eq!(weak[1]["box"], 1);
    assert_eq!(weak[1]["lapses"], 12);
}

#[tokio::test]
async fn courses_without_bank_keep_zero_stats() {
    let (dir, root) = build_library();
    std::fs::remove_file(root.join("C").join("study").join("exam").join("bank.json")).unwrap();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let cards = value(&body);
    assert_eq!(cards[0]["stats"]["concepts"], 0);
    assert_eq!(cards[0]["stats"]["due"], 0);
    assert_eq!(cards[0]["stats"]["mastery"].as_f64(), Some(0.0));
    assert!(cards[0]["stats"].get("last_score").is_none());
    assert_eq!(cards[0]["running_jobs"], 0);
    assert!(cards[0].get("daily_target").is_none());
    assert!(cards[0].get("new_materials").is_none());

    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let detail = value(&body);
    assert_eq!(detail["weak_concepts"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn courses_list_one_card() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["stats"]["concepts"], 2);
    assert_eq!(arr[0]["stats"]["lessons_planned"], 1);
    assert!(!arr[0]["next_lesson"].is_null());
}

#[tokio::test]
async fn course_detail_shape() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/api/courses/C", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["id"], "C");
    assert!(v.get("stats").is_some() && v["stats"].is_object());
    assert!(v.get("syllabus").is_some() && v["syllabus"].is_object());
    assert!(v.get("mission").is_some());
    assert!(v.get("weak_concepts").is_some() && v["weak_concepts"].is_array());
}

#[tokio::test]
async fn lesson_detail_markdown() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("# A"));
}

#[tokio::test]
async fn lesson_detail_concepts_match_go_shape() {
    let (dir, root) = build_library();
    std::fs::write(
        root.join("C")
            .join("study")
            .join("lessons")
            .join("0001-a")
            .join("lesson.json"),
        r#"{"id":"0001-a","module":"m1","title":"A","concepts":["c2","c1","ghost"]}"#,
    )
    .unwrap();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let detail = value(&body);
    let concepts = detail["concepts"].as_array().unwrap();
    let ids: Vec<&str> = concepts.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["c2", "c1", "ghost"]);
    assert_eq!(concepts[0]["title"], "C2");
    assert_eq!(concepts[1]["title"], "C1");
    assert_eq!(concepts[2]["title"], "ghost");
    assert!(concepts[2].get("box").is_none());
    assert!(concepts[2].get("due").is_none());
    assert!(detail.get("problems").is_none());
}

#[tokio::test]
async fn lesson_detail_concepts_include_box_and_due() {
    let (dir, root) = build_library();
    let today = today_str();
    write_progress(
        &root,
        json!({"c1": {"box": 0, "due": "2026-12-01"}}),
        &today,
    );
    std::fs::write(
        root.join("C")
            .join("study")
            .join("lessons")
            .join("0001-a")
            .join("lesson.json"),
        r#"{"id":"0001-a","module":"m1","title":"A","concepts":["c1","c2"]}"#,
    )
    .unwrap();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let concepts = value(&body)["concepts"].clone();
    assert_eq!(concepts[0]["box"], 0);
    assert_eq!(concepts[0]["due"], "2026-12-01");
    assert!(concepts[1].get("box").is_none());
    assert!(concepts[1].get("due").is_none());
}

#[tokio::test]
async fn lesson_detail_problems_for_broken_quiz() {
    let (dir, root) = build_library();
    std::fs::write(
        root.join("C")
            .join("study")
            .join("lessons")
            .join("0001-a")
            .join("lesson.en.md"),
        "# A\n\n```quiz\n{\"format\":\"short\"}\n```\n",
    )
    .unwrap();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let problems = value(&body)["problems"].as_array().unwrap().clone();
    assert!(
        problems
            .iter()
            .any(|p| p == "lessons/0001-a/lesson.en.md:3: quiz : quiz without id")
    );
    assert!(
        problems
            .iter()
            .any(|p| p == "lessons/0001-a/lesson.en.md:3: quiz : no prompt")
    );
    assert!(
        problems
            .iter()
            .any(|p| p == "lessons/0001-a/lesson.en.md:3: quiz : short quiz needs model_answer")
    );
}

#[tokio::test]
async fn courses_file_serves_last_modified_and_accept_ranges() {
    let (dir, _) = build_library();
    std::fs::write(dir.path().join("C/slides.pdf"), "x%PDF-1.7test").unwrap();
    let app = router(app_state(dir.path()));

    let (status, _, headers) =
        request(&app, "GET", "/api/courses/C/file?path=slides.pdf", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(
        headers.get("accept-ranges").map(|v| v.as_bytes()),
        Some(&b"bytes"[..])
    );
    assert!(headers.get("last-modified").is_some());
}

#[tokio::test]
async fn courses_file_if_modified_since_returns_304() {
    let (dir, _) = build_library();
    std::fs::write(dir.path().join("C/slides.pdf"), "x%PDF-1.7test").unwrap();
    let app = router(app_state(dir.path()));

    let (_, _, headers) =
        request(&app, "GET", "/api/courses/C/file?path=slides.pdf", &[], "").await;
    let lm = headers.get("last-modified").unwrap().to_str().unwrap();
    let (status, body, _) = request(
        &app,
        "GET",
        "/api/courses/C/file?path=slides.pdf",
        &[("If-Modified-Since", lm)],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
}

#[tokio::test]
async fn courses_file_range_returns_206_and_content_range() {
    let (dir, _) = build_library();
    std::fs::write(dir.path().join("C/slides.pdf"), "x%PDF-1.7test").unwrap();
    let app = router(app_state(dir.path()));

    let (status, body, headers) = request(
        &app,
        "GET",
        "/api/courses/C/file?path=slides.pdf",
        &[("Range", "bytes=1-4")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, b"%PDF");
    assert_eq!(
        headers.get("content-range").map(|v| v.as_bytes()),
        Some(&b"bytes 1-4/13"[..])
    );
    assert_eq!(
        headers.get("accept-ranges").map(|v| v.as_bytes()),
        Some(&b"bytes"[..])
    );
}

#[tokio::test]
async fn courses_file_unsatisfiable_range_returns_416() {
    let (dir, _) = build_library();
    std::fs::write(dir.path().join("C/slides.pdf"), "x%PDF-1.7test").unwrap();
    let app = router(app_state(dir.path()));

    let (status, _, headers) = request(
        &app,
        "GET",
        "/api/courses/C/file?path=slides.pdf",
        &[("Range", "bytes=999-1000")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        headers.get("content-range").map(|v| v.as_bytes()),
        Some(&b"bytes */13"[..])
    );
}
