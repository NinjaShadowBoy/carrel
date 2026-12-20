//! Shared course-material discovery, role resolution and glob filtering.
//! Ports the pure core of Go's `internal/materials/materials.go`.

use crate::fsutil::{self, FsError};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub const ROLES: &[&str] = &["course", "exercise", "notes", "work", "ignore"];

pub const SKIP_DIRS: &[&str] = &[
    "study",
    ".git",
    "node_modules",
    "target",
    "_build",
    "deps",
    ".venv",
    ".pvenv",
    "venv",
    "__pycache__",
    ".idea",
    ".vscode",
    ".mvn",
    ".gradle",
    ".next",
    ".cache",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Seen {
    #[serde(deserialize_with = "fsutil::null_default")]
    pub size: i64,
    #[serde(alias = "first", deserialize_with = "fsutil::null_default")]
    pub first_seen: String,
    #[serde(deserialize_with = "fsutil::null_default")]
    pub planned: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Rule {
    #[serde(deserialize_with = "fsutil::null_default")]
    pub path: String,
    #[serde(deserialize_with = "fsutil::null_default")]
    pub role: String,
    #[serde(deserialize_with = "fsutil::null_default")]
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct MaterialsState {
    #[serde(deserialize_with = "fsutil::null_default")]
    pub version: i64,
    #[serde(deserialize_with = "fsutil::null_default")]
    pub rules: Vec<Rule>,
    #[serde(deserialize_with = "fsutil::null_default")]
    pub files: BTreeMap<String, Seen>,
    #[serde(deserialize_with = "fsutil::null_default")]
    pub scanned: String,
}

pub fn valid_role(role: &str) -> bool {
    ROLES.contains(&role)
}

pub fn is_truth(role: &str) -> bool {
    matches!(role, "course" | "exercise")
}

pub fn is_digestable_role(role: &str) -> bool {
    matches!(role, "course" | "exercise" | "notes")
}

pub fn skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.contains(&lower.as_str())
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct MaterialItem {
    pub path: String,
    pub size: i64,
    pub role: String,
    pub by: String,
    pub why: Option<String>,
    pub rule: Option<String>,
    pub first_seen: String,
    pub planned: bool,
}

impl MaterialsState {
    pub fn items(&self) -> Vec<MaterialItem> {
        self.files
            .iter()
            .map(|(rel, seen)| {
                let (role, by, why, rule) = resolve(&self.rules, rel);
                MaterialItem {
                    path: rel.clone(),
                    size: seen.size,
                    role: role.to_owned(),
                    by: by.to_owned(),
                    why: why.map(str::to_owned),
                    rule: rule.map(str::to_owned),
                    first_seen: seen.first_seen.clone(),
                    planned: seen.planned,
                }
            })
            .collect()
    }

    pub fn covers(&self, path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        if path.ends_with('/') {
            return self.files.keys().any(|rel| rel.starts_with(path));
        }
        self.files.contains_key(path)
    }
}

pub fn unplanned(items: &[MaterialItem]) -> Vec<String> {
    items
        .iter()
        .filter(|it| is_truth(&it.role) && !it.planned)
        .map(|it| it.path.clone())
        .collect()
}

fn item_ext(rel: &str) -> String {
    let base = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
    if base.ends_with(".synctex.gz") {
        ".synctex.gz".to_owned()
    } else if let Some((_, ext)) = base.rsplit_once('.') {
        format!(".{ext}")
    } else {
        String::new()
    }
}

/// Fold folders with more than `limit` items sharing a role into `dir/ (N files: .c ×5, .h ×2)`.
pub fn compact(items: &[MaterialItem], limit: usize) -> Vec<String> {
    let mut by_dir: BTreeMap<String, Vec<&MaterialItem>> = BTreeMap::new();
    for it in items {
        let dir = match it.path.rsplit_once('/') {
            Some((d, _)) => d.to_owned(),
            None => ".".to_owned(),
        };
        by_dir.entry(dir).or_default().push(it);
    }
    let mut out = Vec::new();
    for (dir, its) in by_dir {
        if its.len() <= limit || dir == "." {
            for it in its {
                out.push(it.path.clone());
            }
            continue;
        }
        let mut exts: BTreeMap<String, usize> = BTreeMap::new();
        for it in &its {
            let e = item_ext(&it.path);
            let label = if e.is_empty() {
                "(no ext)".to_owned()
            } else {
                e
            };
            *exts.entry(label).or_default() += 1;
        }
        let parts: Vec<String> = exts.into_iter().map(|(e, n)| format!("{e} ×{n}")).collect();
        out.push(format!(
            "{dir}/ ({} files: {})",
            its.len(),
            parts.join(", ")
        ));
    }
    out
}

pub fn prompt_listing(items: &[MaterialItem]) -> String {
    if items.is_empty() {
        return "No course files.".to_owned();
    }
    let mut out = String::new();
    let roles = [
        (
            "course",
            "course: lecture material from the teacher. The source of truth: teach from it and cite it.",
        ),
        (
            "exercise",
            "exercise: official subjects, starter code, corrections, past exams. Truth for what is practised and examined; cite it.",
        ),
        (
            "notes",
            "notes: the learner's own notes. They may show what the teacher stressed orally. Never use them against a course file; present a point found only there as \"from your notes\".",
        ),
        (
            "work",
            "work: the learner's own answers, code and reports. Never a source. Read it only to see what the learner can do or gets wrong.",
        ),
    ];
    for (role, desc) in roles {
        let its: Vec<MaterialItem> = items.iter().filter(|it| it.role == role).cloned().collect();
        if its.is_empty() {
            continue;
        }
        out.push_str(&format!("- {desc}\n"));
        let mut lines = compact(&its, 8);
        if lines.len() > 60 {
            let rem = lines.len() - 60;
            lines.truncate(60);
            lines.push(format!("... and {rem} more"));
        }
        for line in lines {
            out.push_str(&format!("  - `{line}`\n"));
        }
    }
    out.push_str("- ignore: generated files, logs, binaries, drafts. Never read them; they are not listed.\n");
    out
}

pub fn update_state<F>(course: &Path, mutate: F) -> Result<(), FsError>
where
    F: FnOnce(&mut MaterialsState) -> Result<(), FsError>,
{
    let path = fsutil::safe_join(course, "study/materials.json")?;
    fsutil::with_path_lock(&path, || {
        let mut state: MaterialsState = fsutil::read_json(&path)?.unwrap_or_default();
        mutate(&mut state)?;
        state.version = 1;
        state.rules.sort_by(|a, b| a.path.cmp(&b.path));
        fsutil::write_json_atomic(&path, &state)
    })
}

/// Record AI classification rules in `study/materials.json`, replacing earlier AI
/// rules on the same paths while leaving learner rules intact. Returns skipped paths.
pub fn apply_ai(course: &Path, rules: &[Rule]) -> Result<Vec<String>, FsError> {
    let mut skipped = Vec::new();
    update_state(course, |state| {
        let now = crate::timeutil::now_iso();
        for rule in rules {
            let norm = rule.path.trim().replace('\\', "/");
            let path = norm.strip_prefix("./").unwrap_or(&norm).to_owned();
            if !valid_role(&rule.role) || !state.covers(&path) {
                skipped.push(path);
                continue;
            }
            state
                .rules
                .retain(|existing| !(existing.path == path && existing.by == "ai"));
            state.rules.push(Rule {
                path,
                role: rule.role.clone(),
                by: "ai".to_owned(),
                why: rule.why.clone(),
                at: Some(now.clone()),
            });
        }
        Ok(())
    })?;
    Ok(skipped)
}

/// Mark matching files (or all truth files when `paths` is empty) as planned.
pub fn mark_planned(course: &Path, paths: Option<&[String]>) -> Result<(), FsError> {
    update_state(course, |state| {
        let keys: Vec<String> = state.files.keys().cloned().collect();
        for rel in keys {
            let (role, _, _, _) = resolve(&state.rules, &rel);
            let matched = match paths {
                None => is_truth(role),
                Some(only) => only.iter().any(|p| p == &rel),
            };
            if matched && let Some(seen) = state.files.get_mut(&rel) {
                seen.planned = true;
            }
        }
        Ok(())
    })
}

pub fn load(course: &Path) -> Result<MaterialsState, FsError> {
    Ok(fsutil::read_json(&course.join("study").join("materials.json"))?.unwrap_or_default())
}

pub fn match_rule<'a>(rules: &'a [Rule], rel: &str) -> Option<&'a Rule> {
    let mut best: Option<(i32, &'a Rule)> = None;
    for rule in rules {
        let score = if rule.path == rel {
            100_000
        } else if rule.path.ends_with('/') && rel.starts_with(&rule.path) {
            rule.path.len() as i32 * 10
        } else {
            continue;
        } + match rule.by.as_str() {
            "learner" => 3,
            "ai" => 2,
            _ => 1,
        };
        if best.is_none_or(|(current, _)| score > current) {
            best = Some((score, rule));
        }
    }
    best.map(|(_, rule)| rule)
}

pub fn resolve<'a>(
    rules: &'a [Rule],
    rel: &str,
) -> (&'a str, &'a str, Option<&'a str>, Option<&'a str>) {
    if let Some(rule) = match_rule(rules, rel) {
        return (
            &rule.role,
            &rule.by,
            rule.why.as_deref().filter(|s| !s.is_empty()),
            Some(rule.path.as_str()),
        );
    }
    (guess_role(rel), "auto", None, None)
}

/// Token-boundary word match mirroring Go's `(^|[/_. -])(word)([/_. -]|\d|$)`.
fn has_word(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() || needle.len() > bytes.len() {
        return false;
    }
    let boundary = |b: u8| matches!(b, b'/' | b'_' | b'.' | b' ' | b'-');
    for (start, _) in text.match_indices(word) {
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

/// Filename heuristic matching Go's `materials.Guess`.
pub fn guess_role(rel: &str) -> &'static str {
    const IGNORE_EXT: &[&str] = &[
        "aux",
        "log",
        "out",
        "toc",
        "synctex.gz",
        "fls",
        "fdb_latexmk",
        "bbl",
        "blg",
        "o",
        "so",
        "a",
        "obj",
        "class",
        "pyc",
        "lock",
        "exe",
        "dll",
        "bin",
        "iml",
        "tmp",
        "bak",
        "swp",
        "beam",
        "map",
        "gz",
        "zip",
        "tar",
        "tgz",
        "7z",
        "rar",
        "blend",
        "jar",
        "war",
        "dat",
        "db",
        "sqlite",
        "csv",
    ];
    const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp", "bmp", "heic"];
    const DOC_EXT: &[&str] = &[
        "pdf", "pptx", "ppt", "odp", "key", "docx", "doc", "odt", "epub", "djvu",
    ];
    const TEXT_EXT: &[&str] = &["md", "txt", "rtf", "org", "adoc", "rst", "html", "htm"];
    const CODE_EXT: &[&str] = &[
        "c", "h", "cc", "cpp", "hpp", "java", "kt", "py", "ipynb", "ex", "exs", "erl", "js", "ts",
        "go", "rs", "ml", "hs", "scala", "sql", "pl", "sh", "rb", "php", "cs", "m", "r", "jl",
        "asm", "s", "v", "vhd", "ps1", "bat", "cmd", "tex", "bib", "xml", "json", "yml", "yaml",
        "toml", "gradle", "mk", "cmake",
    ];
    const IGNORE_DIR: &[&str] = &[
        "test-output",
        "reports",
        "results",
        "result",
        "coverage",
        "logs",
        "log",
        "bin",
        "obj",
        "out",
        "build",
        "dist",
        "$out",
    ];
    const IGNORE_NAME: &[&str] = &[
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
    ];
    const NOTES: &[&str] = &[
        "notes",
        "note",
        "perso",
        "personal",
        "resume",
        "résumé",
        "summary",
        "fiche",
        "revision",
        "révision",
        "cr",
        "compte-rendu",
        "compte_rendu",
    ];
    const WORK: &[&str] = &[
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
    ];
    const EXERCISE: &[&str] = &[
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
    ];
    const COURSE: &[&str] = &[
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
    ];

    let low = rel.to_lowercase();
    let (dir, base) = low.rsplit_once('/').unwrap_or(("", low.as_str()));
    let ext = if base.ends_with(".synctex.gz") {
        "synctex.gz"
    } else {
        base.rsplit_once('.').map_or("", |(_, ext)| ext)
    };
    let stem = if ext.is_empty() {
        base
    } else {
        base.strip_suffix(ext)
            .and_then(|s| s.strip_suffix('.'))
            .unwrap_or(base)
    };

    if IGNORE_EXT.contains(&ext) || IMAGE_EXT.contains(&ext) {
        return "ignore";
    }
    if IGNORE_DIR.iter().any(|w| {
        dir.split('/')
            .any(|seg| seg == *w || seg.starts_with("jacoco"))
    }) {
        return "ignore";
    }
    if IGNORE_NAME
        .iter()
        .any(|w| has_word(dir, w) || has_word(stem, w))
    {
        return "ignore";
    }
    if ext.is_empty()
        && !base.starts_with("readme")
        && !base.starts_with("makefile")
        && !base.starts_with("license")
    {
        return "ignore";
    }

    let doc = DOC_EXT.contains(&ext);
    let text = TEXT_EXT.contains(&ext);
    if (doc || text) && NOTES.iter().any(|w| has_word(stem, w)) {
        return "notes";
    }
    if (doc || text) && NOTES.iter().any(|w| has_word(dir, w)) {
        return "notes";
    }
    if (doc || text) && WORK.iter().any(|w| has_word(stem, w) || has_word(dir, w)) {
        return "work";
    }
    if (doc || text) && EXERCISE.iter().any(|w| has_word(stem, w)) {
        return "exercise";
    }
    if base.starts_with("readme") || base.starts_with("makefile") {
        return "exercise";
    }
    if doc && COURSE.iter().any(|w| has_word(stem, w)) {
        return "course";
    }
    if doc && EXERCISE.iter().any(|w| has_word(dir, w)) {
        return "exercise";
    }
    if doc {
        return "course";
    }
    if CODE_EXT.contains(&ext) {
        return "work";
    }
    if text && EXERCISE.iter().any(|w| has_word(dir, w)) {
        return "work";
    }
    if text {
        return "notes";
    }
    "ignore"
}

pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut prev = vec![false; t.len() + 1];
    prev[0] = true;
    for pc in &p {
        let mut next = vec![false; t.len() + 1];
        if *pc == '*' {
            next[0] = prev[0];
            for i in 1..=t.len() {
                next[i] = prev[i] || next[i - 1];
            }
        } else {
            for i in 1..=t.len() {
                next[i] = prev[i - 1] && (*pc == '?' || *pc == t[i - 1]);
            }
        }
        prev = next;
    }
    prev[t.len()]
}

pub fn matches_globs(rel: &str, globs: &[String]) -> Result<bool, FsError> {
    if globs.is_empty() {
        return Ok(true);
    }
    for glob in globs {
        fsutil::check_rel(glob)?;
        let g = glob.trim().replace('\\', "/");
        if g.is_empty() {
            continue;
        }
        if let Some(prefix) = g.strip_suffix("**")
            && rel.starts_with(prefix)
        {
            return Ok(true);
        }
        if wildcard_match(&g, rel) {
            return Ok(true);
        }
        if !g.contains('/')
            && rel
                .rsplit('/')
                .next()
                .is_some_and(|base| wildcard_match(&g, base))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_ai_and_mark_planned_preserve_learner_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let course = tmp.path().join("C");
        std::fs::create_dir_all(course.join("study")).unwrap();
        let mut initial = MaterialsState {
            version: 1,
            rules: vec![Rule {
                path: "slides.pdf".to_owned(),
                role: "notes".to_owned(),
                by: "learner".to_owned(),
                why: None,
                at: None,
            }],
            ..MaterialsState::default()
        };
        initial.files.insert(
            "slides.pdf".to_owned(),
            Seen {
                size: 100,
                first_seen: "2026-01-01T00:00:00Z".to_owned(),
                planned: false,
            },
        );
        initial.files.insert(
            "tp/lab1.pdf".to_owned(),
            Seen {
                size: 200,
                first_seen: "2026-01-01T00:00:00Z".to_owned(),
                planned: false,
            },
        );
        fsutil::write_json_atomic(&course.join("study/materials.json"), &initial).unwrap();

        let skipped = apply_ai(
            &course,
            &[
                Rule {
                    path: "./tp/".to_owned(),
                    role: "exercise".to_owned(),
                    by: String::new(),
                    why: Some("lab folder".to_owned()),
                    at: None,
                },
                Rule {
                    path: "missing.pdf".to_owned(),
                    role: "course".to_owned(),
                    by: String::new(),
                    why: None,
                    at: None,
                },
            ],
        )
        .unwrap();
        assert_eq!(skipped, vec!["missing.pdf".to_owned()]);

        mark_planned(&course, None).unwrap();
        let updated = load(&course).unwrap();
        assert_eq!(resolve(&updated.rules, "slides.pdf").0, "notes");
        assert_eq!(resolve(&updated.rules, "tp/lab1.pdf").0, "exercise");
        assert!(updated.files["tp/lab1.pdf"].planned);
        assert!(!updated.files["slides.pdf"].planned);
    }

    #[test]
    fn load_accepts_go_era_null_rules_and_files() {
        let tmp = tempfile::tempdir().unwrap();
        let study = tmp.path().join("study");
        std::fs::create_dir_all(&study).unwrap();
        std::fs::write(
            study.join("materials.json"),
            r#"{"version":1,"rules":null,"files":null,"scanned":null}"#,
        )
        .unwrap();
        let state = load(tmp.path()).unwrap();
        assert_eq!(state.version, 1);
        assert!(state.rules.is_empty());
        assert!(state.files.is_empty());
        assert!(state.scanned.is_empty());
    }
}
