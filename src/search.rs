//! BM25 retrieval over a course's digests and lessons, mirroring Go's
//! `internal/search`. `pages` is the page-only wrapper used by the NEED retry
//! of `thread.answer`; `search` backs `carrel-rs search`.
//!
//! This module is nested in `library.rs` so test crates that include that file
//! get it too: it depends only on `std`, `serde_json` and `fsutil`. The index is
//! cached in memory per course and rebuilt when a source changes; nothing is
//! written to disk.

use crate::fsutil;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const KIND_PAGE: &str = "page";
pub const KIND_LESSON: &str = "lesson";

const NEED_K: usize = 8;
const DEFAULT_K: usize = 10;
const K1: f64 = 1.2;
const B: f64 = 0.75;
const LESSON_WEIGHT: f64 = 0.8;
const GLOSSARY_WEIGHT: f64 = 0.5;
const NEED_BUDGET: usize = 14_000;

/// One ranked document. Page hits set `file`/`page`; lesson hits set
/// `lesson`/`lang`. Both set `heading`, `text` and `score`.
#[derive(Clone, Debug)]
pub struct Hit {
    pub kind: &'static str,
    pub file: String,
    pub page: usize,
    pub lesson: String,
    pub lang: String,
    pub heading: String,
    pub text: String,
    pub score: f64,
}

/// Narrowing for [`search`]. Zero `k` uses Go's default of ten; empty `kinds`
/// searches pages and lessons; non-empty `files` limits results to those PDF
/// pages.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub k: usize,
    pub kinds: Vec<&'static str>,
    pub files: Vec<String>,
}

struct Doc {
    hit: Hit,
    weight: f64,
    tf: HashMap<String, usize>,
    length: usize,
}

struct Section {
    heading: String,
    body: String,
}

struct GlossTerm {
    main: Vec<(String, Vec<String>)>,
    full: Vec<(String, Vec<String>)>,
}

struct Index {
    docs: Vec<Doc>,
    gloss: Vec<GlossTerm>,
}

struct CacheEntry {
    fingerprint: String,
    index: Arc<Index>,
}

static CACHE: OnceLock<Mutex<HashMap<PathBuf, CacheEntry>>> = OnceLock::new();
static BUILDS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();

/// Best page hits for `query`, ranked with the same BM25 parameters as Go.
/// The NEED retry reads the same index as `search` (lessons included) but
/// filters the ranked results to page hits and skips glossary expansion.
pub fn pages(course_dir: &Path, query: &str) -> Vec<Hit> {
    let opt = Options {
        k: NEED_K,
        kinds: vec![KIND_PAGE],
        files: Vec::new(),
    };
    search_with(course_dir, query, &opt, false)
}

/// Best hits of the requested kinds for `query`, best first. Never fails.
pub fn search(course_dir: &Path, query: &str, opt: &Options) -> Vec<Hit> {
    search_with(course_dir, query, opt, true)
}

fn search_with(course_dir: &Path, query: &str, opt: &Options, glossary: bool) -> Vec<Hit> {
    let query_tokens = tokens(query);
    if query_tokens.is_empty() {
        return Vec::new();
    }
    let Ok(dir) = std::path::absolute(course_dir) else {
        return Vec::new();
    };
    let index = load_index(&dir);
    let empty = Vec::new();
    let terms = if glossary { &index.gloss } else { &empty };
    rank(&index.docs, &query_tokens, terms, opt)
}

/// Go's `needPrompt`: page blocks first, the no-pages fallback otherwise.
pub fn need_prompt(course_dir: &Path, query: &str) -> String {
    let mut blocks = String::new();
    let mut used = 0;
    for hit in pages(course_dir, query) {
        let block = page_block(&hit);
        if used + block.len() > NEED_BUDGET {
            break;
        }
        used += block.len();
        blocks.push_str(&block);
    }
    if blocks.is_empty() {
        return no_pages_prompt(query);
    }
    format!(
        "Course pages found for {query:?}:\n\n{blocks}Answer the learner now, with the same rules. NEED is no longer available."
    )
}

/// A page as a prompt shows it, with how to cite it.
pub fn page_block(hit: &Hit) -> String {
    let (file, page) = (&hit.file, hit.page);
    format!(
        "### {file} p. {page} (cite as `source:{file}#page={page}`)\n\n{}\n\n",
        hit.text.trim()
    )
}

/// Go's zero-hit prompt, also used when a course directory cannot be resolved.
pub fn no_pages_prompt(topic: &str) -> String {
    format!(
        "No course page matches {topic:?}. Answer the learner now from what you have, and say what the course does not cover. NEED is no longer available."
    )
}

// ------------------------------------------------------------ CLI shape

