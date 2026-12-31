//! What a tutor question carries besides the thread: where the lesson sits in
//! the course, the lesson text, the course pages it is built on and the pages
//! that match the question. The tutor has no tools, so anything missing here
//! is missing from the answer.

use crate::agent::prompt::Doc;
use crate::fsutil::clip_text;
use crate::model::Syllabus;
use crate::tutor::{QUESTION_DOC_TITLE, Thread};
use crate::{digest, search};
use serde_json::{Value, json};
use std::path::Path;

pub(in crate::jobs) const TUTOR_SYSTEM_PROMPT: &str = "You are the tutor inside Carrel, a study app. \
You have no tools and need none: everything you need is in the message. \
Reply with the answer only, following the task's rules.";

/// Last words of the prompt: the lesson and its pages are long, and the
/// question must not get lost behind them.
pub(super) const ANSWER_NOW: &str = "# Answer now\n\n\
Answer the last `learner` message of the thread, and only that. If the thread has an `anchor`, \
the question is about that passage of this lesson. Use the lesson's terms and stay within the length table: the \
shortest complete answer, usually one to three sentences.";

const MISSION_MAX_CHARS: usize = 2_000;
const LESSON_MAX_CHARS: usize = 48_000;
const SOURCES_MAX_BYTES: usize = 24_000;
const QUESTION_MAX_BYTES: usize = 6_000;
const QUESTION_PAGES: usize = 3;
const MAX_EARLIER: usize = 8;

pub(super) struct TutorCourse<'a> {
    pub course_dir: &'a Path,
    pub study_dir: &'a Path,
    pub primary_lang: &'a str,
    pub syllabus: &'a Syllabus,
}

/// Documents for a question on `lesson`. The page search result comes last,
/// under [`QUESTION_DOC_TITLE`]: a resumed session only needs that one.
pub(super) fn docs(course: &TutorCourse<'_>, lesson: &str, thread: &Thread) -> Vec<Doc> {
    let mut docs = Vec::new();
    let mut push = |title: String, body: String| {
        if !body.trim().is_empty() {
            docs.push(Doc { title, body });
        }
    };
    push(
        "The learner's mission".to_owned(),
        read(course.study_dir, "mission.md", MISSION_MAX_CHARS),
    );
    push(
        "Course plan: where this lesson sits".to_owned(),
        course_plan(course, lesson),
    );
    push(
        "The lesson the learner is reading".to_owned(),
        lesson_text(course, lesson, &thread.lang),
    );
    for (title, body) in lesson_sources(course, lesson) {
        push(title, body);
    }
    let have: String = docs.iter().map(|doc| doc.body.as_str()).collect();
    let pages = question_pages(course.course_dir, thread, &have);
    if !pages.is_empty() {
        docs.push(Doc {
            title: QUESTION_DOC_TITLE.to_owned(),
            body: pages,
        });
    }
    docs
}

/// `lesson.json` fields the answer rules refer to.
pub(super) fn lesson_meta(study_dir: &Path, lesson: &str) -> Option<Value> {
    let raw = read(&study_dir.join("lessons").join(lesson), "lesson.json", 0);
    let meta: Value = serde_json::from_str(crate::fsutil::strip_bom_str(&raw)).ok()?;
    Some(json!({
        "id": lesson,
        "title": meta.get("title"),
        "concepts": meta.get("concepts"),
    }))
}

/// The lesson's other answered threads, newest first, each cut to its question
/// and the start of the answer, so a new session stays consistent with them.
pub(super) fn earlier(threads: &[Thread], current: &str) -> Vec<Value> {
    let mut others: Vec<&Thread> = threads.iter().filter(|t| t.id != current).collect();
    others.sort_by(|a, b| b.created.cmp(&a.created));
    others
        .into_iter()
        .filter_map(|thread| {
            let answer = thread.messages.iter().rfind(|m| m.role == "tutor")?;
            let question = thread.messages.iter().find(|m| m.role == "learner");
            let quote = thread.anchor.as_ref().map(|a| one_line(&a.quote, 120));
            Some(json!({
                "kind": thread.kind,
                "anchor": quote,
                "question": question.map(|m| one_line(&m.text, 200)),
                "answer": one_line(&answer.text, 240),
            }))
        })
        .take(MAX_EARLIER)
        .collect()
}

