//! Shared validation of course and lesson files, mirroring Go's
//! `internal/library/validate.go` subset used by imports and lesson details.

use crate::fsutil;
use crate::model::Validation;
use crate::visual::envelope;
use serde_json::Value;

use super::exam_bank;
pub(crate) use exam_bank::resolve_diagram_source;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

fn read_json(path: &Path) -> Option<Value> {
    fsutil::read_json_value(path)
}

/// Missing files stay silent; malformed or unreadable files report a parse error.
fn read_json_checked(path: &Path) -> Result<Option<Value>, String> {
    fsutil::read_json(path).map_err(|error| error.to_string())
}

/// Go's `model.Text.Empty`: absent, null, an empty string or a map with no
/// non-empty values.
pub fn text_empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Object(map)) => map.values().all(|v| v.as_str().is_none_or(str::is_empty)),
        Some(_) => false,
    }
}

/// Go's `model.Text.IsZero`: only absent or null, not an empty string/map.
fn text_is_zero(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null))
}

/// Go's `model.Text.HasLang`: a plain string counts as the primary language.
pub(super) fn has_lang(value: Option<&Value>, lang: &str, primary: &str) -> bool {
    match value {
        Some(Value::String(s)) => lang == primary && !s.is_empty(),
        Some(Value::Object(map)) => map
            .get(lang)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty()),
        _ => false,
    }
}

fn check_text(out: &mut Validation, where_: &str, value: Option<&Value>, info: &CourseInfo) {
    if info.languages.len() <= 1 || text_is_zero(value) {
        return;
    }
    for lang in &info.languages {
        if !has_lang(value, lang, &info.primary_language) {
            out.warnings.push(format!("{where_}: no {lang} text"));
        }
    }
}

fn digits(bytes: &[u8], start: usize, len: usize) -> Option<u32> {
    let slice = bytes.get(start..start + len)?;
    if !slice.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut out = 0u32;
    for b in slice {
        out = out * 10 + u32::from(b - b'0');
    }
    Some(out)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (digits(b, 0, 4), digits(b, 5, 2), digits(b, 8, 2))
    else {
        return false;
    };
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

/// RFC 3339 with Go's optional fractional seconds and `Z`/`±hh:mm` zone.
pub(super) fn valid_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (digits(b, 0, 4), digits(b, 5, 2), digits(b, 8, 2))
    else {
        return false;
    };
    let (Some(hour), Some(minute), Some(second)) =
        (digits(b, 11, 2), digits(b, 14, 2), digits(b, 17, 2))
    else {
        return false;
    };
    if day < 1
        || day > days_in_month(year, month)
        || month == 0
        || month > 12
        || hour > 23
        || minute > 59
        || second > 59
    {
        return false;
    }
    let mut rest = &s[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        let n = frac.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 {
            return false;
        }
        rest = &frac[n..];
    }
    if rest == "Z" {
        return true;
    }
    let z = rest.as_bytes();
    if rest.len() != 6 || !matches!(z[0], b'+' | b'-') || z[3] != b':' {
        return false;
    }
    matches!((digits(z, 1, 2), digits(z, 4, 2)), (Some(h), Some(m)) if h <= 23 && m <= 59)
}

fn timestamp_errors(file: &str, values: &[&str]) -> Vec<String> {
    if values.iter().any(|v| !v.is_empty() && !valid_timestamp(v)) {
        vec![format!("{file}: timestamps must be RFC 3339")]
    } else {
        Vec::new()
    }
}

pub fn valid_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

