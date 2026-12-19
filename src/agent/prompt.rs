//! Prompt template assembly, JSON schema lookup, startup job documents, and
//! fast icon/polish prompt helpers.
//!
//! Ports Go's `internal/agent/prompt.go`, `internal/app/jobdocs.go`,
//! `internal/app/icongen.go`, and `internal/app/polish.go`.

use crate::fsutil;
use rust_embed::RustEmbed;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(RustEmbed)]
#[folder = "agent"]
struct EmbeddedAgent;

#[derive(RustEmbed)]
#[folder = "docs"]
struct EmbeddedDocs;

const JOB_DOC_MAX_BYTES: usize = 20 * 1024;
const JOB_GLOSS_MAX_BYTES: usize = 12 * 1024;
const JOB_FIG_MAX_BYTES: usize = 8 * 1024;
const JOB_CLIPPED_NOTE: &str = "\n\n… [clipped: read the full file on disk]";

pub const ICON_GEN_SYSTEM_PROMPT: &str = r#"You design crisp, minimal 24x24 monochrome SVG icons for a study app's course badges.
Rules:
- Output ONLY a single <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">...</svg> element.
- No markdown code fences, no explanation, no surrounding text.
- Style: Lucide-like geometric line icon (or clean monochrome glyph using fill="currentColor" where appropriate).
- Keep it unmistakable at 20-40px: 3 to 10 clean primitives (<path>, <circle>, <rect>, <line>, <polyline>, <polygon>), centered inside a 2..22 safe box.
- NEVER include <text>, <tspan>, <image>, <script>, <style>, gradients, filters, background rectangles, or hardcoded colours (only "none" or "currentColor")."#;

pub const POLISH_SYSTEM_PROMPT: &str = "You are a careful copy editor. Improve grammar, clarity, and structure of the user's draft while preserving every meaning and fact. Do not add facts, filler, greetings, conclusions, or markdown fences. Return only the revised text, in the same language as the input (use the language hint when provided).";

/// One Markdown block appended to `# Input` in an assembled prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    pub title: String,
    pub body: String,
}

/// Placeholder values and input blocks used to assemble an agent prompt.
#[derive(Clone, Debug, Default)]
pub struct PromptVars {
    pub carrel: String,
    pub library_dir: String,
    pub course_dir: String,
    pub study_dir: String,
    pub course_json: String,
    pub languages: Vec<String>,
    pub primary_language: String,
    pub mode: String,
    pub restricted: bool,
    pub formats_doc: String,
    pub params: Map<String, Value>,
    pub today: String,
    pub ui_lang: String,
    pub context: Value,
    pub materials: String,
    pub attach: Vec<String>,
    pub docs: Vec<Doc>,
    pub parts: Vec<String>,
    pub extra: String,
}

const ALL_PARTS: &[&str] = &["formats", "sources", "writing", "diagrams"];

fn job_parts(job_type: &str) -> &'static [&'static str] {
    match job_type {
        "course.plan" => &["formats", "sources", "writing"],
        "lesson.create" | "bank.build" | "bank.extend" | "reference.create" | "diagram.redraw" => {
            &["formats", "sources", "writing", "diagrams"]
        }
        "lesson.translate" => &["formats", "writing"],
        "thread.answer" | "exam.grade" => &["writing"],
        "resources.find" => &["formats", "sources"],
        "materials.digest" | "materials.classify" => &[],
        _ => ALL_PARTS,
    }
}

fn formats_sections_for(job_type: &str) -> Option<&'static [&'static str]> {
    match job_type {
        "diagram.redraw" => Some(&["Shared types", "Diagrams"]),
        "lesson.create" => Some(&["Shared types", "Library", "Lessons", "Exam", "Diagrams"]),
        "lesson.translate" | "reference.create" => Some(&["Shared types", "Lessons", "Diagrams"]),
        "course.plan" | "resources.find" => Some(&["Shared types", "Library"]),
        "bank.build" | "bank.extend" => Some(&["Shared types", "Exam", "Diagrams"]),
        "exam.grade" => Some(&["Shared types", "Exam"]),
        _ => None,
    }
}

fn valid_template_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && !name.contains("..")
}

fn read_agent_file(path: &str) -> Option<String> {
    let file = EmbeddedAgent::get(path)?;
    Some(String::from_utf8_lossy(file.data.as_ref()).replace("\r\n", "\n"))
}