/// Go's `courseDirArg`: a course folder or its `study/` folder.
pub fn course_dir(input: &Path) -> Result<PathBuf, String> {
    let mut abs = std::path::absolute(input).map_err(|error| error.to_string())?;
    if abs.file_name().is_some_and(|name| name == "study") && abs.join("course.json").is_file() {
        abs.pop();
    }
    if !abs.join("study").join("course.json").is_file() {
        return Err(format!(
            "{} is not a course folder (no study/course.json)",
            abs.display()
        ));
    }
    Ok(abs)
}

/// Go's `relFile`: a slash path relative to the course, jailed with `fsutil`.
/// Absolute inputs inside the course and a stale leading course-folder name
/// are both accepted; anything outside the course is an error.
pub fn rel_file(course_dir: &Path, f: &str) -> Result<PathBuf, String> {
    let f = f.trim();
    if f.is_empty() {
        return Err("empty file path".to_owned());
    }
    let native = PathBuf::from(if cfg!(windows) {
        f.replace('/', "\\")
    } else {
        f.to_owned()
    });
    let rel = if native.is_absolute() {
        relative_from_absolute(course_dir, &native)?
    } else {
        clean_rel(&f.replace('\\', "/"))?
    };
    let joined = fsutil::safe_join(course_dir, &rel).map_err(|e| e.to_string())?;
    if !joined.exists()
        && let Some(base) = course_dir.file_name().and_then(|name| name.to_str())
        && let Some(stripped) = rel.strip_prefix(&format!("{base}/"))
    {
        let stripped = clean_rel(stripped)?;
        fsutil::safe_join(course_dir, &stripped).map_err(|e| e.to_string())?;
        return Ok(PathBuf::from(stripped));
    }
    Ok(PathBuf::from(rel))
}

fn relative_from_absolute(course_dir: &Path, abs: &Path) -> Result<String, String> {
    let root = fsutil::safe_join(course_dir, ".").map_err(|e| e.to_string())?;
    if let Ok(target) = abs.canonicalize() {
        let rel = target
            .strip_prefix(&root)
            .map_err(|_| "path outside the course".to_owned())?;
        return clean_rel(&slash(rel));
    }
    // A missing file still has a jailable lexical path under the course root.
    let root = std::path::absolute(course_dir).map_err(|e| e.to_string())?;
    let rel = abs
        .strip_prefix(&root)
        .map_err(|_| "path outside the course".to_owned())?;
    clean_rel(&slash(rel))
}

/// Go's `path.Clean` on a relative path, then the same jail check: safe
/// internal `..` segments collapse, an escape above the course is refused.
fn clean_rel(raw: &str) -> Result<String, String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in raw.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err("path outside the course".to_owned());
                }
            }
            part => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Err("empty file path".to_owned());
    }
    let cleaned = parts.join("/");
    fsutil::check_rel(&cleaned).map_err(|e| e.to_string())?;
    Ok(cleaned)
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Go's `searchableCourse` refusal, checked before any study file is read.
pub fn restricted_error(course_dir: &Path) -> Option<String> {
    let base = course_dir.file_name()?.to_string_lossy().into_owned();
    let mut restricted = json_bool(&course_dir.join("study").join("course.json"), "restricted");
    if let Some(parent) = course_dir.parent()
        && let Some(value) = json_value(&parent.join("carrel.json"))
        && let Some(names) = value.get("restricted_folders").and_then(Value::as_array)
    {
        restricted |= names
            .iter()
            .filter_map(Value::as_str)
            .any(|name| name.eq_ignore_ascii_case(&base));
    }
    restricted.then(|| format!("{base} is a restricted course: search and pages do not read it"))
}

/// First line of one CLI hit, Go's `%q` heading rendered with Rust's Debug.
pub fn hit_line(hit: &Hit) -> String {
    if hit.kind == KIND_LESSON {
        format!(
            "lesson {} ({}) {:?} ({:.2})",
            hit.lesson, hit.lang, hit.heading, hit.score
        )
    } else {
        format!("{} p. {} ({:.2})", hit.file, hit.page, hit.score)
    }
}

/// Go's `snippet`: whitespace squeezed, first `n` runes, `...` when cut.
pub fn snippet(text: &str, n: usize) -> String {
    let squeezed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let runes: Vec<char> = squeezed.chars().collect();
    if runes.len() <= n {
        return squeezed;
    }
    format!("{}...", runes[..n].iter().collect::<String>())
}

/// Complete stdout of `carrel-rs search` for the given hits.
pub fn render_hits(hits: &[Hit]) -> String {
    if hits.is_empty() {
        return "no match\n".to_owned();
    }
    let mut out = String::new();
    for hit in hits {
        out.push_str(&hit_line(hit));
        out.push('\n');
        out.push_str("  ");
        out.push_str(&snippet(&hit.text, 300));
        out.push('\n');
    }
    out
}

/// Stdout of `carrel-rs pages` when the digest or page range has no text.
pub fn no_digest_message(file: &str, from: i32, to: i32) -> String {
    format!("no digest pages for {file} p. {from}-{to} (check the file name and the page range)")
}