/// Go's `ValidateCourseJSON`, with serde's parse error on malformed input.
pub fn course_json_errors(data: &[u8]) -> Vec<String> {
    let data = fsutil::strip_bom(data);
    let value: Value = match serde_json::from_slice(data) {
        Ok(value) => value,
        Err(error) => return vec![format!("course.json: {error}")],
    };
    let Some(obj) = value.as_object() else {
        return vec!["course.json: expected an object".to_owned()];
    };
    let string = |key: &str| obj.get(key).and_then(Value::as_str).unwrap_or("");
    let mut errors = Vec::new();

    match obj.get("title") {
        None | Some(Value::Null) => errors.push("course.json: title is required".to_owned()),
        Some(Value::String(title)) if title.trim().is_empty() => {
            errors.push("course.json: title is required".to_owned());
        }
        Some(Value::String(_)) => {}
        Some(_) => errors.push("course.json: title must be a string".to_owned()),
    }
    let color = string("color");
    if !color.is_empty() && !valid_color(color) {
        errors.push("course.json: color must be #RRGGBB".to_owned());
    }
    let languages: Vec<&str> = match obj.get("languages") {
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(_) => {
            return {
                errors.push("course.json: languages must be a list of strings".to_owned());
                errors
            };
        }
    };
    if languages.is_empty() {
        errors.push("course.json: languages must list fr and/or en".to_owned());
    }
    let mut seen = HashSet::new();
    for lang in languages {
        if lang != "fr" && lang != "en" {
            errors.push(format!("course.json: unknown language {lang:?}"));
        }
        if !seen.insert(lang) {
            errors.push(format!("course.json: language {lang:?} listed twice"));
        }
    }
    if !seen.contains(string("primary_language")) {
        errors.push("course.json: primary_language must be one of languages".to_owned());
    }
    if !matches!(string("mode"), "materials" | "sources" | "mixed") {
        errors.push("course.json: mode must be materials, sources or mixed".to_owned());
    }
    let exam_date = string("exam_date");
    if !exam_date.is_empty() && !valid_date(exam_date) {
        errors.push("course.json: exam_date must be YYYY-MM-DD".to_owned());
    }
    errors.extend(timestamp_errors(
        "course.json",
        &[string("created"), string("updated")],
    ));
    errors
}