fn read_docs_file(path: &str) -> Option<String> {
    let file = EmbeddedDocs::get(path)?;
    Some(String::from_utf8_lossy(file.data.as_ref()).replace("\r\n", "\n"))
}

/// Returns the relevant `## ` sections of `docs/formats.md` for `job_type`, or
/// an empty string if the doc is absent or the job has no listed sections.
pub fn formats_for_job(job_type: &str) -> String {
    let Some(doc) = read_docs_file("formats.md") else {
        return String::new();
    };
    formats_for_job_in(&doc, job_type)
}

fn formats_for_job_in(doc: &str, job_type: &str) -> String {
    let Some(want) = formats_sections_for(job_type) else {
        return String::new();
    };
    let sections = format_sections(doc);
    let mut out = String::new();
    for title in want {
        if let Some(section) = sections.get(*title) {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(section);
        }
    }
    out
}

fn fence_prefix(trimmed_left: &str) -> Option<&str> {
    let first = *trimmed_left.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let len = trimmed_left
        .as_bytes()
        .iter()
        .take_while(|&&b| b == first)
        .count();
    (len >= 3).then(|| &trimmed_left[..len])
}

/// Splits a Markdown doc on `## ` headings, ignoring headings inside fenced
/// code blocks (such as the `## p. 24` digest example in `formats.md`).
fn format_sections(doc: &str) -> HashMap<String, String> {
    let normalized = doc.replace("\r\n", "\n");
    let mut sections = HashMap::new();
    let mut fence = String::new();
    let mut title = String::new();
    let mut body: Vec<&str> = Vec::new();

    let flush = |sections: &mut HashMap<String, String>, title: &str, body: &[&str]| {
        if !title.is_empty() {
            sections.insert(title.to_owned(), body.join("\n").trim().to_owned());
        }
    };

    for line in normalized.split('\n') {
        let trim = line.trim_start_matches([' ', '\t']);
        if let Some(marker) = fence_prefix(trim) {
            if fence.is_empty() {
                fence = marker.to_owned();
            } else {
                let fence_byte = fence.as_bytes()[0];
                if marker.as_bytes()[0] == fence_byte
                    && marker.len() >= fence.len()
                    && trim.bytes().all(|b| b == fence_byte)
                {
                    fence.clear();
                }
            }
            if !title.is_empty() {
                body.push(line);
            }
            continue;
        }
        if fence.is_empty()
            && let Some(heading) = line.strip_prefix("## ")
        {
            flush(&mut sections, &title, &body);
            title = heading.trim().to_owned();
            body.clear();
            body.push(line);
            continue;
        }
        if !title.is_empty() {
            body.push(line);
        }
    }
    flush(&mut sections, &title, &body);
    sections
}

/// Loads `schemas/<job_type>.json` from the embedded agent folder.
pub fn schema_for(job_type: &str) -> Option<String> {
    if !valid_template_name(job_type) {
        return None;
    }
    let path = format!("schemas/{job_type}.json");
    let file = EmbeddedAgent::get(&path)?;
    String::from_utf8(file.data.into_owned()).ok()
}

/// Embedded system prompt for `POST /api/chat/turn`.
pub fn chat_system_prompt() -> String {
    EmbeddedAgent::get("app.chat.md")
        .and_then(|file| String::from_utf8(file.data.into_owned()).ok())
        .unwrap_or_else(|| "You are Carrel's study assistant. Use only declared tools.".to_owned())
}

/// Embedded JSON schema for the isolated CLI fallback of `POST /api/chat/turn`.
pub fn chat_schema() -> String {
    EmbeddedAgent::get("schemas/app.chat.json")
        .and_then(|file| String::from_utf8(file.data.into_owned()).ok())
        .unwrap_or_else(|| {
            r#"{"type":"object","additionalProperties":false,"required":["reply","tool_calls"],"properties":{"reply":{"type":"string"},"tool_calls":{"type":"array"}}}"#.to_owned()
        })
}

struct PartSpan<'a> {
    start: usize,
    end: usize,
    name: &'a str,
    body: &'a str,
}