fn json_value(path: &Path) -> Option<Value> {
    crate::fsutil::read_json_value(path)
}

fn json_bool(path: &Path, key: &str) -> bool {
    json_value(path)
        .and_then(|value| value.get(key)?.as_bool())
        .unwrap_or(false)
}

// ------------------------------------------------------------ cache

/// Evict one course from the in-memory BM25 index cache (called on course/lesson/digest edits or deletes).
pub fn invalidate(course_dir: &Path) {
    let dir = std::path::absolute(course_dir).unwrap_or_else(|_| course_dir.to_path_buf());
    if let Some(cache) = CACHE.get() {
        let mut guard = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(&dir);
    }
}

/// Rebuild count for one absolute course dir, exposed for contract tests.
pub fn builds(course_dir: &Path) -> usize {
    let Ok(dir) = std::path::absolute(course_dir) else {
        return 0;
    };
    let builds = BUILDS.get_or_init(|| Mutex::new(HashMap::new()));
    builds
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&dir)
        .copied()
        .unwrap_or(0)
}

fn load_index(course_dir: &Path) -> Arc<Index> {
    let sources = scan_sources(course_dir);
    let fingerprint = fingerprint(&sources);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(entry) = cache.get(course_dir)
        && entry.fingerprint == fingerprint
    {
        return Arc::clone(&entry.index);
    }
    let index = Arc::new(build_index(course_dir));
    {
        let builds = BUILDS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut builds = builds
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *builds.entry(course_dir.to_path_buf()).or_insert(0) += 1;
    }
    cache.insert(
        course_dir.to_path_buf(),
        CacheEntry {
            fingerprint,
            index: Arc::clone(&index),
        },
    );
    index
}

fn build_index(course_dir: &Path) -> Index {
    Index {
        docs: collect_docs(course_dir),
        gloss: load_glossary(course_dir),
    }
}

// ------------------------------------------------------------ sources

/// A source stamp: slash path relative to the course, size and mtime.
struct Source {
    rel: String,
    size: u64,
    mtime: u128,
}

fn source(abs: &Path, rel: String) -> Option<Source> {
    let meta = fs::metadata(abs).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    Some(Source {
        rel,
        size: meta.len(),
        mtime,
    })
}

fn scan_sources(course_dir: &Path) -> Vec<Source> {
    let study = course_dir.join("study");
    let mut out = Vec::new();

    let digest_dir = study.join("digest");
    let mut files = Vec::new();
    walk(&digest_dir, &digest_dir, "", &mut files);
    files.sort();
    for (abs, rel) in files {
        if let Some(src) = source(&abs, format!("study/digest/{rel}")) {
            out.push(src);
        }
    }

    for (abs, lesson, lang) in lesson_paths(course_dir) {
        let rel = format!("study/lessons/{lesson}/lesson.{lang}.md");
        if let Some(src) = source(&abs, rel) {
            out.push(src);
        }
    }

    for name in ["glossary.json", "materials.json"] {
        let rel = format!("study/{name}");
        if let Some(src) = source(&study.join(name), rel) {
            out.push(src);
        }
    }
    out
}

fn fingerprint(sources: &[Source]) -> String {
    let mut out = String::new();
    for src in sources {
        out.push_str(&format!("{}\0{}\0{}\n", src.rel, src.size, src.mtime));
    }
    out
}

fn collect_docs(course_dir: &Path) -> Vec<Doc> {
    let digest_dir = course_dir.join("study").join("digest");
    let mut files = Vec::new();
    walk(&digest_dir, &digest_dir, "", &mut files);
    files.sort();

    let rules = crate::materials::load(course_dir).unwrap_or_default().rules;
    let mut docs = Vec::new();
    for (abs, rel) in files {
        let Some(pdf) = rel.strip_suffix(".md") else {
            continue;
        };
        let Some(weight) = role_weight(crate::materials::resolve(&rules, pdf).0) else {
            continue;
        };
        let Ok(md) = fs::read_to_string(&abs) else {
            continue;
        };
        let (_, sections) = split_sections(&md);
        for section in sections {
            let Some(page) = page_number(&section.heading) else {
                continue;
            };
            let heading = page_title(&section.body);
            // The slide title counts three times: it appears once in the
            // body, and Go indexes two extra copies of it.
            let indexed = format!("{heading}\n{heading}\n{}", section.body);
            let (tf, length) = term_freq(&indexed);
            docs.push(Doc {
                hit: Hit {
                    kind: KIND_PAGE,
                    file: pdf.to_owned(),
                    page,
                    lesson: String::new(),
                    lang: String::new(),
                    heading,
                    text: section.body,
                    score: 0.0,
                },
                weight,
                tf,
                length,
            });
        }
    }
    docs.extend(collect_lesson_docs(course_dir));
    docs
}