/// Validation of every study file of a course, mirroring Go's `ValidateCourse`.
/// Exam-bank rules come from `exam_bank.rs`.
pub fn validate_course(course_dir: &Path) -> Validation {
    let mut out = Validation::default();
    let study = course_dir.join("study");
    let Ok(data) = fs::read(study.join("course.json")) else {
        out.errors
            .push("course.json: cannot read course settings".to_owned());
        return out;
    };
    out.errors = course_json_errors(&data);
    let mut info = course_info(course_dir);

    // syllabus.json
    let mut module_set = HashSet::new();
    let mut module_order = Vec::new();
    let mut lesson_ids = HashSet::new();
    match read_json_checked(&study.join("syllabus.json")) {
        Err(error) => out.errors.push(format!("syllabus.json: {error}")),
        Ok(Some(syllabus)) => {
            out.errors.extend(timestamp_errors(
                "syllabus.json",
                &[
                    syllabus
                        .get("created")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    syllabus
                        .get("updated")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                ],
            ));
            let modules = match syllabus.get("modules") {
                None | Some(Value::Null) => {
                    out.errors
                        .push("syllabus.json: modules is required".to_owned());
                    None
                }
                Some(Value::Array(list)) => Some(list),
                Some(_) => None,
            };
            for (mi, module) in modules.into_iter().flatten().enumerate() {
                let id = module.get("id").and_then(Value::as_str).unwrap_or("");
                if id.is_empty() {
                    out.errors
                        .push(format!("syllabus.json: module #{} has no id", mi + 1));
                    continue;
                }
                if !module_set.insert(id.to_owned()) {
                    out.errors
                        .push(format!("syllabus.json: duplicate module id {id}"));
                }
                module_order.push(id.to_owned());
                if id == "other" {
                    out.warnings.push(format!(
                        "syllabus.json: module id {id:?} is reserved for lessons outside the syllabus"
                    ));
                }
                if text_empty(module.get("title")) {
                    out.errors
                        .push(format!("syllabus.json: module {id} has no title"));
                }
                check_text(
                    &mut out,
                    &format!("syllabus.json: module {id} title"),
                    module.get("title"),
                    &info,
                );
                for (li, lesson) in module
                    .get("lessons")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let lid = lesson.get("id").and_then(Value::as_str).unwrap_or("");
                    if lid.is_empty() {
                        out.errors.push(format!(
                            "syllabus.json: module {id} lesson #{} has no id",
                            li + 1
                        ));
                        continue;
                    }
                    out.errors.extend(timestamp_errors(
                        &format!("syllabus.json lesson {lid}"),
                        &[lesson.get("created").and_then(Value::as_str).unwrap_or("")],
                    ));
                    if !fsutil::valid_name(lid) || lid.starts_with('.') || lid.contains(' ') {
                        out.errors.push(format!(
                            "syllabus.json: lesson id {lid:?} must be a simple folder name"
                        ));
                    }
                    if !lesson_ids.insert(lid.to_owned()) {
                        out.errors
                            .push(format!("syllabus.json: duplicate lesson id {lid}"));
                    }
                    if text_empty(lesson.get("title")) {
                        out.errors
                            .push(format!("syllabus.json: lesson {lid} has no title"));
                    }
                    check_text(
                        &mut out,
                        &format!("syllabus.json: lesson {lid} title"),
                        lesson.get("title"),
                        &info,
                    );
                    let summary = lesson.get("summary");
                    if !text_is_zero(summary) {
                        check_text(
                            &mut out,
                            &format!("syllabus.json: lesson {lid} summary"),
                            summary,
                            &info,
                        );
                    }
                    if lesson.get("concepts").is_none_or(Value::is_null) {
                        out.warnings
                            .push(format!("syllabus.json: lesson {lid} lists no concepts"));
                    }
                }
            }
        }
        Ok(None) => {}
    }
    info.modules = module_set;
    info.module_order = module_order;
    info.lesson_ids = lesson_ids;

    // lessons on disk
    let disk_ids = std::mem::take(&mut info.disk_lesson_ids);
    info.lesson_ids.extend(disk_ids.iter().cloned());
    let lessons_dir = study.join("lessons");
    for lid in &disk_ids {
        let Ok(dir) = fsutil::safe_join(&lessons_dir, lid) else {
            continue;
        };
        validate_lesson(&mut out, course_dir, &dir, lid, &info);
    }

    // glossary.json
    match read_json_checked(&study.join("glossary.json")) {
        Err(error) => out.errors.push(format!("glossary.json: {error}")),
        Ok(Some(glossary)) => {
            out.errors.extend(timestamp_errors(
                "glossary.json",
                &[
                    glossary
                        .get("created")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    glossary
                        .get("updated")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                ],
            ));
            let terms = match glossary.get("terms") {
                None | Some(Value::Null) => {
                    out.errors
                        .push("glossary.json: terms is required".to_owned());
                    None
                }
                Some(Value::Array(list)) => Some(list),
                Some(_) => None,
            };
            let mut ids = HashSet::new();
            for (i, term) in terms.into_iter().flatten().enumerate() {
                let tid = term.get("id").and_then(Value::as_str).unwrap_or("");
                if tid.is_empty() {
                    out.errors
                        .push(format!("glossary.json: term #{} has no id", i + 1));
                    continue;
                }
                out.errors.extend(timestamp_errors(
                    &format!("glossary.json term {tid}"),
                    &[
                        term.get("created").and_then(Value::as_str).unwrap_or(""),
                        term.get("updated").and_then(Value::as_str).unwrap_or(""),
                    ],
                ));
                if !ids.insert(tid.to_owned()) {
                    out.errors
                        .push(format!("glossary.json: duplicate term id {tid}"));
                }
                if text_empty(term.get("term")) {
                    out.errors.push(format!("glossary.json: {tid} has no term"));
                }
                if text_empty(term.get("definition")) {
                    out.errors
                        .push(format!("glossary.json: {tid} has no definition"));
                }
                check_text(
                    &mut out,
                    &format!("glossary.json: {tid} term"),
                    term.get("term"),
                    &info,
                );
                check_text(
                    &mut out,
                    &format!("glossary.json: {tid} definition"),
                    term.get("definition"),
                    &info,
                );
                for lesson in term
                    .get("lessons")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if !info.lesson_ids.contains(lesson) {
                        out.warnings.push(format!(
                            "glossary.json: {tid} links unknown lesson {lesson}"
                        ));
                    }
                }
            }
        }
        Ok(None) => {}
    }

    // reference sheets
    if let Ok(entries) = fs::read_dir(study.join("reference")) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".md") && !valid_reference_name(name))
            .collect();
        names.sort();
        for name in names {
            out.warnings
                .push(format!("reference/{name}: name must be <slug>.<fr|en>.md"));
        }
    }

    // exam/bank.json
    match fs::read(study.join("exam").join("bank.json")) {
        Ok(bytes) => {
            let (errors, warnings) =
                exam_bank::validate(&bytes, &info, &info.module_order, course_dir);
            out.errors
                .extend(errors.into_iter().map(|e| format!("exam/bank.json: {e}")));
            out.warnings
                .extend(warnings.into_iter().map(|w| format!("exam/bank.json: {w}")));
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            out.errors.push(format!("exam/bank.json: {error}"));
        }
        Err(_) => {}
    }
    out
}

/// Go's `refRe`: `<slug>.<fr|en>.md` with a non-empty slug.
fn valid_reference_name(name: &str) -> bool {
    name.strip_suffix(".md")
        .and_then(|base| base.rsplit_once('.'))
        .is_some_and(|(slug, lang)| !slug.is_empty() && matches!(lang, "fr" | "en"))
}

struct Fence {
    info: String,
    line: usize,
    body: String,
    inner: bool,
}

/// Top-level fenced blocks, matching Go's `fencedBlocks`.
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

fn nonblank(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.trim().is_empty())
}