fn find_part_spans(tmpl: &str) -> Vec<PartSpan<'_>> {
    const OPEN_PREFIX: &str = "<!-- part:";
    const OPEN_SUFFIX: &str = " -->";
    const CLOSE_TAG: &str = "<!-- /part -->";

    let mut spans = Vec::new();
    let bytes = tmpl.as_bytes();
    let mut cursor = 0;
    while let Some(rel_start) = tmpl[cursor..].find(OPEN_PREFIX) {
        let start = cursor + rel_start;
        let name_start = start + OPEN_PREFIX.len();
        let mut name_end = name_start;
        while name_end < bytes.len() && bytes[name_end].is_ascii_lowercase() {
            name_end += 1;
        }
        if name_end == name_start || !tmpl[name_end..].starts_with(OPEN_SUFFIX) {
            cursor = name_start;
            continue;
        }
        let name = &tmpl[name_start..name_end];
        let mut body_start = name_end + OPEN_SUFFIX.len();
        if bytes.get(body_start) == Some(&b'\n') {
            body_start += 1;
        }
        let Some(rel_close) = tmpl[body_start..].find(CLOSE_TAG) else {
            break;
        };
        let body_end = body_start + rel_close;
        let mut end = body_end + CLOSE_TAG.len();
        if bytes.get(end) == Some(&b'\n') {
            end += 1;
        }
        spans.push(PartSpan {
            start,
            end,
            name,
            body: &tmpl[body_start..body_end],
        });
        cursor = end;
    }
    spans
}

fn part_set<'a>(job_type: &str, extra: &'a [String]) -> HashSet<&'a str> {
    let mut keep: HashSet<&str> = job_parts(job_type).iter().copied().collect();
    for part in extra {
        keep.insert(part.as_str());
    }
    keep
}

fn collapse_blank_runs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut newlines = 0usize;
    for ch in s.chars() {
        if ch == '\n' {
            newlines += 1;
            if newlines <= 2 {
                out.push('\n');
            }
        } else {
            newlines = 0;
            out.push(ch);
        }
    }
    out
}

fn select_parts(tmpl: &str, keep: &HashSet<&str>) -> String {
    let spans = find_part_spans(tmpl);
    if spans.is_empty() {
        return collapse_blank_runs(tmpl);
    }
    let mut out = String::with_capacity(tmpl.len());
    let mut pos = 0;
    for span in spans {
        out.push_str(&tmpl[pos..span.start]);
        if keep.contains(span.name) {
            out.push_str(span.body);
        }
        pos = span.end;
    }
    out.push_str(&tmpl[pos..]);
    collapse_blank_runs(&out)
}

fn is_placeholder_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit()
}

fn find_placeholder_end(bytes: &[u8], open_start: usize) -> Option<usize> {
    let mut j = open_start + 2;
    let name_start = j;
    while j < bytes.len() && is_placeholder_byte(bytes[j]) {
        j += 1;
    }
    if j > name_start && bytes[j..].starts_with(b"}}") {
        Some(j + 2)
    } else {
        None
    }
}

fn unknown_placeholders(tmpl: &str, known: &[(&str, &str)]) -> Vec<String> {
    let bytes = tmpl.as_bytes();
    let mut unknown = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"{{")
            && let Some(end) = find_placeholder_end(bytes, i)
        {
            let token = &tmpl[i..end];
            if !known.iter().any(|(key, _)| *key == token) {
                unknown.push(token.to_owned());
            }
            i = end;
            continue;
        }
        if let Some(ch) = tmpl[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    unknown
}

