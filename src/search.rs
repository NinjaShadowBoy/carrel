//! Page-only BM25 retrieval over a course's digests, mirroring Go's
//! `internal/search`. Used by the NEED retry of `thread.answer`.
//!
//! This module is nested in `library.rs` so test crates that include that file
//! get it too: it depends only on `std`, `serde_json` and `fsutil`. The index is
//! built fresh per call and never written to disk.

use crate::fsutil;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const K: usize = 8;
const K1: f64 = 1.2;
const B: f64 = 0.75;
const NEED_BUDGET: usize = 14_000;

/// One ranked digest page. `text` is the section body, without its `## p. N`.
#[derive(Clone, Debug)]
pub struct Hit {
    pub file: String,
    pub page: usize,
    #[allow(dead_code)] // part of Go's Hit shape; need_prompt uses file/page/text only
    pub heading: String,
    pub text: String,
    pub score: f64,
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

/// Best page hits for `query`, ranked with the same BM25 parameters as Go.
pub fn pages(course_dir: &Path, query: &str) -> Vec<Hit> {
    let query_tokens = tokens(query);
    if query_tokens.is_empty() {
        return Vec::new();
    }
    let docs = collect_docs(course_dir);
    rank(&docs, &query_tokens)
}

/// Go's `needPrompt`: page blocks first, the no-pages fallback otherwise.
pub fn need_prompt(course_dir: &Path, query: &str) -> String {
    let mut blocks = String::new();
    let mut used = 0;
    for hit in pages(course_dir, query) {
        let block = format!(
            "### {} p. {} (cite as `source:{}#page={}`)\n\n{}\n\n",
            hit.file,
            hit.page,
            hit.file,
            hit.page,
            hit.text.trim()
        );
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

/// Go's zero-hit prompt, also used when a course directory cannot be resolved.
pub fn no_pages_prompt(topic: &str) -> String {
    format!(
        "No course page matches {topic:?}. Answer the learner now from what you have, and say what the course does not cover. NEED is no longer available."
    )
}

// ------------------------------------------------------------ sources

fn collect_docs(course_dir: &Path) -> Vec<Doc> {
    let digest_dir = course_dir.join("study").join("digest");
    let mut files = Vec::new();
    walk(&digest_dir, &digest_dir, "", &mut files);
    files.sort();

    let rules = load_rules(course_dir);
    let mut docs = Vec::new();
    for (abs, rel) in files {
        let Some(pdf) = rel.strip_suffix(".md") else {
            continue;
        };
        let Some(weight) = role_weight(&rules, pdf) else {
            continue;
        };
        let Ok(md) = fs::read_to_string(&abs) else {
            continue;
        };
        for section in split_sections(&md) {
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
                    file: pdf.to_owned(),
                    page,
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
    docs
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

fn load_rules(course_dir: &Path) -> Vec<(String, String, String)> {
    let Ok(bytes) = fs::read(course_dir.join("study").join("materials.json")) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    doc.get("rules")
        .and_then(Value::as_array)
        .map(|rules| {
            rules
                .iter()
                .filter_map(|rule| {
                    Some((
                        rule.get("path")?.as_str()?.to_owned(),
                        rule.get("role")?.as_str()?.to_owned(),
                        rule.get("by")?.as_str()?.to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Go's `materials.Resolve` rule precedence, then a local guess from the
/// file name for digests without a rule.
fn role_weight(rules: &[(String, String, String)], rel: &str) -> Option<f64> {
    let role = resolve_role(rules, rel);
    match role.as_str() {
        "course" | "exercise" => Some(1.0),
        "notes" => Some(0.6),
        _ => None,
    }
}

fn resolve_role(rules: &[(String, String, String)], rel: &str) -> String {
    let mut best: Option<(i32, &str)> = None;
    for (path, role, by) in rules {
        let score = if path == rel {
            100_000
        } else if path.ends_with('/') && rel.starts_with(path.as_str()) {
            (path.len() * 10) as i32
        } else {
            continue;
        } + match by.as_str() {
            "learner" => 3,
            "ai" => 2,
            _ => 1,
        };
        if best.is_none_or(|(current, _)| score > current) {
            best = Some((score, role));
        }
    }
    if let Some((_, role)) = best {
        return role.to_owned();
    }
    guess_role(rel)
}

fn guess_role(rel: &str) -> String {
    let lower = rel.to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    let ext = base.rsplit_once('.').map_or("", |(_, ext)| ext);
    let stem = base.strip_suffix(&format!(".{ext}")).unwrap_or(base);
    let dir = lower.rsplit_once('/').map_or("", |(dir, _)| dir);

    if matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "heic"
    ) {
        return "ignore".into();
    }
    for folder in [
        "test-output",
        "reports",
        "results",
        "result",
        "coverage",
        "jacoco",
        "logs",
        "log",
        "bin",
        "obj",
        "out",
        "build",
        "dist",
        "$out",
    ] {
        if has_word(dir, folder) {
            return "ignore".into();
        }
    }
    for word in [
        "draft",
        "drafts",
        "brouillon",
        "brouillons",
        "scratch",
        "tmp",
        "temp",
        "old",
        "copy",
        "copie",
        "backup",
        "bak",
    ] {
        if has_word(dir, word) || has_word(stem, word) {
            return "ignore".into();
        }
    }
    if has_word(stem, "notes")
        || has_word(stem, "note")
        || has_word(stem, "perso")
        || has_word(stem, "personal")
        || has_word(stem, "resume")
        || has_word(stem, "résumé")
        || has_word(stem, "summary")
        || has_word(stem, "fiche")
        || has_word(stem, "revision")
        || has_word(stem, "révision")
        || has_word(dir, "notes")
    {
        return "notes".into();
    }
    for word in [
        "report",
        "rapport",
        "rendu",
        "figures",
        "figure",
        "my",
        "mon",
        "ma",
        "answers",
        "answer",
        "reponses",
        "reponse",
        "réponses",
        "réponse",
    ] {
        if has_word(stem, word) || has_word(dir, word) {
            return "work".into();
        }
    }
    for word in [
        "td",
        "tp",
        "lab",
        "labs",
        "exo",
        "exos",
        "exercice",
        "exercices",
        "exercise",
        "exercises",
        "sujet",
        "sujets",
        "subject",
        "enonce",
        "énoncé",
        "annales",
        "annale",
        "exam",
        "examen",
        "partiel",
        "ds",
        "devoir",
        "homework",
        "hw",
        "assignment",
        "assignments",
        "projet",
        "project",
        "correction",
        "corrections",
        "corrige",
        "corrigé",
        "solution",
        "solutions",
        "quiz",
    ] {
        if has_word(stem, word) {
            return "exercise".into();
        }
    }
    for word in [
        "cours",
        "course",
        "courses",
        "lecture",
        "lectures",
        "slide",
        "slides",
        "transparent",
        "transparents",
        "chap",
        "chapitre",
        "chapter",
        "poly",
        "polycopie",
        "polycopié",
        "handout",
        "handouts",
        "amphi",
        "cm",
        "lesson",
        "module",
    ] {
        if has_word(stem, word) {
            return "course".into();
        }
    }
    if has_word(dir, "td")
        || has_word(dir, "tp")
        || has_word(dir, "lab")
        || has_word(dir, "exo")
        || has_word(dir, "exam")
    {
        return "exercise".into();
    }
    match ext {
        "pdf" | "doc" | "docx" | "ppt" | "pptx" | "odt" | "odp" => "course".into(),
        "md" | "txt" | "text" => "notes".into(),
        _ => "ignore".into(),
    }
}

/// Go's `(^|[/_. -])(word)([/_. -]|\d|$)` name test, without a regex.
fn has_word(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() || needle.len() > bytes.len() {
        return false;
    }
    let boundary = |b: u8| matches!(b, b'/' | b'_' | b'.' | b' ' | b'-');
    for start in 0..=bytes.len() - needle.len() {
        if &bytes[start..start + needle.len()] != needle {
            continue;
        }
        if start != 0 && !boundary(bytes[start - 1]) {
            continue;
        }
        let after = start + needle.len();
        if after == bytes.len() || boundary(bytes[after]) || bytes[after].is_ascii_digit() {
            return true;
        }
    }
    false
}

// ------------------------------------------------------------ BM25

fn rank(docs: &[Doc], query_tokens: &[String]) -> Vec<Hit> {
    if docs.is_empty() {
        return Vec::new();
    }
    let mut query_weights: Vec<(String, f64)> = Vec::new();
    for token in query_tokens {
        if !query_weights.iter().any(|(term, _)| term == token) {
            query_weights.push((token.clone(), 1.0));
        }
    }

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
    ids.truncate(K);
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

fn split_sections(md: &str) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut current: Option<Section> = None;
    let mut body: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in md.split('\n') {
        if line
            .trim_start_matches(|c| c == ' ' || c == '\t')
            .starts_with("```")
        {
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
        }
    }
    if let Some(mut section) = current {
        section.body = body.join("\n").trim().to_owned();
        sections.push(section);
    }
    sections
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
}