/// Module and lesson titles in order, with this lesson marked, so the tutor
/// knows what the learner has already met and what comes later.
fn course_plan(course: &TutorCourse<'_>, lesson: &str) -> String {
    let title = |value: &Value| text_in(value, course.primary_lang).to_owned();
    let lessons = || course.syllabus.modules.iter().flat_map(|m| &m.lessons);
    if !lessons().any(|l| l.id == lesson) {
        return String::new();
    }
    let mut out = String::new();
    let mut mark = "before";
    for module in &course.syllabus.modules {
        out.push_str(&format!("- {}\n", title(&module.title)));
        for entry in &module.lessons {
            if entry.id == lesson {
                let summary = entry.summary.as_ref().map(title).unwrap_or_default();
                out.push_str(&format!(
                    "  - [THIS LESSON] {}: {summary}\n",
                    title(&entry.title)
                ));
                mark = "later";
            } else {
                out.push_str(&format!("  - [{mark}] {}\n", title(&entry.title)));
            }
        }
    }
    out
}

fn lesson_text(course: &TutorCourse<'_>, lesson: &str, lang: &str) -> String {
    let dir = course.study_dir.join("lessons").join(lesson);
    [lang, course.primary_lang, "fr", "en"]
        .into_iter()
        .filter(|lang| matches!(*lang, "fr" | "en"))
        .map(|lang| read(&dir, &format!("lesson.{lang}.md"), LESSON_MAX_CHARS))
        .find(|text| !text.trim().is_empty())
        .unwrap_or_default()
}

/// The digest pages the syllabus lists for the lesson, one entry per
/// reference. Outside sources and PDFs without a digest are skipped.
fn lesson_sources(course: &TutorCourse<'_>, lesson: &str) -> Vec<(String, String)> {
    let sources = course
        .syllabus
        .modules
        .iter()
        .flat_map(|module| &module.lessons)
        .find(|entry| entry.id == lesson)
        .and_then(|entry| entry.sources.as_ref())
        .and_then(Value::as_array);
    let mut out = Vec::new();
    let mut used = 0;
    for reference in sources.into_iter().flatten().filter_map(Value::as_str) {
        let Some((file, from, to)) = digest::source_pages(reference) else {
            continue;
        };
        // The reference may start with the course folder's name.
        let folder = course.course_dir.file_name().and_then(|name| name.to_str());
        let inner = folder
            .and_then(|name| file.strip_prefix(name))
            .and_then(|rest| rest.strip_prefix('/'));
        let found = [Some(file.as_str()), inner]
            .into_iter()
            .flatten()
            .map(|rel| (rel, digest::pages(course.study_dir, rel, from, to)))
            .find(|(_, text)| !text.is_empty());
        let Some((rel, text)) = found else { continue };
        if used + text.len() > SOURCES_MAX_BYTES {
            continue;
        }
        used += text.len();
        out.push((
            format!("Course pages: {rel} p. {from}-{to} (cite as `source:{rel}#page=N`)"),
            text,
        ));
    }
    out
}

/// The pages that best match the passage and the question and are not in
/// `have` yet.
fn question_pages(course_dir: &Path, thread: &Thread, have: &str) -> String {
    let asked = thread.messages.iter().rfind(|m| m.role == "learner");
    let quote = thread.anchor.as_ref().map_or("", |a| a.quote.as_str());
    let query = format!("{quote} {}", asked.map_or("", |m| m.text.as_str()));
    let options = search::Options {
        k: QUESTION_PAGES * 2,
        kinds: vec![search::KIND_PAGE],
        files: Vec::new(),
    };
    let mut out = String::new();
    for hit in search::search(course_dir, &query, &options)
        .iter()
        .filter(|hit| !have.contains(hit.text.trim()))
        .take(QUESTION_PAGES)
    {
        let block = search::page_block(hit);
        if out.len() + block.len() > QUESTION_MAX_BYTES {
            break;
        }
        out.push_str(&block);
    }
    out
}

/// A study file cut to `max` characters (0: whole). Missing files are empty:
/// a course without a mission or plan still gets an answer.
fn read(dir: &Path, name: &str, max: usize) -> String {
    let Ok(text) = crate::fsutil::safe_join(dir, name)
        .map_err(|error| error.to_string())
        .and_then(|path| std::fs::read_to_string(path).map_err(|error| error.to_string()))
    else {
        return String::new();
    };
    if max == 0 {
        text
    } else {
        clip_text(&text, max)
    }
}

fn text_in<'a>(value: &'a Value, lang: &str) -> &'a str {
    value
        .as_str()
        .or_else(|| value.get(lang).and_then(Value::as_str))
        .or_else(|| value.as_object()?.values().find_map(Value::as_str))
        .unwrap_or("")
}

fn one_line(text: &str, max: usize) -> String {
    clip_text(&text.split_whitespace().collect::<Vec<_>>().join(" "), max)
}