fn replace_placeholders(tmpl: &str, pairs: &[(&str, &str)]) -> String {
    let bytes = tmpl.as_bytes();
    let mut out = String::with_capacity(tmpl.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"{{")
            && let Some(end) = find_placeholder_end(bytes, i)
        {
            let token = &tmpl[i..end];
            if let Some((_, val)) = pairs.iter().find(|(key, _)| *key == token) {
                out.push_str(val);
                i = end;
                continue;
            }
        }
        if let Some(ch) = tmpl[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Builds the prompt for a job type from the embedded templates
/// (`common.md` + `<job_type>.md`).
pub fn assemble(job_type: &str, vars: &PromptVars) -> Result<String, String> {
    if !valid_template_name(job_type) {
        return Err(format!("no prompt template for job type \"{job_type}\""));
    }
    let common = read_agent_file("common.md").ok_or_else(|| "missing common.md".to_owned())?;
    let task = read_agent_file(&format!("{job_type}.md"))
        .ok_or_else(|| format!("no prompt template for job type \"{job_type}\""))?;
    let head = select_parts(&common, &part_set(job_type, &vars.parts));
    let tmpl = format!(
        "{}\n\n{}\n",
        head.trim_end_matches('\n'),
        task.trim_end_matches('\n')
    );
    assemble_template(&tmpl, vars, &formats_for_job(job_type))
}

/// Builds the prompt for a turn of a resumed conversation from `<name>.md`
/// alone: the conversation already holds `common.md` and the first task's
/// instructions.
pub fn assemble_followup(name: &str, vars: &PromptVars) -> Result<String, String> {
    if !valid_template_name(name) {
        return Err(format!("no prompt template \"{name}\""));
    }
    let task = read_agent_file(&format!("{name}.md"))
        .ok_or_else(|| format!("no prompt template \"{name}\""))?;
    let mut tmpl = format!("{}\n", task.trim_end_matches('\n'));
    if !vars.parts.is_empty() {
        let common = read_agent_file("common.md").ok_or_else(|| "missing common.md".to_owned())?;
        let keep = part_set("materials.digest", &vars.parts);
        for span in find_part_spans(&common) {
            if keep.contains(span.name) {
                tmpl.push('\n');
                tmpl.push_str(span.body.trim());
                tmpl.push('\n');
            }
        }
    }
    assemble_template(&tmpl, vars, &formats_for_job(name))
}

fn assemble_template(tmpl: &str, vars: &PromptVars, formats_spec: &str) -> Result<String, String> {
    let trimmed_carrel = vars.carrel.trim();
    let carrel_cmd = if trimmed_carrel.contains([' ', '\t'])
        && !(trimmed_carrel.len() >= 2
            && trimmed_carrel.starts_with('"')
            && trimmed_carrel.ends_with('"'))
    {
        format!("\"{trimmed_carrel}\"")
    } else {
        trimmed_carrel.to_owned()
    };
    let languages = vars.languages.join(", ");
    let base: [(&str, &str); 11] = [
        ("{{carrel}}", &carrel_cmd),
        ("{{library_dir}}", &vars.library_dir),
        ("{{course_dir}}", &vars.course_dir),
        ("{{study_dir}}", &vars.study_dir),
        ("{{languages}}", &languages),
        ("{{primary_language}}", &vars.primary_language),
        ("{{mode}}", &vars.mode),
        ("{{formats_doc}}", &vars.formats_doc),
        ("{{formats_spec}}", formats_spec),
        ("{{today}}", &vars.today),
        ("{{ui_lang}}", &vars.ui_lang),
    ];

    let restricted = if vars.restricted {
        let r =
            read_agent_file("restricted.md").ok_or_else(|| "missing restricted.md".to_owned())?;
        let left = unknown_placeholders(&r, &base);
        if !left.is_empty() {
            return Err(format!("unknown placeholders in templates: {left:?}"));
        }
        replace_placeholders(&r, &base)
    } else {
        String::new()
    };

    let course_json = vars.course_json.trim();
    let materials = vars.materials.trim();
    let mut all: Vec<(&str, &str)> = Vec::with_capacity(base.len() + 3);
    all.extend_from_slice(&base);
    all.push(("{{restricted_rules}}", &restricted));
    all.push(("{{course_json}}", course_json));
    all.push(("{{materials}}", materials));

    let left = unknown_placeholders(tmpl, &all);
    if !left.is_empty() {
        return Err(format!("unknown placeholders in templates: {left:?}"));
    }

    let mut out = replace_placeholders(tmpl, &all);
    out.push_str(&format_input(vars));
    if !vars.attach.is_empty() {
        out.push_str("\n# Attached files\n\nThe learner attached these files to this request:\n\n");
        for attach in &vars.attach {
            let joined = join_attached(&vars.course_dir, attach)?;
            let _ = writeln!(out, "- `{joined}`");
        }
    }
    if !vars.extra.is_empty() {
        let _ = writeln!(out, "\n{}", vars.extra.trim());
    }
    Ok(out)
}

fn join_attached(course_dir: &str, rel: &str) -> Result<String, String> {
    let mut path = PathBuf::from(course_dir);
    for seg in rel
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
    {
        if seg == ".." {
            return Err(format!("attach: path escapes course folder: {rel:?}"));
        }
        path.push(seg);
    }
    Ok(path.to_string_lossy().into_owned())
}

fn format_input(vars: &PromptVars) -> String {
    let mut b = String::from("\n# Input\n");
    for doc in &vars.docs {
        let trimmed = doc.body.trim();
        if trimmed.is_empty() {
            continue;
        }
        let f = fence(trimmed);
        let _ = writeln!(b, "\n## {}\n\n{f}markdown\n{trimmed}\n{f}", doc.title);
    }
    if let Some(instructions) = vars
        .params
        .get("instructions")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(
            b,
            "\n## Learner direction\n\nFollow this guidance closely when carrying out the task:\n\n{instructions}"
        );
    }
    if !vars.params.is_empty()
        && let Ok(json) = serde_json::to_string(&vars.params)
    {
        let _ = writeln!(b, "\nParams: `{json}`");
    }
    if !is_empty_json(&vars.context)
        && let Ok(json) = serde_json::to_string_pretty(&vars.context)
    {
        let _ = writeln!(b, "\nContext from the app:\n\n```json\n{json}\n```");
    }
    if !vars.today.is_empty() {
        let _ = writeln!(b, "\nToday: {}.", vars.today);
    }
    b
}

fn is_empty_json(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(map) => map.is_empty(),
        Value::Array(list) => list.is_empty(),
        _ => false,
    }
}