/// Direct subfolders of `study/lessons/<id>/`, only `lesson.<lang>.md` files.
fn lesson_paths(course_dir: &Path) -> Vec<(PathBuf, String, String)> {
    let lessons_dir = course_dir.join("study").join("lessons");
    let Ok(dirs) = fs::read_dir(&lessons_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = dirs
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    dirs.sort();

    let mut paths = Vec::new();
    for dir in dirs {
        let Some(lesson) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !fsutil::valid_name(lesson) {
            continue;
        }
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<(String, String, PathBuf)> = Vec::new();
        for entry in files.flatten() {
            if entry.file_type().is_ok_and(|kind| !kind.is_file()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(lang) = lang_of(&name) else {
                continue;
            };
            entries.push((lang, name, entry.path()));
        }
        entries.sort_by(|left, right| left.1.cmp(&right.1));
        for (lang, _, path) in entries {
            paths.push((path, lesson.to_owned(), lang));
        }
    }
    paths
}

fn collect_lesson_docs(course_dir: &Path) -> Vec<Doc> {
    let mut docs = Vec::new();
    for (path, lesson, lang) in lesson_paths(course_dir) {
        let Ok(md) = fs::read_to_string(path) else {
            continue;
        };
        let (pre, sections) = split_sections(&md);
        let heading = first_title(&pre);
        let body = drop_title(&pre);
        let body = body.trim();
        if !body.is_empty() {
            push_lesson_doc(&mut docs, &lesson, &lang, &heading, body, body);
        }
        for section in sections {
            let indexed = format!(
                "{}\n{}\n{}\n{}",
                section.heading, section.heading, section.heading, section.body
            );
            push_lesson_doc(
                &mut docs,
                &lesson,
                &lang,
                &section.heading,
                &section.body,
                &indexed,
            );
        }
    }
    docs
}

fn push_lesson_doc(
    docs: &mut Vec<Doc>,
    lesson: &str,
    lang: &str,
    heading: &str,
    text: &str,
    indexed: &str,
) {
    let (tf, length) = term_freq(indexed);
    if length == 0 {
        return;
    }
    docs.push(Doc {
        hit: Hit {
            kind: KIND_LESSON,
            file: String::new(),
            page: 0,
            lesson: lesson.to_owned(),
            lang: lang.to_owned(),
            heading: heading.to_owned(),
            text: text.to_owned(),
            score: 0.0,
        },
        weight: LESSON_WEIGHT,
        tf,
        length,
    });
}

fn lang_of(name: &str) -> Option<String> {
    let lang = name.strip_prefix("lesson.")?.strip_suffix(".md")?;
    if lang.is_empty() || lang.contains('.') {
        None
    } else {
        Some(lang.to_owned())
    }
}

fn walk(root: &Path, dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if fsutil::check_rel(&rel).is_err() {
            continue;
        }
        let path = match fsutil::safe_join(root, &rel) {
            Ok(path) => path,
            Err(_) => continue,
        };
        if path.is_dir() {
            walk(root, &path, &rel, out);
        } else if rel.ends_with(".md") {
            out.push((path, rel));
        }
    }
}

/// Go's `roleWeight`: only course, exercise and notes pages are readable.
pub fn role_weight(role: &str) -> Option<f64> {
    match role {
        "course" | "exercise" => Some(1.0),
        "notes" => Some(0.6),
        _ => None,
    }
}

/// Resolve a course-relative file's role with Go's `materials.Resolve`
/// precedence, including the file-name guess for files without a rule.
pub fn role(course_dir: &Path, rel: &Path) -> String {
    let rules = crate::materials::load(course_dir).unwrap_or_default().rules;
    crate::materials::resolve(&rules, &slash(rel)).0.to_owned()
}

// ------------------------------------------------------------ glossary

/// `study/glossary.json`: only terms with tokens in at least two languages.
/// `main` drops parenthetical acronyms so the term matches without them;
/// `full` keeps them so the other language's acronym can be added.
fn load_glossary(course_dir: &Path) -> Vec<GlossTerm> {
    let Some(doc) = json_value(&course_dir.join("study").join("glossary.json")) else {
        return Vec::new();
    };
    let Some(terms) = doc.get("terms").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for term in terms {
        let Some(by_lang) = term.get("term").and_then(Value::as_object) else {
            continue;
        };
        let mut gloss = GlossTerm {
            main: Vec::new(),
            full: Vec::new(),
        };
        for (lang, value) in by_lang {
            let Some(text) = value.as_str() else {
                continue;
            };
            let full = tokens(text);
            let main = tokens(&strip_parenthetical(text));
            if !full.is_empty() {
                gloss.full.push((lang.clone(), full));
            }
            if !main.is_empty() {
                gloss.main.push((lang.clone(), main));
            }
        }
        if gloss.main.len() >= 2 {
            out.push(gloss);
        }
    }
    out
}

/// Go's `\([^)]*\)` removal, without a regex dependency.
fn strip_parenthetical(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '('
            && let Some(end) = chars[i + 1..].iter().position(|c| *c == ')')
        {
            i += end + 2;
            out.push(' ');
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Query terms weigh 1; a term found in one language adds the full term in
/// every other language at 0.5, never lowering a token already present.
fn expand(terms: &[GlossTerm], query_tokens: &[String]) -> Vec<(String, f64)> {
    let mut weights: Vec<(String, f64)> = Vec::new();
    for token in query_tokens {
        if let Some(entry) = weights.iter_mut().find(|(term, _)| term == token) {
            entry.1 = 1.0;
        } else {
            weights.push((token.clone(), 1.0));
        }
    }
    for gloss in terms {
        for (lang, toks) in &gloss.main {
            if !contains_seq(query_tokens, toks) {
                continue;
            }
            for (other, others) in &gloss.full {
                if other == lang {
                    continue;
                }
                for token in others {
                    match weights.iter_mut().find(|(term, _)| term == token) {
                        Some((_, weight)) if *weight < GLOSSARY_WEIGHT => {
                            *weight = GLOSSARY_WEIGHT;
                        }
                        None => weights.push((token.clone(), GLOSSARY_WEIGHT)),
                        _ => {}
                    }
                }
            }
        }
    }
    weights
}

fn contains_seq(xs: &[String], seq: &[String]) -> bool {
    seq.len() <= xs.len()
        && (0..=xs.len() - seq.len()).any(|start| xs[start..start + seq.len()] == *seq)
}

// ------------------------------------------------------------ BM25

fn rank(docs: &[Doc], query_tokens: &[String], gloss: &[GlossTerm], opt: &Options) -> Vec<Hit> {
    if docs.is_empty() {
        return Vec::new();
    }
    let query_weights = expand(gloss, query_tokens);
    let keep = |doc: &Doc| {
        if !opt.kinds.is_empty() && !opt.kinds.contains(&doc.hit.kind) {
            return false;
        }
        if !opt.files.is_empty()
            && (doc.hit.kind != KIND_PAGE || !opt.files.iter().any(|file| file == &doc.hit.file))
        {
            return false;
        }
        true
    };

    let mut postings: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    let mut total = 0;
    for (id, doc) in docs.iter().enumerate() {
        total += doc.length;
        for (term, count) in &doc.tf {
            postings.entry(term).or_default().push((id, *count));
        }
    }
    let n = docs.len() as f64;
    let avgdl = if total > 0 { total as f64 / n } else { 1.0 };

    let mut scores = vec![0.0; docs.len()];
    for (term, qw) in query_weights {
        let Some(ps) = postings.get(term.as_str()) else {
            continue;
        };
        let df = ps.len() as f64;
        let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
        for (id, tf) in ps {
            if !keep(&docs[*id]) {
                continue;
            }
            let norm = 1.0 - B + B * docs[*id].length as f64 / avgdl;
            scores[*id] += qw * idf * *tf as f64 * (K1 + 1.0) / (*tf as f64 + K1 * norm);
        }
    }

    let mut ids: Vec<usize> = (0..docs.len()).filter(|id| scores[*id] > 0.0).collect();
    for id in &ids {
        scores[*id] *= docs[*id].weight;
    }
    // Go sorts doc ids first, then stably by score: earlier documents win a tie.
    ids.sort_by(|a, b| {
        scores[*b]
            .partial_cmp(&scores[*a])
            .unwrap_or(Ordering::Equal)
    });
    ids.truncate(if opt.k == 0 { DEFAULT_K } else { opt.k });
    ids.into_iter()
        .map(|id| {
            let mut hit = docs[id].hit.clone();
            hit.score = (scores[id] * 1000.0).round() / 1000.0;
            hit
        })
        .collect()
}

fn term_freq(text: &str) -> (HashMap<String, usize>, usize) {
    let mut tf = HashMap::new();
    let mut length = 0;
    for token in tokens(text) {
        *tf.entry(token).or_insert(0) += 1;
        length += 1;
    }
    (tf, length)
}

// ------------------------------------------------------------ digest helpers

fn page_number(heading: &str) -> Option<usize> {
    let digits = heading.strip_prefix("p. ")?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn split_sections(md: &str) -> (String, Vec<Section>) {
    let mut sections = Vec::new();
    let mut current: Option<Section> = None;
    let mut pre: Vec<&str> = Vec::new();
    let mut body: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in md.split('\n') {
        if line.trim_start_matches([' ', '\t']).starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && line.starts_with("## ") {
            if let Some(mut section) = current.take() {
                section.body = body.join("\n").trim().to_owned();
                sections.push(section);
            }
            body.clear();
            current = Some(Section {
                heading: line[3..].trim().to_owned(),
                body: String::new(),
            });
            continue;
        }
        if current.is_some() {
            body.push(line);
        } else {
            pre.push(line);
        }
    }
    if let Some(mut section) = current {
        section.body = body.join("\n").trim().to_owned();
        sections.push(section);
    }
    (pre.join("\n").trim().to_owned(), sections)
}

fn first_title(text: &str) -> String {
    text.split('\n')
        .find_map(|line| line.strip_prefix("# "))
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn drop_title(text: &str) -> &str {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("# ") {
            return &text[offset + line.len()..];
        }
        offset += line.len();
    }
    text
}

fn page_title(body: &str) -> String {
    if let Some(title) = body
        .split('\n')
        .find_map(|line| line.strip_prefix("### "))
        .map(str::trim)
        && !title.is_empty()
    {
        return title.to_owned();
    }
    for line in body.split('\n') {
        let line = line.trim();
        if !line.is_empty() && !line.starts_with("> Figure:") {
            return if line.chars().count() > 120 {
                String::new()
            } else {
                line.to_owned()
            };
        }
    }
    String::new()
}

// ------------------------------------------------------------ tokenization

fn fold_char(c: char) -> Option<&'static str> {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => Some("a"),
        'ç' => Some("c"),
        'è' | 'é' | 'ê' | 'ë' => Some("e"),
        'ì' | 'í' | 'î' | 'ï' => Some("i"),
        'ñ' => Some("n"),
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' => Some("o"),
        'ù' | 'ú' | 'û' | 'ü' => Some("u"),
        'ý' | 'ÿ' => Some("y"),
        'œ' => Some("oe"),
        'æ' => Some("ae"),
        'ß' => Some("ss"),
        _ => None,
    }
}

fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        match fold_char(c) {
            Some(folded) => out.push_str(folded),
            None => out.push(c),
        }
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphabetic() || c.is_numeric()
}

/// Folded words, with the joined form of a `B+tree`-style compound next to its parts.
fn raw_words(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.to_lowercase().chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_word(chars[i]) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && is_word(chars[j]) {
            j += 1;
        }
        let word = fold(&chars[i..j].iter().collect::<String>());
        out.push(word.clone());
        if j + 1 < chars.len() && chars[j] == '+' && is_word(chars[j + 1]) {
            let mut k = j + 1;
            while k < chars.len() && is_word(chars[k]) {
                k += 1;
            }
            out.push(format!(
                "{}+{}",
                word,
                fold(&chars[j + 1..k].iter().collect::<String>())
            ));
        }
        i = j;
    }
    out
}