/// Mirrors `web/app/lib/anatomy/model.ts`: what is accepted here must draw there.
fn anatomy_errors(block: &Value) -> Vec<String> {
    const KINDS: &[&str] = &["stack", "queue", "tank", "disk", "server", "chip", "block"];
    const STATES: &[&str] = &["focus", "ok", "warn", "danger", "off"];
    let mut errors = Vec::new();
    if !nonblank(&block["title"]) {
        errors.push("needs a title".to_owned());
    }
    let steps = block["steps"].as_array().map_or(&[][..], Vec::as_slice);
    if !(2..=12).contains(&steps.len()) {
        errors.push("needs 2 to 12 steps".to_owned());
    }
    for (at, step) in steps.iter().enumerate() {
        if !nonblank(&step["label"]) || !nonblank(&step["detail"]) {
            errors.push(format!("step {} needs a label and a detail", at + 1));
        }
    }
    let number = |value: &Value, counted: bool| {
        value
            .as_f64()
            .is_some_and(|n| n >= 0.0 && (!counted || (n.fract() == 0.0 && n <= 12.0)))
    };
    // Blocks of the first version have channels and one value for each.
    if let (Some(channels), true) = (block["channels"].as_array(), block["parts"].is_null()) {
        let counted = block["view"] == "stacks";
        if !(2..=8).contains(&channels.len()) || !channels.iter().all(nonblank) {
            errors.push("needs 2 to 8 named channels".to_owned());
        }
        for (at, step) in steps.iter().enumerate() {
            if !step["values"].as_array().is_some_and(|values| {
                values.len() == channels.len() && values.iter().all(|v| number(v, counted))
            }) {
                errors.push(format!("step {} needs one value per channel", at + 1));
            }
        }
        return errors;
    }
    let mut parts: HashMap<&str, &str> = HashMap::new();
    let mut places = HashSet::new();
    let listed = block["parts"].as_array().map_or(&[][..], Vec::as_slice);
    if !(2..=8).contains(&listed.len()) {
        errors.push("needs 2 to 8 parts".to_owned());
    }
    let columns = listed.len().clamp(1, 4);
    for (at, part) in listed.iter().enumerate() {
        let id = part["id"].as_str().unwrap_or("");
        let kind = part["kind"].as_str().unwrap_or("");
        if id.trim().is_empty() || !nonblank(&part["label"]) {
            errors.push(format!("part {} needs an id and a label", at + 1));
        }
        if !KINDS.contains(&kind) {
            errors.push(format!("part {id}: kind must be {}", KINDS.join(", ")));
        }
        if parts.insert(id, kind).is_some() {
            errors.push(format!("two parts have the id {id}"));
        }
        let place = match &part["at"] {
            Value::Null => Some((at % columns, at / columns)),
            Value::Array(xy) if xy.len() == 2 => {
                let cell = |v: &Value| v.as_u64().filter(|n| *n <= 7).map(|n| n as usize);
                cell(&xy[0]).zip(cell(&xy[1]))
            }
            _ => None,
        };
        match place {
            None => errors.push(format!("part {id}: at must be [column, row], from 0 to 7")),
            Some(place) if !places.insert(place) => {
                errors.push(format!("part {id} is at the same place as another part"));
            }
            Some(_) => {}
        }
    }
    let mut links = HashSet::new();
    let listed = block["links"].as_array().map_or(&[][..], Vec::as_slice);
    if listed.len() > 14 {
        errors.push("has more than 14 links".to_owned());
    }
    for link in listed {
        let id = link["id"].as_str().unwrap_or("");
        let ends = [&link["from"], &link["to"]].map(|v| v.as_str().unwrap_or(""));
        if id.trim().is_empty() || ends[0] == ends[1] || !ends.iter().all(|e| parts.contains_key(e))
        {
            errors.push(format!("link {id:?} needs an id and two different parts"));
        }
        links.insert(id);
    }
    let mut last = None;
    for (at, step) in steps.iter().enumerate() {
        let at = at + 1;
        for (id, value) in step["values"].as_object().into_iter().flatten() {
            match parts.get(id.as_str()) {
                None => errors.push(format!("step {at}: values names an unknown part {id}")),
                Some(kind) => {
                    let counted = matches!(*kind, "stack" | "queue");
                    if !number(value, counted) {
                        let want = if counted {
                            "a whole number from 0 to 12"
                        } else {
                            "a number from 0"
                        };
                        errors.push(format!("step {at}: {id} needs {want}"));
                    }
                }
            }
        }
        for (id, state) in step["states"].as_object().into_iter().flatten() {
            if !parts.contains_key(id.as_str())
                || !state.as_str().is_some_and(|s| STATES.contains(&s))
            {
                errors.push(format!(
                    "step {at}: states needs known parts and {}",
                    STATES.join(", ")
                ));
            }
        }
        for id in step["flow"].as_array().into_iter().flatten() {
            if !id.as_str().is_some_and(|id| links.contains(id)) {
                errors.push(format!("step {at}: flow names an unknown link {id}"));
            }
        }
        let now = (&step["values"], &step["states"], &step["flow"]);
        if last == Some(now) {
            errors.push(format!("step {at} shows nothing new"));
        }
        last = Some(now);
    }
    errors
}