fn fence(s: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for byte in s.bytes() {
        if byte == b'`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

/// Collects the predictable startup study documents for `kind`, skipping missing
/// or unreadable files.
pub fn collect_job_docs(
    course_dir: &Path,
    primary_lang: crate::model::PrimaryLang<'_>,
    kind: crate::model::JobKind,
    params: &Map<String, Value>,
) -> Vec<Doc> {
    let primary_lang = primary_lang.as_str();
    let mut docs = Vec::new();
    let study = course_dir.join("study");

    use crate::model::JobKind;
    match kind {
        JobKind::LessonCreate => {
            push_file_doc(
                &mut docs,
                &study.join("mission.md"),
                "Mission (`mission.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("notes.md"),
                "Learner notes (`notes.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("resources.md"),
                "Sources (`resources.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("syllabus.json"),
                "Course plan (`syllabus.json`)",
                JOB_DOC_MAX_BYTES,
            );
            if let Some(doc) = glossary_doc(&study, primary_lang, true) {
                docs.push(doc);
            }
            if let Some(doc) = bank_index_doc(course_dir, primary_lang) {
                docs.push(doc);
            }
            let repair = params
                .get("repair")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let lid = param_str(params, "lesson");
            if repair
                && !lid.is_empty()
                && let Some(dir) = lesson_dir(course_dir, lid)
            {
                let name = format!("lesson.{primary_lang}.md");
                push_file_doc(
                    &mut docs,
                    &dir.join("lesson.json"),
                    "Lesson being repaired (`lesson.json`)",
                    JOB_DOC_MAX_BYTES,
                );
                push_file_doc(
                    &mut docs,
                    &dir.join(&name),
                    &format!("Lesson being repaired (`{name}`)"),
                    JOB_DOC_MAX_BYTES,
                );
            }
        }
        JobKind::DiagramRedraw => {
            if let Some(dir) = lesson_dir(course_dir, param_str(params, "lesson")) {
                let raw_lang = param_str(params, "lang");
                let lang = if raw_lang.is_empty() {
                    primary_lang
                } else {
                    raw_lang
                };
                let file = lesson_file(&dir, lang, primary_lang);
                let base = file
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                push_file_doc(
                    &mut docs,
                    &file,
                    &format!("Lesson text (`{base}`)"),
                    JOB_DOC_MAX_BYTES,
                );
            }
            if let Some(doc) = glossary_doc(&study, primary_lang, false) {
                docs.push(doc);
            }
        }
        JobKind::LessonTranslate => {
            if let Some(dir) = lesson_dir(course_dir, param_str(params, "lesson")) {
                push_file_doc(
                    &mut docs,
                    &dir.join("lesson.json"),
                    "Lesson metadata (`lesson.json`)",
                    JOB_DOC_MAX_BYTES,
                );
                let name = format!("lesson.{primary_lang}.md");
                push_file_doc(
                    &mut docs,
                    &dir.join(&name),
                    &format!("Lesson text (`{name}`)"),
                    JOB_DOC_MAX_BYTES,
                );
                let ddir = dir.join("diagrams");
                if let Ok(entries) = std::fs::read_dir(&ddir) {
                    let mut names: Vec<String> = entries
                        .flatten()
                        .filter(|entry| entry.file_type().is_ok_and(|t| !t.is_dir()))
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .filter(|n| n.ends_with(".fig.json") || n.ends_with(".labels.json"))
                        .collect();
                    names.sort();
                    for n in names {
                        push_file_doc(
                            &mut docs,
                            &ddir.join(&n),
                            &format!("Diagram data (`diagrams/{n}`)"),
                            JOB_FIG_MAX_BYTES,
                        );
                    }
                }
            }
            if let Some(doc) = glossary_doc(&study, primary_lang, true) {
                docs.push(doc);
            }
        }
        JobKind::CoursePlan => {
            push_file_doc(
                &mut docs,
                &study.join("mission.md"),
                "Mission (`mission.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("notes.md"),
                "Learner notes (`notes.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("resources.md"),
                "Sources (`resources.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("syllabus.json"),
                "Course plan (`syllabus.json`)",
                JOB_DOC_MAX_BYTES,
            );
        }
        JobKind::BankBuild | JobKind::BankExtend => {
            push_file_doc(
                &mut docs,
                &study.join("mission.md"),
                "Mission (`mission.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("syllabus.json"),
                "Course plan (`syllabus.json`)",
                JOB_DOC_MAX_BYTES,
            );
            if let Some(doc) = glossary_doc(&study, primary_lang, false) {
                docs.push(doc);
            }
            if let Some(doc) = bank_index_doc(course_dir, primary_lang) {
                docs.push(doc);
            }
        }
        JobKind::ReferenceCreate => {
            push_file_doc(
                &mut docs,
                &study.join("mission.md"),
                "Mission (`mission.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("syllabus.json"),
                "Course plan (`syllabus.json`)",
                JOB_DOC_MAX_BYTES,
            );
            if let Some(doc) = glossary_doc(&study, primary_lang, false) {
                docs.push(doc);
            }
        }
        JobKind::ResourcesFind => {
            push_file_doc(
                &mut docs,
                &study.join("mission.md"),
                "Mission (`mission.md`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("syllabus.json"),
                "Course plan (`syllabus.json`)",
                JOB_DOC_MAX_BYTES,
            );
            push_file_doc(
                &mut docs,
                &study.join("resources.md"),
                "Sources (`resources.md`)",
                JOB_DOC_MAX_BYTES,
            );
        }
        _ => {}
    }

    docs
}

fn param_str<'a>(params: &'a Map<String, Value>, key: &str) -> &'a str {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
}