fn stopword(w: &str) -> bool {
    matches!(
        w,
        // French
        "le" | "la" | "les" | "un" | "une" | "des" | "de" | "du" | "et" | "ou" | "a" | "au"
            | "aux" | "en" | "dans" | "pour" | "par" | "sur" | "avec" | "est" | "sont"
            | "que" | "qui" | "quoi" | "ce" | "ces" | "se" | "sa" | "son" | "ses" | "ne"
            | "pas" | "il" | "ils" | "elle" | "elles" | "on" | "nous" | "vous" | "leur"
            | "leurs" | "si" | "mais" | "donc" | "comme" | "entre"
            // English
            | "the" | "of" | "and" | "or" | "in" | "to" | "an" | "is" | "are" | "be"
            | "been" | "was" | "were" | "for" | "with" | "by" | "that" | "this"
            | "these" | "those" | "it" | "its" | "as" | "at" | "from" | "what" | "which"
            | "who" | "how" | "why" | "when" | "where" | "do" | "does" | "did" | "not"
            | "no" | "can" | "will" | "would" | "should" | "than" | "then" | "there"
            | "their" | "they" | "we" | "you" | "he" | "she" | "into" | "about" | "over"
            | "under" | "so" | "but" | "if"
    )
}

/// Go's `Tokens`: folded, without stopwords or single letters, lightly stemmed.
fn tokens(s: &str) -> Vec<String> {
    raw_words(s)
        .into_iter()
        .filter(|w| {
            !stopword(w)
                && !(w.chars().count() == 1 && w.chars().next().is_some_and(char::is_alphabetic))
        })
        .map(|w| stem(&w))
        .collect()
}

