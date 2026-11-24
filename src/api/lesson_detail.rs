//! Lesson-detail fields derived from the lesson's own files and exam progress.
//! Ported from Go `app.lessonDetail` and `library.LessonProblems`.

use super::exam_domain::store::Store;
use crate::fsutil;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

fn read_json(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok()
}

/// Go's `model.Text.Empty`: absent, null, an empty string or a map with no
/// non-empty values.
fn text_empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Object(map)) => map.values().all(|v| v.as_str().is_none_or(str::is_empty)),
        Some(_) => false,
    }
}

/// Concepts listed by the lesson's own `lesson.json`, in that order. Titles come
/// from the exam bank with a plain-ID fallback; `box`/`due` come from exam
/// progress and are only present for IDs that have a state.
pub(super) fn concepts(course_dir: &Path, _lid: &str, meta: &Value) -> Vec<Value> {
    let store = Store::new(
        course_dir.join("study").join("exam"),
        String::new(),
        String::new(),
    );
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

struct Fence {
    info: String,
    line: usize,
    body: String,
    inner: bool,
}

/// Top-level fenced blocks, matching Go's `fencedBlocks` (up to four leading
/// spaces, at least three backticks/tildes, closing fence on its own line).
fn fenced_blocks(md: &str) -> Vec<Fence> {
    let mut out = Vec::new();
    let normalized = md.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut current: Option<Fence> = None;
    let mut marker = b'`';
    let mut width = 0usize;
    let mut body: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start_matches(' ');
        if let Some(fence) = current.as_mut() {
            let run = trimmed.bytes().take_while(|b| *b == marker).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence.body = body.join("\n");
                if let Some(done) = current.take() {
                    out.push(done);
                }
                body.clear();
                continue;
            }
            body.push((*line).to_owned());
        } else {
            if line.len() - trimmed.len() > 3 || trimmed.len() < 3 {
                continue;
            }
            let bytes = trimmed.as_bytes();
            if bytes[0] != b'`' && bytes[0] != b'~' {
                continue;
            }
            let run = bytes.iter().take_while(|b| **b == bytes[0]).count();
            if run < 3 {
                continue;
            }
            marker = bytes[0];
            width = run;
            current = Some(Fence {
                info: trimmed[run..].trim().to_owned(),
                line: i + 1,
                body: String::new(),
                inner: false,
            });
            body.clear();
        }
    }
    if let Some(mut fence) = current {
        fence.body = body.join("\n");
        fence.inner = true;
        out.push(fence);
    }
    out
}

fn validate_quiz(quiz: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let id = quiz.get("id").and_then(Value::as_str).unwrap_or("");
    if id.is_empty() {
        errors.push("quiz without id".to_owned());
    }
    if text_empty(quiz.get("prompt")) {
        errors.push("no prompt".to_owned());
    }
    let options = quiz.get("options").and_then(Value::as_array);
    let count = options.map_or(0, Vec::len);
    let key = quiz.get("key");
    match quiz.get("format").and_then(Value::as_str).unwrap_or("") {
        "mcq" => {
            if count < 2 {
                errors.push("mcq needs at least 2 options".to_owned());
            }
            let valid = key
                .and_then(Value::as_f64)
                .is_some_and(|k| k == (k as i64) as f64 && k >= 0.0 && (k as i64) < count as i64);
            if !valid {
                errors.push("mcq key must be an option index".to_owned());
            }
        }
        "multi" => {
            if count < 2 {
                errors.push("multi needs at least 2 options".to_owned());
            }
            let valid = key.and_then(Value::as_array).is_some_and(|list| {
                !list.is_empty()
                    && list.iter().all(|k| {
                        k.as_f64()
                            .is_some_and(|k| k >= 0.0 && (k as i64) < count as i64)
                    })
            });
            if !valid {
                errors.push("multi key must be a list of option indexes".to_owned());
            }
        }
        "truefalse" => {
            if !key.is_some_and(|value| value.as_bool().is_some()) {
                errors.push("truefalse key must be true or false".to_owned());
            }
        }
        "short" => {
            if text_empty(quiz.get("model_answer")) {
                errors.push("short quiz needs model_answer".to_owned());
            }
        }
        other => errors.push(format!(
            "bad format {other:?} (mcq, multi, truefalse, short)"
        )),
    }
    if text_empty(quiz.get("explanation")) && text_empty(quiz.get("model_answer")) {
        errors.push("needs explanation or model_answer".to_owned());
    }
    errors
}