fn lesson_dir(course_dir: &Path, id: &str) -> Option<PathBuf> {
    if !fsutil::valid_name(id) || id.starts_with('.') {
        return None;
    }
    let lessons_root = course_dir.join("study").join("lessons");
    let dir = fsutil::safe_join(&lessons_root, id).ok()?;
    dir.is_dir().then_some(dir)
}

fn lesson_file(lesson_dir: &Path, lang: &str, primary_lang: &str) -> PathBuf {
    let candidate = lesson_dir.join(format!("lesson.{lang}.md"));
    if candidate.is_file() {
        return candidate;
    }
    for fallback_lang in [primary_lang, "fr", "en"] {
        if fallback_lang.is_empty() {
            continue;
        }
        let fallback = lesson_dir.join(format!("lesson.{fallback_lang}.md"));
        if fallback.is_file() {
            return fallback;
        }
    }
    candidate
}

fn push_file_doc(docs: &mut Vec<Doc>, path: &Path, title: &str, max_bytes: usize) {
    if let Some(doc) = read_job_doc(path, title, max_bytes) {
        docs.push(doc);
    }
}

fn read_job_doc(path: &Path, title: &str, max_bytes: usize) -> Option<Doc> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() {
        return None;
    }
    Some(Doc {
        title: title.to_owned(),
        body: clip_job_body(&text, max_bytes),
    })
}

