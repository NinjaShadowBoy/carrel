//! Lesson-detail fields derived from the lesson's own files and exam progress.
//! Ported from Go `app.lessonDetail` and `library.LessonProblems`.

use crate::exam::store::Store;
use crate::fsutil;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;

fn read_json(path: &Path) -> Option<Value> {
    fsutil::read_json_value(path)
}

/// Concepts listed by the lesson's own `lesson.json`, in that order. Titles come
/// from the exam bank with a plain-ID fallback; `box`/`due` come from exam
/// progress and are only present for IDs that have a state.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn concepts(course_dir: &Path, lid: &str, meta: &Value) -> Vec<Value> {
    concepts_for_learner(course_dir, "", lid, meta, "")
}

pub(super) fn concepts_for_learner(
    course_dir: &Path,
    course_id: &str,
    _lid: &str,
    meta: &Value,
    learner: &str,
) -> Vec<Value> {
    let bank_dir = course_dir.join("study").join("exam");
    let learner = learner.trim();
    let store = if !learner.is_empty()
        && crate::remote::valid_learner(learner)
        && fsutil::valid_name(course_id)
    {
        let data_dir = crate::config::config_dir()
            .join("guests")
            .join(learner)
            .join(course_id)
            .join("exam");
        Store::new_for_guest(data_dir, bank_dir, course_id.to_owned(), String::new())
    } else {
        Store::new(bank_dir, course_id.to_owned(), String::new())
    };
    let titles: HashMap<String, Value> = store
        .load_bank()
        .ok()
        .and_then(|bank| bank.get("concepts").and_then(Value::as_array).cloned())
        .map(|list| {
            list.iter()
                .filter_map(|c| {
                    let id = c.get("id")?.as_str()?;
                    let title = c.get("title")?.clone();
                    (!title.is_null()).then(|| (id.to_owned(), title))
                })
                .collect()
        })
        .unwrap_or_default();
    let states = read_json(&store.progress_path())
        .and_then(|p| p.get("concepts").and_then(Value::as_object).cloned());

    let ids: Vec<&str> = meta
        .get("concepts")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let mut concept = json!({
            "id": id,
            "title": titles.get(id).cloned().unwrap_or_else(|| Value::String(id.to_owned())),
        });
        // Go's ConceptState pointer is nil for a JSON null and for a missing ID.
        if let Some(state) = states
            .as_ref()
            .and_then(|map| map.get(id))
            .filter(|state| !state.is_null())
        {
            concept["box"] = json!(state.get("box").and_then(Value::as_i64).unwrap_or(0));
            // Go's `due` is `omitempty`: an empty due is not written.
            if let Some(due) = state
                .get("due")
                .and_then(Value::as_str)
                .filter(|due| !due.is_empty())
            {
                concept["due"] = json!(due);
            }
        }
        out.push(concept);
    }
    out
}

