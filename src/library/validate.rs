//! Shared validation of course and lesson files, mirroring Go's
//! `internal/library/validate.go` subset used by imports and lesson details.

use crate::fsutil;
use crate::model::Validation;
use serde_json::Value;

// Include the existing envelope helpers here so every integration test that
// includes `library.rs` needs no extra module declaration.
#[allow(dead_code)]
#[path = "../visual/envelope.rs"]
mod envelope;

#[allow(dead_code)]
#[derive(Debug)]
enum VisualError {
    Invalid(String),
    Fs(fsutil::FsError),
}

impl From<fsutil::FsError> for VisualError {
    fn from(error: fsutil::FsError) -> Self {
        Self::Fs(error)
    }
}

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

fn read_json(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok()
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
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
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
fn valid_timestamp(s: &str) -> bool {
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

fn valid_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

/// Go's `ValidateCourseJSON`, with serde's parse error on malformed input.
pub fn course_json_errors(data: &[u8]) -> Vec<String> {
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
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

/// Validation of a course after a package import.
pub fn validate_course(course_dir: &Path) -> Validation {
    let mut out = Validation::default();
    let path = course_dir.join("study").join("course.json");
    let Ok(data) = fs::read(path) else {
        out.errors
            .push("course.json: cannot read course settings".to_owned());
        return out;
    };
    out.errors = course_json_errors(&data);
    out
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

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Go's `url.PathUnescape`, leaving malformed escapes untouched.
fn path_unescape(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_digit(bytes[i + 1]), hex_digit(bytes[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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
struct CourseInfo {
    languages: Vec<String>,
    modules: HashSet<String>,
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
    }
    if let Some(syllabus) = read_json(&study.join("syllabus.json")) {
        info.modules = syllabus
            .get("modules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| m.get("id").and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
    }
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
    match fs::read(dir.join("lesson.json")) {
        Ok(bytes) => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            match serde_json::from_slice::<Value>(bytes) {
                Ok(meta) => {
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
                    if !module.is_empty()
                        && !info.modules.is_empty()
                        && !info.modules.contains(module)
                    {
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
                Err(error) => out.errors.push(format!("{rel}/lesson.json: {error}")),
            }
        }
        Err(_) => out.errors.push(format!("{rel}/lesson.json: missing")),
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
        let md = match fs::read_to_string(dir.join(&name)) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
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
            if fence.inner && matches!(kind, "quiz" | "diagram") {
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