fn clip_job_body(body: &str, max_bytes: usize) -> String {
    if body.len() <= max_bytes {
        return body.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !body.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{JOB_CLIPPED_NOTE}", &body[..end])
}

fn resolve_text(value: Option<&Value>, primary: &str) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(map)) => {
            if !primary.is_empty()
                && let Some(s) = map.get(primary).and_then(Value::as_str)
                && !s.is_empty()
            {
                return s.to_owned();
            }
            for v in map.values() {
                if let Some(s) = v.as_str()
                    && !s.is_empty()
                {
                    return s.to_owned();
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

fn glossary_doc(study_dir: &Path, primary_lang: &str, full_if_small: bool) -> Option<Doc> {
    let bytes = std::fs::read(study_dir.join("glossary.json")).ok()?;
    let raw = String::from_utf8_lossy(&bytes);
    let text = fsutil::strip_bom_str(&raw);
    if full_if_small
        && bytes.len() <= JOB_GLOSS_MAX_BYTES
        && serde_json::from_str::<Value>(text).is_ok()
    {
        return Some(Doc {
            title: "Glossary (`glossary.json`)".to_owned(),
            body: text.trim().to_owned(),
        });
    }
    let parsed: Value = serde_json::from_str(text).ok()?;
    let terms = parsed.get("terms").and_then(Value::as_array)?;
    let mut out = String::new();
    for term in terms {
        let id = term.get("id").and_then(Value::as_str).unwrap_or("");
        let resolved = resolve_text(term.get("term"), primary_lang);
        if id.is_empty() || resolved.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{id}: {resolved}");
    }
    if out.is_empty() {
        return None;
    }
    Some(Doc {
        title: "Glossary terms (`glossary.json`)".to_owned(),
        body: clip_job_body(out.trim(), JOB_GLOSS_MAX_BYTES),
    })
}

#[derive(Serialize)]
struct TopicIndex {
    id: String,
    title: String,
}

#[derive(Serialize)]
struct ConceptIndex {
    id: String,
    topic: String,
    title: String,
    variants: Vec<String>,
}

#[derive(Serialize)]
struct BankIndex {
    topics: Vec<TopicIndex>,
    concepts: Vec<ConceptIndex>,
}

fn bank_index_doc(course_dir: &Path, primary_lang: &str) -> Option<Doc> {
    let path = course_dir.join("study").join("exam").join("bank.json");
    if !path.is_file() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let bank: Value = serde_json::from_slice(fsutil::strip_bom(&bytes)).ok()?;
    let topics = bank
        .get("topics")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|topic| TopicIndex {
            id: topic
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            title: resolve_text(topic.get("title"), primary_lang),
        })
        .collect();
    let concepts = bank
        .get("concepts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|concept| {
            let variants = concept
                .get("variants")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|variant| {
                    variant
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                })
                .collect();
            ConceptIndex {
                id: concept
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                topic: concept
                    .get("topic")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                title: resolve_text(concept.get("title"), primary_lang),
                variants,
            }
        })
        .collect();
    let idx = BankIndex { topics, concepts };
    let body = serde_json::to_string_pretty(&idx).ok()?;
    Some(Doc {
        title: "Exam bank index (`exam/bank.json`)".to_owned(),
        body: clip_job_body(body.trim(), JOB_DOC_MAX_BYTES),
    })
}

/// Builds `(system_prompt, user_prompt)` for generating a 24x24 course SVG icon.
pub fn build_icon_prompt(
    title: &str,
    short: &str,
    prompt: &str,
    mission: &str,
) -> (String, String) {
    let title = title.trim();
    let short = short.trim();
    let user_prompt = prompt.trim();
    let mission = mission.trim();

    let mut b = String::from("Design one clean 24x24 monochrome SVG icon for this course:\n");
    if !title.is_empty() {
        let _ = writeln!(b, "- Course title: {title}");
    }
    if !short.is_empty() {
        let _ = writeln!(b, "- Short code: {short}");
    }
    if !user_prompt.is_empty() {
        let _ = writeln!(b, "- Requested symbol / direction: {user_prompt}");
    }
    if !mission.is_empty() {
        let clipped = fsutil::clip_text(mission, 600);
        let _ = writeln!(b, "- Course context:\n{clipped}");
    }
    b.push_str("\nReturn ONLY the raw <svg ...>...</svg> markup.");
    (ICON_GEN_SYSTEM_PROMPT.to_owned(), b)
}

fn polish_context_for(kind: &str) -> Option<&'static str> {
    match kind.trim() {
        "mission_why" => Some(
            "This is the rationale for a course mission. Keep the motivation direct and grounded.",
        ),
        "mission_goal" => Some(
            "This is the learning goal for a course mission. Keep outcomes concrete and clear.",
        ),
        "mission_constraints" => Some(
            "These are constraints for a course mission. Preserve every requirement and limitation.",
        ),
        "mission" => {
            Some("This is a course mission. Preserve its purpose, goals, and constraints.")
        }
        "instructions" => {
            Some("These are instructions. Keep each action and requirement unambiguous.")
        }
        "report" => Some("This is a report. Preserve the factual and technical details."),
        "contest" => Some(
            "This is a learner's contestation of a grading decision. Preserve their reasoning and tone.",
        ),
        "prompt" => Some("This is a prompt. Preserve its requested behavior and constraints."),
        "generic" => Some("This is a short piece of writing."),
        _ => None,
    }
}