fn is_letters(w: &str) -> bool {
    !w.is_empty() && w.chars().all(char::is_alphabetic)
}

fn stem(w: &str) -> String {
    let mut w = w.to_owned();
    if w.chars().count() < 4 || !is_letters(&w) {
        return w;
    }
    for _ in 0..4 {
        match strip_one(&w) {
            Some(next) => w = next,
            None => break,
        }
    }
    if w.ends_with('e') && w.chars().count() > 4 {
        w.pop();
    }
    w
}

fn strip_suffix_chars(w: &str, count: usize) -> String {
    let end = w.char_indices().rev().nth(count - 1).map_or(0, |(i, _)| i);
    w[..end].to_owned()
}

fn strip_one(w: &str) -> Option<String> {
    let n = w.chars().count();
    if w.ends_with("sses") {
        return Some(strip_suffix_chars(w, 2));
    }
    if let Some(rest) = w.strip_suffix("ies")
        && n >= 6
    {
        return Some(format!("{rest}y"));
    }
    if ["ches", "shes", "xes"].iter().any(|s| w.ends_with(s)) && n >= 5 {
        return Some(strip_suffix_chars(w, 2));
    }
    if w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") && n >= 4
    {
        return Some(strip_suffix_chars(w, 1));
    }
    for suffix in ["ement", "ment", "ation", "tion", "sion", "ing", "ed"] {
        if let Some(rest) = w.strip_suffix(suffix)
            && rest.chars().count() >= 4
        {
            let base = if suffix == "ing" || suffix == "ed" {
                undouble(rest)
            } else {
                rest.to_owned()
            };
            return Some(base);
        }
    }
    None
}