/// Alera draws component, deployment, use case, C4 and sequence diagrams
/// (PlantUML), and flowchart, C4, architecture and sequence diagrams (Mermaid).
/// Other kinds have no 3D view.
fn valid_alera(source: &str) -> bool {
    let lines: Vec<&str> = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("%%") && !line.starts_with('\''))
        .collect();
    let Some(first) = lines.first() else {
        return false;
    };
    if first.starts_with("@startuml") {
        return lines.contains(&"@enduml")
            && !lines.iter().any(|line| {
                ["class ", "abstract ", "enum ", "[*]"]
                    .iter()
                    .any(|other| line.starts_with(other))
                    || *line == "start"
            });
    }
    let kind = first.split_whitespace().next().unwrap_or("");
    matches!(
        kind,
        "flowchart"
            | "graph"
            | "sequenceDiagram"
            | "C4Context"
            | "C4Container"
            | "C4Component"
            | "C4Dynamic"
            | "C4Deployment"
            | "architecture"
            | "architecture-beta"
    )
}

// Lesson quizzes are graded by JavaScript. Keep the integer domain identical.
fn safe_integer(value: &Value) -> Option<i64> {
    let n = value.as_f64()?;
    (n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0).then_some(n as i64)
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
        "order" | "match" => {
            let valid = (2..=8).contains(&count)
                && options.is_some_and(|items| items.iter().all(nonblank))
                && key.and_then(Value::as_array).is_some_and(|items| {
                    let mut seen = HashSet::new();
                    items.len() == count
                        && items.iter().all(|n| {
                            safe_integer(n)
                                .is_some_and(|i| (0..count as i64).contains(&i) && seen.insert(i))
                        })
                });
            if !valid {
                errors.push(
                    "order and match need 2–8 options and a permutation of their indexes"
                        .to_owned(),
                );
            }
            if quiz["format"] == "match"
                && !quiz["terms"]
                    .as_array()
                    .is_some_and(|terms| terms.len() == count && terms.iter().all(nonblank))
            {
                errors.push("match needs one term per option".to_owned());
            }
        }
        "estimate" => {
            let valid = match (
                safe_integer(&quiz["min"]),
                safe_integer(&quiz["max"]),
                safe_integer(&quiz["key"]),
                quiz.get("tolerance").map_or(Some(0), safe_integer),
            ) {
                (Some(lo), Some(hi), Some(k), Some(tol)) => {
                    (lo..=hi).contains(&k) && (0..hi - lo).contains(&tol)
                }
                _ => false,
            };
            if !valid {
                errors.push("estimate needs integer min < max, a key in range and optional nonnegative tolerance smaller than the range".to_owned());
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
            "bad format {other:?} (mcq, multi, truefalse, short, order, match, estimate)"
        )),
    }
    if text_empty(quiz.get("explanation")) && text_empty(quiz.get("model_answer")) {
        errors.push("needs explanation or model_answer".to_owned());
    }
    errors
}

/// Go's `url.PathUnescape`, leaving malformed escapes untouched.
fn path_unescape(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}