/// Validation errors of one lesson, or `None` when it is fine or absent.
pub(super) fn problems(course_dir: &Path, lid: &str) -> Option<Vec<String>> {
    crate::library::validate::lesson_problems(course_dir, lid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
        lesson: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let lesson = root.join("study").join("lessons").join("0001-a");
        std::fs::create_dir_all(&lesson).unwrap();
        std::fs::create_dir_all(root.join("study").join("exam")).unwrap();
        std::fs::write(
            lesson.join("lesson.json"),
            r#"{"id":"0001-a","title":"A","concepts":[]}"#,
        )
        .unwrap();
        std::fs::write(lesson.join("lesson.en.md"), "# A\n").unwrap();
        Fixture {
            _dir: dir,
            root,
            lesson,
        }
    }

    fn bank(f: &Fixture, value: &str) {
        std::fs::write(f.root.join("study").join("exam").join("bank.json"), value).unwrap();
    }

    fn progress(f: &Fixture, value: &str) {
        std::fs::write(
            f.root.join("study").join("exam").join("progress.json"),
            value,
        )
        .unwrap();
    }

    fn course(f: &Fixture, value: &str) {
        std::fs::write(f.root.join("study").join("course.json"), value).unwrap();
    }

    fn study_file(f: &Fixture, name: &str, value: &str) {
        std::fs::write(f.root.join("study").join(name), value).unwrap();
    }

    fn validate(f: &Fixture) -> crate::model::Validation {
        crate::library::validate::validate_course(&f.root)
    }

    #[test]
    fn concepts_keep_lesson_order_and_fall_back_to_plain_ids() {
        let f = fixture();
        bank(
            &f,
            r#"{"concepts":[{"id":"c1","title":"One"},{"id":"c2","title":"Two"},{"id":"c3","title":"Three"}]}"#,
        );
        let meta: Value = serde_json::from_str(r#"{"concepts":["c2","c1","ghost"]}"#).unwrap();
        let got = concepts(&f.root, "0001-a", &meta);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0]["id"], "c2");
        assert_eq!(got[0]["title"], "Two");
        assert_eq!(got[1]["id"], "c1");
        assert_eq!(got[2]["id"], "ghost");
        assert_eq!(got[2]["title"], "ghost");
        assert!(got[0].get("box").is_none() && got[0].get("due").is_none());
    }

    #[test]
    fn concepts_preserve_text_map_shape() {
        let f = fixture();
        bank(
            &f,
            r#"{"concepts":[{"id":"c1","title":{"fr":"Un","en":"One"}}]}"#,
        );
        let meta: Value = serde_json::from_str(r#"{"concepts":["c1"]}"#).unwrap();
        let got = concepts(&f.root, "0001-a", &meta);
        assert_eq!(got[0]["title"], json!({"fr": "Un", "en": "One"}));
    }

    #[test]
    fn concepts_include_box_and_due_only_for_states() {
        let f = fixture();
        bank(
            &f,
            r#"{"concepts":[{"id":"c1","title":"One"},{"id":"c2","title":"Two"}]}"#,
        );
        progress(
            &f,
            r#"{"concepts":{"c1":{"box":0,"due":"2026-12-01"},"c2":{"box":3,"due":""}}}"#,
        );
        let meta: Value = serde_json::from_str(r#"{"concepts":["c1","c2","c3"]}"#).unwrap();
        let got = concepts(&f.root, "0001-a", &meta);
        assert_eq!(got[0]["box"], 0);
        assert_eq!(got[0]["due"], "2026-12-01");
        assert_eq!(got[1]["box"], 3);
        assert!(got[1].get("due").is_none());
        assert!(got[2].get("box").is_none() && got[2].get("due").is_none());
    }

    #[test]
    fn concepts_without_bank_or_null_state_use_plain_ids() {
        let f = fixture();
        progress(&f, r#"{"concepts":{"c1":null}}"#);
        let meta: Value = serde_json::from_str(r#"{"concepts":["c1","c2"]}"#).unwrap();
        let got = concepts(&f.root, "0001-a", &meta);
        assert_eq!(got[0]["title"], "c1");
        assert_eq!(got[1]["title"], "c2");
        assert!(got[0].get("box").is_none());
    }

    #[test]
    fn problems_reports_broken_quiz_fields() {
        let f = fixture();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            "# A\n\n```quiz\n{\"format\":\"short\"}\n```\n",
        )
        .unwrap();
        let got = problems(&f.root, "0001-a").unwrap();
        assert!(
            got.iter().any(|e| e.contains("quiz : quiz without id")),
            "{got:?}"
        );
        assert!(
            got.iter().any(|e| e.contains("quiz : no prompt")),
            "{got:?}"
        );
        assert!(
            got.iter()
                .any(|e| e.contains("quiz : short quiz needs model_answer")),
            "{got:?}"
        );
        assert!(
            got.iter()
                .any(|e| e.contains("needs explanation or model_answer")),
            "{got:?}"
        );
    }

    #[test]
    fn problems_reports_duplicate_quiz_ids() {
        let f = fixture();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            concat!(
                "# A\n\n```quiz\n",
                "{\"id\":\"q1\",\"prompt\":\"P\",\"explanation\":\"E\"}\n```\n\n```quiz\n",
                "{\"id\":\"q1\",\"prompt\":\"P\",\"explanation\":\"E\"}\n```\n",
            ),
        )
        .unwrap();
        let got = problems(&f.root, "0001-a").unwrap();
        assert!(
            got.iter().any(|e| e.contains("duplicate quiz id q1")),
            "{got:?}"
        );
    }

    #[test]
    fn problems_reports_unterminated_fence() {
        let f = fixture();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            "# A\n\n```quiz\n{\"id\":\"q1\"}\n",
        )
        .unwrap();
        let got = problems(&f.root, "0001-a").unwrap();
        assert!(
            got.iter().any(|e| e.contains("unterminated quiz block")),
            "{got:?}"
        );
    }

    #[test]
    fn problems_reports_missing_meta_and_markdown() {
        let f = fixture();
        std::fs::remove_file(f.lesson.join("lesson.json")).unwrap();
        std::fs::remove_file(f.lesson.join("lesson.en.md")).unwrap();
        assert_eq!(
            problems(&f.root, "0001-a").unwrap(),
            vec![
                "lessons/0001-a/lesson.json: missing".to_owned(),
                "lessons/0001-a: no lesson.<lang>.md file".to_owned(),
            ]
        );
    }

    #[test]
    fn problems_reports_cross_language_quiz_mismatch() {
        let f = fixture();
        let quiz = |id: &str| {
            format!("```quiz\n{{\"id\":\"{id}\",\"prompt\":\"P\",\"explanation\":\"E\"}}\n```\n")
        };
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            format!("# A\n\n{}", quiz("q1")),
        )
        .unwrap();
        std::fs::write(
            f.lesson.join("lesson.fr.md"),
            format!("# A\n\n{}", quiz("q2")),
        )
        .unwrap();
        let got = problems(&f.root, "0001-a").unwrap();
        assert!(
            got.iter()
                .any(|e| e
                    .contains("quiz ids differ between lesson.en.md (q1) and lesson.fr.md (q2)")),
            "{got:?}"
        );
    }

    #[test]
    fn problems_reports_bad_lesson_timestamps() {
        let f = fixture();
        std::fs::write(
            f.lesson.join("lesson.json"),
            r#"{"id":"0001-a","title":"A","created":"yesterday","updated":"2026-01-01"}"#,
        )
        .unwrap();
        assert_eq!(
            problems(&f.root, "0001-a").unwrap(),
            vec!["lessons/0001-a/lesson.json: timestamps must be RFC 3339".to_owned()]
        );
    }

    #[test]
    fn problems_reports_source_link_escape_and_missing_file() {
        let f = fixture();
        std::fs::write(
            f.lesson.join("lesson.json"),
            r#"{"id":"0001-a","title":"A","primary_source":{"title":"S","url":"source:../../secret.pdf"}}"#,
        )
        .unwrap();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            "# A\n\nSee (source:missing.pdf).\n",
        )
        .unwrap();
        let got = problems(&f.root, "0001-a").unwrap();
        assert!(
            got.contains(
                &"lessons/0001-a/lesson.json: source link \"../../secret.pdf\" leaves the course folder".to_owned()
            ),
            "{got:?}"
        );
        assert!(
            got.contains(
                &"lessons/0001-a/lesson.en.md: source link \"missing.pdf\": file not found in the course folder".to_owned()
            ),
            "{got:?}"
        );
    }

    #[test]
    fn problems_reports_missing_diagram_source() {
        let f = fixture();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            "# A\n\n```diagram\n{\"src\":\"flow\"}\n```\n",
        )
        .unwrap();
        let got = problems(&f.root, "0001-a").unwrap();
        assert!(
            got.contains(
                &"lessons/0001-a/lesson.en.md:3: diagram flow: diagrams/flow (.d2, .fig.json, or .puml) not found".to_owned()
            ),
            "{got:?}"
        );
    }

    #[test]
    fn lesson_report_warns_on_unrendered_diagram() {
        let f = fixture();
        std::fs::create_dir_all(f.lesson.join("diagrams")).unwrap();
        std::fs::write(f.lesson.join("diagrams").join("flow.d2"), "shape\n").unwrap();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            "# A\n\n```diagram\n{\"src\":\"flow.d2\"}\n```\n",
        )
        .unwrap();
        let report = crate::library::validate::lesson_report(&f.root, "0001-a");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(
            report.warnings.contains(
                &"lessons/0001-a/lesson.en.md:3: diagram flow.d2: diagrams/flow.svg not rendered yet".to_owned()
            ),
            "{:?}", report.warnings
        );
    }

    #[test]
    fn lesson_report_warns_on_language_outside_course() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["fr"],"primary_language":"fr","mode":"materials"}"#,
        );
        let report = crate::library::validate::lesson_report(&f.root, "0001-a");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(
            report
                .warnings
                .contains(&"lessons/0001-a: lesson.en.md is not in a course language".to_owned()),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn lesson_report_warns_on_unknown_module_and_quiz_concept() {
        let f = fixture();
        std::fs::write(
            f.root.join("study").join("syllabus.json"),
            r#"{"modules":[{"id":"m1"}]}"#,
        )
        .unwrap();
        std::fs::write(
            f.lesson.join("lesson.json"),
            r#"{"id":"0001-a","title":"A","module":"ghost"}"#,
        )
        .unwrap();
        std::fs::write(
            f.lesson.join("lesson.en.md"),
            "# A\n\n```quiz\n{\"id\":\"q1\",\"format\":\"short\",\"prompt\":\"P\",\"model_answer\":\"M\"}\n```\n",
        )
        .unwrap();
        let report = crate::library::validate::lesson_report(&f.root, "0001-a");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(
            report.warnings.contains(
                &"lessons/0001-a/lesson.json: module ghost is not in the syllabus".to_owned()
            ),
            "{:?}",
            report.warnings
        );
        assert!(
            report
                .warnings
                .contains(&"lessons/0001-a/lesson.en.md:3: quiz q1 has no concept".to_owned()),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn problems_none_for_healthy_lesson() {
        let f = fixture();
        assert_eq!(problems(&f.root, "0001-a"), None);
    }

    #[test]
    fn validate_course_reports_exact_syllabus_errors_and_warnings() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["fr","en"],"primary_language":"fr","mode":"materials"}"#,
        );
        study_file(
            &f,
            "syllabus.json",
            r#"{
                "created":"yesterday",
                "modules":[
                    {"title":"skip"},
                    {"id":"m1","title":{"fr":"M1"},"lessons":[
                        {"title":"skip"},
                        {"id":"bad id!","created":"nope","title":"","summary":null}
                    ]},
                    {"id":"m1","title":{"fr":"dup"}},
                    {"id":"other","title":{"fr":"Other"}}
                ]
            }"#,
        );
        let got = validate(&f);
        assert_eq!(
            got.errors,
            vec![
                "syllabus.json: timestamps must be RFC 3339",
                "syllabus.json: module #1 has no id",
                "syllabus.json: module m1 lesson #1 has no id",
                "syllabus.json lesson bad id!: timestamps must be RFC 3339",
                "syllabus.json: lesson id \"bad id!\" must be a simple folder name",
                "syllabus.json: lesson bad id! has no title",
                "syllabus.json: duplicate module id m1",
            ]
        );
        assert_eq!(
            got.warnings,
            vec![
                "syllabus.json: module m1 title: no en text",
                "syllabus.json: lesson bad id! title: no fr text",
                "syllabus.json: lesson bad id! title: no en text",
                "syllabus.json: lesson bad id! lists no concepts",
                "syllabus.json: module m1 title: no en text",
                "syllabus.json: module id \"other\" is reserved for lessons outside the syllabus",
                "syllabus.json: module other title: no en text",
            ]
        );
    }

    #[test]
    fn validate_course_checks_summary_only_when_present() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["fr","en"],"primary_language":"fr","mode":"materials"}"#,
        );
        study_file(
            &f,
            "syllabus.json",
            r#"{"modules":[{"id":"m1","title":{"fr":"M","en":"M"},"lessons":[
                {"id":"0001-a","title":{"fr":"A","en":"A"},"summary":"","concepts":null}
            ]}]}"#,
        );
        let got = validate(&f);
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(
            got.warnings,
            vec![
                "syllabus.json: lesson 0001-a summary: no fr text",
                "syllabus.json: lesson 0001-a summary: no en text",
                "syllabus.json: lesson 0001-a lists no concepts",
            ]
        );
    }

    #[test]
    fn validate_course_reports_exact_glossary_errors_and_unknown_lesson() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["fr","en"],"primary_language":"fr","mode":"materials"}"#,
        );
        study_file(
            &f,
            "glossary.json",
            r#"{"created":"nope","terms":[
                {"term":"skip"},
                {"id":"t1","created":"bad","term":"","definition":null,"lessons":["0001-a","ghost"]},
                {"id":"t1","term":{"fr":"T"},"definition":{"fr":"D"}},
                {"definition":"x"}
            ]}"#,
        );
        let got = validate(&f);
        assert_eq!(
            got.errors,
            vec![
                "glossary.json: timestamps must be RFC 3339",
                "glossary.json: term #1 has no id",
                "glossary.json term t1: timestamps must be RFC 3339",
                "glossary.json: t1 has no term",
                "glossary.json: t1 has no definition",
                "glossary.json: duplicate term id t1",
                "glossary.json: term #4 has no id",
            ]
        );
        assert_eq!(
            got.warnings,
            vec![
                "glossary.json: t1 term: no fr text",
                "glossary.json: t1 term: no en text",
                "glossary.json: t1 links unknown lesson ghost",
                "glossary.json: t1 term: no en text",
                "glossary.json: t1 definition: no en text",
            ]
        );
    }

    #[test]
    fn validate_course_requires_arrays_and_reports_bad_json() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        study_file(&f, "syllabus.json", r#"{"modules":null}"#);
        study_file(&f, "glossary.json", r#"{"terms":null}"#);
        assert_eq!(
            validate(&f).errors,
            vec![
                "syllabus.json: modules is required",
                "glossary.json: terms is required",
            ]
        );
        study_file(&f, "syllabus.json", "{oops");
        let got = validate(&f);
        assert_eq!(got.errors.len(), 2);
        assert!(got.errors[0].starts_with("syllabus.json: "), "{got:?}");
    }

    #[test]
    fn validate_course_warns_on_bad_reference_filename() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        let reference = f.root.join("study").join("reference");
        std::fs::create_dir_all(reference.join("folder.md")).unwrap();
        for name in ["ok.fr.md", "ok.en.md", "x.fr.en.md", "notes.txt"] {
            std::fs::write(reference.join(name), "# R\n").unwrap();
        }
        std::fs::write(reference.join("bad.md"), "# R\n").unwrap();
        let got = validate(&f);
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(
            got.warnings,
            vec!["reference/bad.md: name must be <slug>.<fr|en>.md"]
        );
    }

    #[test]
    fn validate_course_accepts_a_clean_exam_bank() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        bank(
            &f,
            r#"{"topics":[{"id":"m1","title":"M1"}],"concepts":[{"id":"c1","topic":"m1","title":"C1","sources":["x.pdf"],"variants":[
                {"id":"c1.a","format":"mcq","choice_points":1,"prompt":"P","model_answer":"A","options":["A","B"],"key":0},
                {"id":"c1.b","format":"open","prompt":"P","model_answer":"A","rubric":[{"id":"r1","pts":1,"point":"x"}]}
            ]}]}"#,
        );
        let got = validate(&f);
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert!(got.warnings.is_empty(), "{:?}", got.warnings);
    }

    #[test]
    fn validate_course_reports_exact_exam_bank_errors_and_warning() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        bank(
            &f,
            r#"{"created":"nope","topics":[{"title":"T"},{"id":"m1"}],"concepts":[
                {"id":"c1","topic":"m2","created":"nope","title":"","sources":[],"lessons":["ghost"],"variants":[
                    {"id":"v1","format":"essay","created":"nope","prompt":"","model_answer":""},
                    {"format":"mcq","prompt":"P","model_answer":"M"}
                ]},
                {"topic":"m1","title":"x","sources":["s"],"variants":[]},
                {"id":"c1","topic":"m1","title":"x","sources":["s"],"variants":[]}
            ]}"#,
        );
        let got = validate(&f);
        assert_eq!(
            got.errors,
            vec![
                "exam/bank.json: bank.json: timestamps must be RFC 3339",
                "exam/bank.json: topic without id",
                "exam/bank.json: topic m1: no title",
                "exam/bank.json: concept c1: timestamps must be RFC 3339",
                "exam/bank.json: c1: unknown topic m2",
                "exam/bank.json: c1: no title",
                "exam/bank.json: c1: no sources",
                "exam/bank.json: variant v1: timestamps must be RFC 3339",
                "exam/bank.json: v1: bad format essay",
                "exam/bank.json: c1: variant without id",
                "exam/bank.json: c1.?: closed format without options",
                "exam/bank.json: c1.?: closed format without choice_points",
                "exam/bank.json: c1.?: key out of range",
                "exam/bank.json: concept #2: no id",
                "exam/bank.json: c1: fewer than 2 variants",
                "exam/bank.json: c1: all variants share one format",
                "exam/bank.json: duplicate id c1",
            ]
        );
        assert_eq!(
            got.warnings,
            vec!["exam/bank.json: c1: lesson ghost is not in the syllabus"]
        );
    }

    #[test]
    fn validate_course_checks_exam_bank_topics_against_syllabus_modules() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        study_file(
            &f,
            "syllabus.json",
            r#"{"modules":[{"id":"m2","title":"M2"},{"id":"m4","title":"M4"}]}"#,
        );
        bank(
            &f,
            r#"{"topics":[{"id":"m1","title":"M1"},{"id":"m2","title":"M2"},{"id":"m3","title":"M3"}]}"#,
        );
        assert_eq!(
            validate(&f).errors,
            vec![
                "exam/bank.json: bank topics not in syllabus modules: m1, m3 (topics must equal the module ids)",
                "exam/bank.json: syllabus modules missing from bank topics: m4",
            ]
        );
    }

    #[test]
    fn validate_course_warns_on_bilingual_bank_text_and_unknown_lesson() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["fr","en"],"primary_language":"fr","mode":"materials"}"#,
        );
        bank(
            &f,
            r#"{"topics":[{"id":"m1","title":{"fr":"M1","en":"M1"}}],"concepts":[{"id":"c1","topic":"m1","title":"C1","sources":["s"],"lessons":["ghost"],"variants":[
                {"id":"c1.a","format":"mcq","choice_points":1,"prompt":"P","model_answer":"A","options":["A","B"],"key":0},
                {"id":"c1.b","format":"open","prompt":"P","model_answer":"A","rubric":[{"id":"r1","pts":1,"point":"x"}]}
            ]}]}"#,
        );
        let got = validate(&f);
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(
            got.warnings,
            vec![
                "exam/bank.json: c1: lesson ghost is not in the syllabus",
                "exam/bank.json: c1: text fields missing a course language (8 without en)",
            ]
        );
    }

    #[test]
    fn validate_course_checks_exam_bank_diagram_refs() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        let diag = f.root.join("study").join("exam").join("diagrams");
        std::fs::create_dir_all(&diag).unwrap();
        std::fs::write(
            diag.join("good.fig.json"),
            r#"{"version":1,"engine":"structure","labels":{"l1":"One","l2":"Two"},"spec":{"layout":"stack","items":[{"id":"l1"},{"id":"l2"}]}}"#,
        )
        .unwrap();
        std::fs::write(diag.join("good.svg"), "<svg/>").unwrap();
        std::fs::write(diag.join("unrendered.d2"), "a -> b\n").unwrap();

        bank(
            &f,
            r#"{"topics":[{"id":"a","title":"A"}],"concepts":[{"id":"c1","topic":"a","title":"C1","sources":["s p.1"],"variants":[
                {"id":"c1.ld","format":"label_diagram","diagram":{"src":"exam/diagrams/good","mask":["l1","l2"]},"prompt":"Match","options":["One","Two","Three"],"key":[0,1],"choice_points":2,"model_answer":"M"},
                {"id":"c1.short","format":"short","diagram":{"src":"exam/diagrams/unrendered"},"prompt":"Explain","rubric":[{"id":"r1","pts":2,"point":"x"}],"model_answer":"M"}
            ]}]}"#,
        );
        let got = validate(&f);
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(
            got.warnings,
            vec![
                "exam/bank.json: c1.short: diagram \"exam/diagrams/unrendered\": unrendered.svg not rendered yet"
            ]
        );

        bank(
            &f,
            r#"{"topics":[{"id":"a","title":"A"}],"concepts":[{"id":"c1","topic":"a","title":"C1","sources":["s p.1"],"variants":[
                {"id":"c1.ld_bad","format":"label_diagram","diagram":{"src":"exam/diagrams/good","mask":["l1","missing_lbl"]},"prompt":"Match","options":["One","Two"],"key":[0,5],"choice_points":2,"model_answer":"M"},
                {"id":"c1.missing","format":"short","diagram":{"src":"exam/diagrams/nope"},"solution_diagram":{"src":"../escape"},"prompt":"Explain","rubric":[{"id":"r1","pts":2,"point":"x"}],"model_answer":"M"}
            ]}]}"#,
        );
        let got = validate(&f);
        for want in [
            "exam/bank.json: c1.ld_bad: label_diagram key must have one option index per masked label",
            "exam/bank.json: c1.ld_bad: label_diagram mask id \"missing_lbl\" not found in exam/diagrams/good labels",
            "exam/bank.json: c1.missing: diagram \"exam/diagrams/nope\": source not found (.d2, .fig.json, or .puml)",
            "exam/bank.json: c1.missing: solution_diagram: invalid diagram src \"../escape\"",
        ] {
            assert!(
                got.errors.iter().any(|e| e == want),
                "missing {want:?}: {:?}",
                got.errors
            );
        }
    }

    #[test]
    fn validate_course_checks_option_length_giveaway_by_runes() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        let template = |long: &str| {
            format!(
                r#"{{"topics":[{{"id":"m1","title":"M1"}}],"concepts":[{{"id":"c1","topic":"m1","title":"C1","sources":["s"],"variants":[
                    {{"id":"c1.mcq","format":"mcq","choice_points":1,"prompt":"P","model_answer":"A","options":["é","é","{long}"],"key":2}},
                    {{"id":"c1.open","format":"open","prompt":"P","model_answer":"A","rubric":[{{"id":"r1","pts":1,"point":"x"}}]}}
                ]}}]}}"#
            )
        };
        let accented = |n| "é".repeat(n);

        bank(&f, &template(&accented(20)));
        let got = validate(&f);
        assert!(
            got.errors.is_empty(),
            "rune lengths must not trip: {:?}",
            got.errors
        );

        bank(&f, &template(&accented(30)));
        assert_eq!(
            validate(&f).errors,
            vec![
                "exam/bank.json: c1.mcq: one option is much longer than the others (gives the answer away)"
            ]
        );
    }

    #[test]
    fn validate_course_checks_closed_variant_keys() {
        let f = fixture();
        course(
            &f,
            r#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
        );
        bank(
            &f,
            r#"{"topics":[{"id":"m1","title":"M1"}],"concepts":[{"id":"c1","topic":"m1","title":"C1","sources":["s"],"variants":[
                {"id":"c1.o","format":"order","choice_points":1,"prompt":"P","model_answer":"M","options":["a","b","c"],"key":[0,0,1]},
                {"id":"c1.x","format":"open","prompt":"P","model_answer":"M","rubric":[{"id":"r1","pts":1,"point":"x"}]}
            ]}]}"#,
        );
        let got = validate(&f);
        assert_eq!(
            got.errors,
            vec!["exam/bank.json: c1.o: order key must be a permutation"]
        );
        assert!(got.warnings.is_empty(), "{:?}", got.warnings);
    }
}