/// Builds `(system_prompt, user_prompt)` for polishing a learner or mission draft.
pub fn build_polish_prompt(
    text: &str,
    kind: &str,
    lang: &str,
    course_title: &str,
) -> (String, String) {
    let mut b = String::from("Edit the following draft.\n");
    let hint = lang.trim();
    if !hint.is_empty() {
        let _ = writeln!(b, "Language hint: {hint}");
    }
    if let Some(context) = polish_context_for(kind) {
        let _ = writeln!(b, "Writing context: {context}");
    }
    let title = course_title.trim();
    if !title.is_empty() {
        let _ = writeln!(b, "Course title for context: {title}");
    }
    b.push_str("\nDraft:\n");
    b.push_str(text.trim());
    (POLISH_SYSTEM_PROMPT.to_owned(), b)
}

/// Strips outer whitespace, markdown code fences, and surrounding quotes from
/// a polished text response.
pub fn clean_polished_text(raw: &str) -> String {
    let mut s = raw.trim();
    if s.starts_with("```") {
        if let Some(i) = s.find('\n') {
            s = &s[i + 1..];
        }
        if let Some(i) = s.rfind("```") {
            s = &s[..i];
        }
        s = s.trim();
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"')
            || (first == b'\'' && last == b'\'')
            || (first == b'`' && last == b'`')
        {
            s = s[1..s.len() - 1].trim();
        }
    }
    s.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::JOB_TYPES;

    fn sample_vars() -> PromptVars {
        PromptVars {
            carrel: "carrel".to_owned(),
            library_dir: "/lib".to_owned(),
            course_dir: "/lib/CS".to_owned(),
            study_dir: "/lib/CS/study".to_owned(),
            course_json: r#"{"id":"CS"}"#.to_owned(),
            languages: vec!["fr".to_owned(), "en".to_owned()],
            primary_language: "fr".to_owned(),
            mode: "materials".to_owned(),
            restricted: false,
            formats_doc: "/runtime/docs/formats.md".to_owned(),
            today: "2026-03-01".to_owned(),
            ui_lang: "en".to_owned(),
            materials: "- slides.pdf (course)".to_owned(),
            ..PromptVars::default()
        }
    }

    #[test]
    fn all_job_templates_assemble_without_leftover_placeholders() {
        let vars = sample_vars();
        for kind in JOB_TYPES {
            let prompt = assemble(kind, &vars).expect(kind);
            assert!(!prompt.is_empty(), "empty prompt for {kind}");
            assert!(
                !prompt.contains("{{"),
                "unreplaced placeholder in {kind}: {prompt}"
            );
        }
        let mut restricted_vars = vars.clone();
        restricted_vars.restricted = true;
        let restricted_prompt = assemble("lesson.create", &restricted_vars).unwrap();
        assert!(!restricted_prompt.contains("{{"));
        let followup = assemble_followup("thread.followup", &vars).unwrap();
        assert!(!followup.contains("{{"));
    }

    #[test]
    fn schemas_and_formats_load_from_embedded_assets() {
        for kind in ["materials.classify", "exam.grade", "materials.digest"] {
            let raw = schema_for(kind).expect(kind);
            let parsed: Value = serde_json::from_str(&raw).expect(kind);
            assert!(parsed.is_object(), "schema for {kind} is not an object");
        }
        assert!(schema_for("lesson.create").is_none());
        let lesson_formats = formats_for_job("lesson.create");
        assert!(
            lesson_formats.contains("## Shared types"),
            "{lesson_formats}"
        );
        assert!(lesson_formats.contains("## Diagrams"), "{lesson_formats}");
        assert!(formats_for_job("materials.digest").is_empty());
    }

    #[test]
    fn clean_polished_text_strips_fences_and_quotes() {
        assert_eq!(
            clean_polished_text("  ```markdown\n\"Hello world\"\n``` "),
            "Hello world"
        );
        assert_eq!(clean_polished_text("'Trimmed'"), "Trimmed");
    }
}