fn undouble(w: &str) -> String {
    let chars: Vec<char> = w.chars().collect();
    if chars.len() >= 4
        && chars[chars.len() - 1] == chars[chars.len() - 2]
        && !matches!(chars[chars.len() - 1], 'l' | 's' | 'z')
    {
        return chars[..chars.len() - 1].iter().collect();
    }
    w.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn course_with_digest(name: &str, md: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let digest = dir.path().join("study").join("digest");
        std::fs::create_dir_all(&digest).unwrap();
        std::fs::write(digest.join(name), md).unwrap();
        std::fs::write(
            dir.path().join("study").join("materials.json"),
            format!(
                r#"{{"rules":[{{"path":{},"role":"course","by":"ai"}}]}}"#,
                serde_json::to_string(name.strip_suffix(".md").unwrap()).unwrap()
            ),
        )
        .unwrap();
        dir
    }

    #[test]
    fn tokens_fold_stopwords_and_light_stem() {
        let got = tokens("Le B+tree des transactions committed");
        assert!(got.iter().any(|w| w == "b+tree"), "{got:?}");
        assert!(got.iter().any(|w| w == "transac"), "{got:?}");
        assert!(got.iter().any(|w| w == "commit"), "{got:?}");
        assert!(
            !got.iter().any(|w| w == "le" || w == "des" || w == "b"),
            "{got:?}"
        );
        assert_eq!(tokens("Évaluation"), tokens("evaluation"));
        assert_eq!(tokens("2pc"), vec!["2pc".to_owned()]);
    }

    #[test]
    fn bm25_prefers_the_page_with_the_title_and_more_terms() {
        let dir = course_with_digest(
            "Cours1.pdf.md",
            "## p. 1\n### Intro\nalpha beta\n\n## p. 2\n### Target\nalpha alpha target\n",
        );
        let hits = pages(dir.path(), "alpha target");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].page, 2);
        assert_eq!(hits[0].heading, "Target");
        assert!(hits[0].score > hits[1].score);
    }

    #[test]
    fn need_prompt_uses_go_page_blocks() {
        let dir = course_with_digest(
            "Cours1.pdf.md",
            "## p. 1\n### Two phase commit\nA two phase commit blocks while the coordinator is down.\n",
        );
        let prompt = need_prompt(dir.path(), "two phase commit");
        assert_eq!(
            prompt,
            concat!(
                "Course pages found for \"two phase commit\":\n\n",
                "### Cours1.pdf p. 1 (cite as `source:Cours1.pdf#page=1`)\n\n",
                "### Two phase commit\nA two phase commit blocks while the coordinator is down.\n\n",
                "Answer the learner now, with the same rules. NEED is no longer available."
            )
        );
    }

    #[test]
    fn need_prompt_caps_blocks_at_14000_bytes() {
        let mut md = String::new();
        for page in 1..=300 {
            md.push_str(&format!("## p. {page}\nalpha\n"));
        }
        let dir = course_with_digest("Cours1.pdf.md", &md);
        let prompt = need_prompt(dir.path(), "alpha");
        assert!(prompt.contains("source:Cours1.pdf#page=1"));
        assert!(!prompt.contains("source:Cours1.pdf#page=300"));
        let blocks = prompt
            .strip_prefix("Course pages found for \"alpha\":\n\n")
            .unwrap()
            .strip_suffix(
                "Answer the learner now, with the same rules. NEED is no longer available.",
            )
            .unwrap();
        assert!(blocks.len() <= NEED_BUDGET);
    }

    #[test]
    fn need_prompt_falls_back_without_pages() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            need_prompt(dir.path(), "two phase commit"),
            "No course page matches \"two phase commit\". Answer the learner now from what you have, and say what the course does not cover. NEED is no longer available."
        );
    }

    #[test]
    fn fenced_page_headings_are_not_indexed() {
        let dir = course_with_digest(
            "Cours1.pdf.md",
            "## p. 1\nalpha\n\n```md\n## p. 2\nalpha\n```\n",
        );
        let hits = pages(dir.path(), "alpha");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 1);
    }

    #[test]
    fn lesson_scan_reads_only_lesson_lang_files_in_direct_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let lesson = dir.path().join("study").join("lessons").join("0001-a");
        fs::create_dir_all(lesson.join("nested")).unwrap();
        fs::write(
            lesson.join("lesson.en.md"),
            "# Title\nPreamble alpha\n\n## Section beta\nBody beta\n",
        )
        .unwrap();
        fs::write(lesson.join("lesson.fr.md"), "# Titre\nPreamble alpha\n").unwrap();
        fs::write(lesson.join("lesson.en.extra.md"), "gamma\n").unwrap();
        fs::write(lesson.join("nested").join("lesson.de.md"), "delta\n").unwrap();

        let docs = collect_lesson_docs(dir.path());
        assert_eq!(docs.len(), 3);
        assert!(docs.iter().all(|doc| doc.hit.kind == KIND_LESSON));
        assert_eq!(docs[0].hit.lang, "en");
        assert_eq!(docs[0].hit.heading, "Title");
        assert!(!docs[0].tf.contains_key("title"));
        assert_eq!(docs[1].hit.heading, "Section beta");
        assert_eq!(docs[1].tf.get("beta"), Some(&4));
        assert_eq!(docs[2].hit.lang, "fr");
        assert_eq!(docs[2].hit.heading, "Titre");
        assert!(docs.iter().all(|doc| doc.hit.lesson == "0001-a"));
    }

    #[test]
    fn glossary_expansion_adds_the_other_language_at_half_weight() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("study")).unwrap();
        fs::write(
            dir.path().join("study").join("glossary.json"),
            r#"{"terms":[{"term":{"fr":"validation à deux phases (2PC)","en":"two-phase commit"}},{"term":"plain string"}]}"#,
        )
        .unwrap();
        let gloss = load_glossary(dir.path());
        assert_eq!(gloss.len(), 1);

        let weights = expand(&gloss, &tokens("validation à deux phases"));
        assert_eq!(
            weights
                .iter()
                .find(|(term, _)| term == "commit")
                .map(|(_, w)| *w),
            Some(0.5)
        );
        assert_eq!(
            weights
                .iter()
                .find(|(term, _)| term == "valid")
                .map(|(_, w)| *w),
            Some(1.0)
        );
        // The acronym was dropped from the match side, so "2pc" alone does not expand.
        assert!(
            !expand(&gloss, &tokens("2pc"))
                .iter()
                .any(|(term, _)| term == "commit")
        );
    }

    #[test]
    fn k_kinds_and_files_narrow_the_cli_results() {
        let dir = course_with_digest("Cours1.pdf.md", "## p. 1\nalpha target\n");
        let lesson = dir.path().join("study").join("lessons").join("0001-a");
        fs::create_dir_all(&lesson).unwrap();
        fs::write(
            lesson.join("lesson.en.md"),
            "## alpha section\nalpha alpha\n",
        )
        .unwrap();

        let all = search(dir.path(), "alpha", &Options::default());
        assert!(all.iter().any(|hit| hit.kind == KIND_PAGE));
        assert!(all.iter().any(|hit| hit.kind == KIND_LESSON));

        let one = search(
            dir.path(),
            "alpha",
            &Options {
                k: 1,
                kinds: vec![KIND_LESSON],
                files: Vec::new(),
            },
        );
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].kind, KIND_LESSON);

        let pages_only = search(
            dir.path(),
            "alpha",
            &Options {
                kinds: vec![KIND_PAGE],
                files: vec!["Cours1.pdf".to_owned()],
                ..Options::default()
            },
        );
        assert_eq!(pages_only.len(), 1);
        assert_eq!(pages_only[0].kind, KIND_PAGE);
        assert!(
            search(
                dir.path(),
                "alpha",
                &Options {
                    kinds: vec![KIND_PAGE],
                    files: vec!["other.pdf".to_owned()],
                    ..Options::default()
                },
            )
            .is_empty()
        );
    }

    #[test]
    fn need_pages_stays_page_only_without_glossary_expansion() {
        let dir = course_with_digest("Cours1.pdf.md", "## p. 1\nalpha\n\n## p. 2\nomega\n");
        let lesson = dir.path().join("study").join("lessons").join("0001-a");
        fs::create_dir_all(&lesson).unwrap();
        fs::write(lesson.join("lesson.en.md"), "## alpha\nalpha alpha alpha\n").unwrap();
        fs::write(
            dir.path().join("study").join("glossary.json"),
            r#"{"terms":[{"term":{"fr":"alpha","en":"omega"}}]}"#,
        )
        .unwrap();

        let hits = pages(dir.path(), "alpha");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, KIND_PAGE);
        assert_eq!(hits[0].page, 1);
        let plain = rank(
            &collect_docs(dir.path()),
            &tokens("alpha"),
            &[],
            &Options {
                k: NEED_K,
                kinds: vec![KIND_PAGE],
                files: Vec::new(),
            },
        );
        assert_eq!(hits[0].score, plain[0].score);
        assert!(
            search(dir.path(), "alpha", &Options::default())
                .iter()
                .any(|hit| hit.kind == KIND_LESSON)
        );
    }
}