/// Validation errors of one lesson, or `None` when it is fine or absent.
// shortcut: omits Go's timestamp, source-link, diagram-file and language-membership
// checks; add them if the app starts surfacing those diagnostics to learners.
pub(super) fn problems(course_dir: &Path, lid: &str) -> Option<Vec<String>> {
    let dir = fsutil::safe_join(&course_dir.join("study").join("lessons"), lid).ok()?;
    if !dir.is_dir() {
        return None;
    }
    let rel = format!("lessons/{lid}");
    let mut errors = Vec::new();

    match fs::read(dir.join("lesson.json")) {
        Ok(bytes) => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            match serde_json::from_slice::<Value>(bytes) {
                Ok(meta) => {
                    let id = meta.get("id").and_then(Value::as_str).unwrap_or("");
                    if id != lid {
                        errors.push(format!(
                            "{rel}/lesson.json: id {id:?} must equal the folder name"
                        ));
                    }
                    if text_empty(meta.get("title")) {
                        errors.push(format!("{rel}/lesson.json: no title"));
                    }
                }
                Err(error) => errors.push(format!("{rel}/lesson.json: {error}")),
            }
        }
        Err(_) => errors.push(format!("{rel}/lesson.json: missing")),
    }

    let mut names: Vec<String> = fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (matches!(name.as_str(), "lesson.fr.md" | "lesson.en.md") && entry.path().is_file())
                .then_some(name)
        })
        .collect();
    names.sort();

    let mut quiz_ids: HashMap<String, Vec<String>> = HashMap::new();
    let mut langs = Vec::new();
    for name in names {
        let lang = name
            .strip_prefix("lesson.")
            .and_then(|s| s.strip_suffix(".md"))
            .unwrap_or("")
            .to_owned();
        langs.push(lang.clone());
        let where_ = format!("{rel}/{name}");
        let md = match fs::read_to_string(dir.join(&name)) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            Err(error) => {
                errors.push(format!("{where_}: {error}"));
                continue;
            }
        };
        let mut seen = std::collections::HashSet::new();
        let mut ids = Vec::new();
        for fence in fenced_blocks(&md) {
            let kind = fence.info.split_whitespace().next().unwrap_or("");
            if kind.is_empty() {
                continue;
            }
            let at = format!("{where_}:{}", fence.line);
            if fence.inner && matches!(kind, "quiz" | "diagram") {
                errors.push(format!("{at}: unterminated {kind} block"));
                continue;
            }
            match kind {
                "quiz" => {
                    let quiz: Value = match serde_json::from_str(&fence.body) {
                        Ok(quiz) => quiz,
                        Err(error) => {
                            errors.push(format!("{at}: quiz block is not valid JSON: {error}"));
                            continue;
                        }
                    };
                    let id = quiz.get("id").and_then(Value::as_str).unwrap_or("");
                    for error in validate_quiz(&quiz) {
                        errors.push(format!("{at}: quiz {id}: {error}"));
                    }
                    if !id.is_empty() {
                        if !seen.insert(id.to_owned()) {
                            errors.push(format!("{at}: duplicate quiz id {id}"));
                        }
                        ids.push(id.to_owned());
                    }
                }
                "diagram" => {
                    let diagram: Value = match serde_json::from_str(&fence.body) {
                        Ok(diagram) => diagram,
                        Err(error) => {
                            errors.push(format!("{at}: diagram block is not valid JSON: {error}"));
                            continue;
                        }
                    };
                    if diagram
                        .get("src")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .is_empty()
                    {
                        errors.push(format!("{at}: diagram block without src"));
                    }
                }
                _ => {}
            }
        }
        ids.sort();
        quiz_ids.insert(lang, ids);
    }

    if langs.is_empty() {
        errors.push(format!("{rel}: no lesson.<lang>.md file"));
    }
    if langs.len() > 1 {
        let first = quiz_ids
            .get(&langs[0])
            .map_or(String::new(), |ids| ids.join(","));
        let second = quiz_ids
            .get(&langs[1])
            .map_or(String::new(), |ids| ids.join(","));
        if first != second {
            errors.push(format!(
                "{rel}: quiz ids differ between lesson.{}.md ({first}) and lesson.{}.md ({second})",
                langs[0], langs[1]
            ));
        }
    }

    (!errors.is_empty()).then_some(errors)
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
    fn problems_none_for_healthy_lesson() {
        let f = fixture();
        assert_eq!(problems(&f.root, "0001-a"), None);
    }
}
