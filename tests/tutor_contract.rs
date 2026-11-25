mod support;

use carrel_rs::{model, tutor};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};
use support::ConfigEnv;

fn session(id: &str, stamp: &str, turns: i64) -> model::TutorSession {
    model::TutorSession {
        provider: "codex".into(),
        id: id.into(),
        stamp: stamp.into(),
        turns,
        started: "2026-11-24T10:00:00Z".into(),
        updated: "2026-11-24T10:05:00Z".into(),
    }
}

#[test]
fn store_round_trip_and_missing_file() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let key = tutor::key(Path::new("/lib/C"), "0001-a", "");
    let file = cfg.path().join("tutor-sessions.json");

    assert_eq!(tutor::get(&key).unwrap(), None);
    assert!(!file.exists());

    let saved = session("s1", "en:1:2", 1);
    tutor::put(&key, &saved).unwrap();
    assert_eq!(tutor::get(&key).unwrap(), Some(saved.clone()));

    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(doc[key.as_str()]["provider"], "codex");
    assert_eq!(doc[key.as_str()]["id"], "s1");
    assert_eq!(doc[key.as_str()]["stamp"], "en:1:2");
    assert_eq!(doc[key.as_str()]["turns"], 1);
    assert_eq!(doc[key.as_str()]["started"], "2026-11-24T10:00:00Z");
    assert_eq!(doc[key.as_str()]["updated"], "2026-11-24T10:05:00Z");

    assert!(tutor::delete(&key).unwrap());
    assert_eq!(tutor::get(&key).unwrap(), None);
    assert!(!tutor::delete(&key).unwrap());
}

#[test]
fn bom_file_loads_and_malformed_file_is_empty() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let file = cfg.path().join("tutor-sessions.json");
    let key = tutor::key(Path::new("/lib/C"), "0001-a", "");

    let doc = serde_json::json!({ key.clone(): {
        "provider": "claude",
        "id": "s-bom",
        "stamp": "fr:2:3",
        "turns": 3,
        "started": "t0",
        "updated": "t1",
    }});
    std::fs::write(&file, format!("\u{feff}{doc}")).unwrap();
    let loaded = tutor::get(&key).unwrap().unwrap();
    assert_eq!(loaded.id, "s-bom");
    assert_eq!(loaded.provider, "claude");
    assert_eq!(loaded.turns, 3);

    std::fs::write(&file, b"\xef\xbb\xbfnot json").unwrap();
    assert_eq!(tutor::get(&key).unwrap(), None);
}

#[test]
fn stamp_invalidation_on_lesson_rewrite() {
    let lesson = tempfile::tempdir().unwrap();
    std::fs::write(lesson.path().join("lesson.fr.md"), "# A\n").unwrap();
    std::fs::write(lesson.path().join("lesson.en.md"), "# AA\n").unwrap();

    let stamp = tutor::lesson_stamp(lesson.path());
    assert!(stamp.starts_with("en:"), "sorted stamp: {stamp}");
    assert!(stamp.contains(",fr:"), "sorted stamp: {stamp}");
    assert!(tutor::fresh(&session("s", &stamp, 0), "codex", &stamp));

    // A rewritten translation changes both the size and the stamp.
    std::fs::write(lesson.path().join("lesson.fr.md"), "# A plus\n").unwrap();
    let rewritten = tutor::lesson_stamp(lesson.path());
    assert_ne!(rewritten, stamp);
    assert!(!tutor::fresh(&session("s", &stamp, 0), "codex", &rewritten));

    let mut changed_provider = session("s", &stamp, 0);
    changed_provider.provider = "claude".into();
    assert!(!tutor::fresh(&changed_provider, "codex", &stamp));
    assert!(!tutor::fresh(&session("s", &stamp, 8), "codex", &stamp));
}

#[test]
fn keys_are_isolated_per_course_and_lesson() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let a = tutor::key(Path::new("/lib/C"), "0001-a", "");
    let b = tutor::key(Path::new("/lib/C"), "0002-b", "");
    let c = tutor::key(Path::new("/lib/D"), "0001-a", "");
    let alice = tutor::key(Path::new("/lib/C"), "0001-a", "alice");
    let bob = tutor::key(Path::new("/lib/C"), "0001-a", "bob");

    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_eq!(tutor::key(Path::new("/lib/c"), "0001-a", ""), a);
    // Guest keys extend the owner key without changing it.
    assert_eq!(alice, format!("{a}|alice"));
    assert_eq!(bob, format!("{a}|bob"));
    assert_eq!(
        a,
        format!(
            "{}|0001-a",
            Path::new("/lib/C").to_string_lossy().to_lowercase()
        )
    );

    tutor::put(&a, &session("a", "s", 1)).unwrap();
    tutor::put(&b, &session("b", "s", 1)).unwrap();
    tutor::put(&c, &session("c", "s", 1)).unwrap();
    tutor::put(&alice, &session("alice", "s", 1)).unwrap();
    tutor::put(&bob, &session("bob", "s", 1)).unwrap();
    assert!(tutor::delete(&a).unwrap());

    assert_eq!(tutor::get(&a).unwrap(), None);
    assert_eq!(tutor::get(&b).unwrap().unwrap().id, "b");
    assert_eq!(tutor::get(&c).unwrap().unwrap().id, "c");
    assert_eq!(tutor::get(&alice).unwrap().unwrap().id, "alice");
    assert_eq!(tutor::get(&bob).unwrap().unwrap().id, "bob");
}

#[test]
fn followup_context_drops_session_material_and_builds_followup_prompt() {
    let vars = tutor::TutorVars {
        docs: vec![
            tutor::TutorDoc {
                title: "Lesson text".into(),
                body: "the full lesson".into(),
            },
            tutor::TutorDoc {
                title: "Course pages for the lesson".into(),
                body: "pages already in the session".into(),
            },
            tutor::TutorDoc {
                title: tutor::QUESTION_DOC_TITLE.into(),
                body: "new page for this question".into(),
            },
        ],
        context: BTreeMap::from([
            ("earlier".to_owned(), json!(["old threads"])),
            ("thread".to_owned(), json!("new thread")),
        ]),
    };

    let reduced = tutor::followup_context(&vars);
    assert_eq!(reduced.docs.len(), 1);
    assert_eq!(reduced.docs[0].title, tutor::QUESTION_DOC_TITLE);
    assert_eq!(reduced.docs[0].body, "new page for this question");
    assert!(!reduced.context.contains_key("earlier"));
    assert_eq!(reduced.context["thread"], json!("new thread"));

    let prompt = tutor::followup_prompt(&reduced);
    for phrase in [
        "This conversation is this lesson's tutor session",
        "Answer in the thread's language",
        "as I said above",
        "new page for this question",
    ] {
        assert!(prompt.contains(phrase), "missing {phrase:?}");
    }
    assert!(
        prompt.contains("new thread"),
        "the followup must keep the current thread: {prompt}"
    );
    assert!(!prompt.contains("the full lesson"));
    assert!(!prompt.contains("old threads"));
}