/// Targets of Go's markdown `source:` links, without their optional fragment.
fn source_links(md: &str) -> Vec<String> {
    let bytes = md.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'(' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'<' {
            j += 1;
        }
        if !md[j..].starts_with("source:") {
            i += 1;
            continue;
        }
        j += "source:".len();
        let start = j;
        while j < bytes.len()
            && !matches!(bytes[j], b')' | b'>' | b'#' | b' ' | b'\t' | b'\r' | b'\n')
        {
            j += 1;
        }
        if j == start {
            i += 1;
            continue;
        }
        let target = md[start..j].to_owned();
        if j < bytes.len() && bytes[j] == b'#' {
            j += 1;
            while j < bytes.len() && !matches!(bytes[j], b')' | b'>' | b' ' | b'\t' | b'\r' | b'\n')
            {
                j += 1;
            }
        }
        if j < bytes.len() && bytes[j] == b'>' {
            j += 1;
        }
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'"' {
            j += 1;
            while j < bytes.len() && bytes[j] != b'"' && bytes[j] != b'\n' {
                j += 1;
            }
            if j >= bytes.len() || bytes[j] != b'"' {
                i += 1;
                continue;
            }
            j += 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
        }
        if j < bytes.len() && bytes[j] == b')' {
            out.push(target);
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

fn check_source(out: &mut Validation, course_dir: &Path, where_: &str, target: &str) {
    let decoded = path_unescape(target);
    let Ok(path) = fsutil::safe_join(course_dir, &decoded) else {
        out.errors.push(format!(
            "{where_}: source link {target:?} leaves the course folder"
        ));
        return;
    };
    if !path.exists() {
        out.errors.push(format!(
            "{where_}: source link {target:?}: file not found in the course folder"
        ));
    }
}

#[derive(Default)]
pub(super) struct CourseInfo {
    pub(super) languages: Vec<String>,
    pub(super) primary_language: String,
    pub(super) modules: HashSet<String>,
    pub(super) module_order: Vec<String>,
    pub(super) lesson_ids: HashSet<String>,
    pub(super) disk_lesson_ids: HashSet<String>,
}

fn disk_lessons(course_dir: &Path) -> Vec<String> {
    let mut ids: Vec<String> = fs::read_dir(course_dir.join("study").join("lessons"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && !entry.file_name().to_string_lossy().starts_with('.')
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    ids.sort();
    ids
}

fn course_info(course_dir: &Path) -> CourseInfo {
    let study = course_dir.join("study");
    let mut info = CourseInfo::default();
    if let Some(course) = read_json(&study.join("course.json")) {
        info.languages = course
            .get("languages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        info.primary_language = course
            .get("primary_language")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
    }
    if info.primary_language.is_empty() {
        info.primary_language = info
            .languages
            .first()
            .cloned()
            .unwrap_or_else(|| "en".to_owned());
    }
    if let Some(syllabus) = read_json(&study.join("syllabus.json")) {
        for module in syllabus
            .get("modules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = module.get("id").and_then(Value::as_str) {
                info.modules.insert(id.to_owned());
            }
            for lesson in module
                .get("lessons")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(id) = lesson.get("id").and_then(Value::as_str) {
                    info.lesson_ids.insert(id.to_owned());
                }
            }
        }
    }
    info.disk_lesson_ids = disk_lessons(course_dir).into_iter().collect();
    info
}

fn validate_lesson(
    out: &mut Validation,
    course_dir: &Path,
    dir: &Path,
    lid: &str,
    info: &CourseInfo,
) {
    let rel = format!("lessons/{lid}");
    match read_json_checked(&dir.join("lesson.json")) {
        Ok(Some(meta)) => {
            let created = meta.get("created").and_then(Value::as_str).unwrap_or("");
            let updated = meta.get("updated").and_then(Value::as_str).unwrap_or("");
            out.errors.extend(timestamp_errors(
                &format!("{rel}/lesson.json"),
                &[created, updated],
            ));
            let id = meta.get("id").and_then(Value::as_str).unwrap_or("");
            if id != lid {
                out.errors.push(format!(
                    "{rel}/lesson.json: id {id:?} must equal the folder name"
                ));
            }
            if text_empty(meta.get("title")) {
                out.errors.push(format!("{rel}/lesson.json: no title"));
            }
            let module = meta.get("module").and_then(Value::as_str).unwrap_or("");
            if !module.is_empty() && !info.modules.is_empty() && !info.modules.contains(module) {
                out.warnings.push(format!(
                    "{rel}/lesson.json: module {module} is not in the syllabus"
                ));
            }
            if let Some(url) = meta
                .get("primary_source")
                .and_then(|source| source.get("url"))
                .and_then(Value::as_str)
                && let Some(target) = url.strip_prefix("source:")
            {
                check_source(
                    out,
                    course_dir,
                    &format!("{rel}/lesson.json"),
                    target.split('#').next().unwrap_or(""),
                );
            }
        }
        Ok(None) => out.errors.push(format!("{rel}/lesson.json: missing")),
        Err(error) => out.errors.push(format!("{rel}/lesson.json: {error}")),
    }

    let mut names: Vec<String> = fs::read_dir(dir)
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
    let mut md_langs = Vec::new();
    for name in names {
        let lang = name
            .strip_prefix("lesson.")
            .and_then(|s| s.strip_suffix(".md"))
            .unwrap_or("")
            .to_owned();
        md_langs.push(lang.clone());
        let where_ = format!("{rel}/{name}");
        let md = match fsutil::read_text(&dir.join(&name)) {
            Ok(Some(text)) => text,
            Ok(None) => String::new(),
            Err(error) => {
                out.errors.push(format!("{where_}: {error}"));
                continue;
            }
        };
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        for fence in fenced_blocks(&md) {
            let kind = fence.info.split_whitespace().next().unwrap_or("");
            if kind.is_empty() {
                continue;
            }
            let at = format!("{where_}:{}", fence.line);
            if fence.inner && matches!(kind, "quiz" | "diagram" | "alera" | "anatomy") {
                out.errors.push(format!("{at}: unterminated {kind} block"));
                continue;
            }
            match kind {
                "quiz" => {
                    let quiz: Value = match serde_json::from_str(&fence.body) {
                        Ok(quiz) => quiz,
                        Err(error) => {
                            out.errors
                                .push(format!("{at}: quiz block is not valid JSON: {error}"));
                            continue;
                        }
                    };
                    let id = quiz.get("id").and_then(Value::as_str).unwrap_or("");
                    for error in validate_quiz(&quiz) {
                        out.errors.push(format!("{at}: quiz {id}: {error}"));
                    }
                    if text_empty(quiz.get("concept")) {
                        out.warnings.push(format!("{at}: quiz {id} has no concept"));
                    }
                    if !id.is_empty() {
                        if !seen.insert(id.to_owned()) {
                            out.errors.push(format!("{at}: duplicate quiz id {id}"));
                        }
                        ids.push(id.to_owned());
                    }
                }
                "anatomy" => match serde_json::from_str::<Value>(&fence.body) {
                    Err(error) => out
                        .errors
                        .push(format!("{at}: anatomy block is not valid JSON: {error}")),
                    Ok(block) => out.errors.extend(
                        anatomy_errors(&block)
                            .into_iter()
                            .map(|error| format!("{at}: anatomy {error}")),
                    ),
                },
                "alera" if !valid_alera(&fence.body) => out.errors.push(format!(
                    "{at}: alera needs a PlantUML (@startuml … @enduml) component, deployment, use case, C4 or sequence diagram, or a Mermaid flowchart, C4, architecture-beta or sequenceDiagram"
                )),
                "diagram" => {
                    let diagram: Value = match serde_json::from_str(&fence.body) {
                        Ok(diagram) => diagram,
                        Err(error) => {
                            out.errors
                                .push(format!("{at}: diagram block is not valid JSON: {error}"));
                            continue;
                        }
                    };
                    let src = diagram.get("src").and_then(Value::as_str).unwrap_or("");
                    if src.is_empty() {
                        out.errors.push(format!("{at}: diagram block without src"));
                        continue;
                    }
                    let name = envelope::strip_ext(src);
                    if name.is_empty() || fsutil::check_rel(&name).is_err() {
                        out.errors.push(format!(
                            "{at}: diagram src {src:?} leaves the lesson folder"
                        ));
                        continue;
                    }
                    let diag_dir = dir.join("diagrams");
                    let Ok(Some((source, ext))) = envelope::find_source(&diag_dir, &name) else {
                        out.errors.push(format!(
                            "{at}: diagram {src}: diagrams/{name} (.d2, .fig.json, or .puml) not found"
                        ));
                        continue;
                    };
                    let mut tier_b = false;
                    if ext == ".fig.json"
                        && let Ok(bytes) = fs::read(source)
                        && let Ok(fig) = envelope::parse_fig(&bytes)
                    {
                        tier_b = matches!(fig.engine.as_str(), "chem" | "chart" | "geo" | "wave");
                    }
                    if !tier_b {
                        let Ok(svg) = fsutil::safe_join(&diag_dir, &format!("{name}.svg")) else {
                            continue;
                        };
                        if !svg.is_file() {
                            out.warnings.push(format!(
                                "{at}: diagram {src}: diagrams/{name}.svg not rendered yet"
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        ids.sort();
        quiz_ids.insert(lang, ids);
        for target in source_links(&md) {
            check_source(out, course_dir, &where_, &target);
        }
    }

    if md_langs.is_empty() {
        out.errors.push(format!("{rel}: no lesson.<lang>.md file"));
    }
    for lang in &md_langs {
        if !info.languages.is_empty() && !info.languages.iter().any(|l| l == lang) {
            out.warnings.push(format!(
                "{rel}: lesson.{lang}.md is not in a course language"
            ));
        }
    }
    if md_langs.len() > 1 {
        let first = quiz_ids
            .get(&md_langs[0])
            .map_or(String::new(), |ids| ids.join(","));
        let second = quiz_ids
            .get(&md_langs[1])
            .map_or(String::new(), |ids| ids.join(","));
        if first != second {
            out.errors.push(format!(
                "{rel}: quiz ids differ between lesson.{}.md ({first}) and lesson.{}.md ({second})",
                md_langs[0], md_langs[1]
            ));
        }
    }
}

/// All validation findings for one lesson, including Go's warnings.
pub fn lesson_report(course_dir: &Path, lid: &str) -> Validation {
    let mut out = Validation::default();
    let Ok(dir) = fsutil::safe_join(&course_dir.join("study").join("lessons"), lid) else {
        return out;
    };
    if !dir.is_dir() {
        return out;
    }
    let info = course_info(course_dir);
    validate_lesson(&mut out, course_dir, &dir, lid, &info);
    out
}

/// Errors for one lesson, or `None` when it is fine or absent.
pub fn lesson_problems(course_dir: &Path, lid: &str) -> Option<Vec<String>> {
    let report = lesson_report(course_dir, lid);
    (!report.errors.is_empty()).then_some(report.errors)
}

#[cfg(test)]
mod learning_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quiz_keys_match_the_interaction() {
        let mut q = json!({"id":"q", "prompt":"Sort", "format":"order", "options":["B","A"], "key":[1,0], "explanation":"A first."});
        assert!(validate_quiz(&q).is_empty());
        q["format"] = json!("match");
        assert!(!validate_quiz(&q).is_empty());
        q["terms"] = json!(["first", "second"]);
        assert!(validate_quiz(&q).is_empty());
        for key in [json!([1, 1]), json!([1, 0.2]), json!([0]), json!([-1, 1])] {
            q["key"] = key;
            assert!(!validate_quiz(&q).is_empty());
        }
        let mut q = json!({"id":"q", "prompt":"Estimate", "format":"estimate", "min":-2, "max":2, "key":0, "explanation":"Equal."});
        assert!(validate_quiz(&q).is_empty());
        q["tolerance"] = json!(-1);
        assert!(!validate_quiz(&q).is_empty());
    }

    #[test]
    fn anatomy_names_what_is_wrong() {
        let guide = crate::visual::guide("anatomy").unwrap();
        let json = guide
            .split("```anatomy")
            .last()
            .and_then(|rest| rest.split("```").next())
            .unwrap();
        let good: Value = serde_json::from_str(json).unwrap();
        assert_eq!(anatomy_errors(&good), Vec::<String>::new());
        for (path, value, said) in [
            ("/parts/0/kind", json!("mixer"), "kind must be"),
            ("/parts/1/id", json!("qa"), "two parts have the id"),
            ("/parts/1/at", json!([0, 0]), "same place"),
            ("/links/0/to", json!("nobody"), "two different parts"),
            ("/steps/0/values/qa", json!(13), "whole number"),
            ("/steps/1/flow", json!(["nothing"]), "unknown link"),
            ("/steps/1/states/a", json!("happy"), "states needs"),
            ("/steps/2", good["steps"][1].clone(), "nothing new"),
            ("/title", json!(" "), "title"),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(path).unwrap() = value;
            let errors = anatomy_errors(&bad).join("; ");
            assert!(errors.contains(said), "{path}: {errors}");
        }
        let step = |a: Value| json!({"label":"Start","detail":"Two jobs.","values":a});
        let mut old = json!({"title":"Load","unit":"jobs","view":"stacks","channels":["A","B"],
            "steps":[step(json!([2, 0])), step(json!([1, 1]))]});
        assert!(anatomy_errors(&old).is_empty());
        old["steps"][1]["values"] = json!([1]);
        assert!(!anatomy_errors(&old).is_empty());
    }

    #[test]
    fn alera_accepts_only_diagrams_with_a_3d_view() {
        for good in [
            "@startuml\n[App] --> [API]\n@enduml",
            "' a note\n@startuml\nactor User\nUser -> Web : Hi\n@enduml",
            "sequenceDiagram\n  A->>B: Hi",
            "%% title\nflowchart LR\n  a --> b",
        ] {
            assert!(valid_alera(good), "{good}");
        }
        for bad in [
            "",
            "@startuml\n[App]",
            "@startuml\nclass Order\n@enduml",
            "@startuml\nstart\n:Work;\nstop\n@enduml",
            "classDiagram\n  class Order",
            "{\"title\":\"x\"}",
        ] {
            assert!(!valid_alera(bad), "{bad}");
        }
    }
}
