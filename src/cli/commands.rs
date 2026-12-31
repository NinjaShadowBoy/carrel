//! Offline CLI subcommands: validate, recompute, pending, grade, merge, search, pages, tools.

use super::{SandboxAction, ToolsAction};
use carrel_rs::{config, digest, exam, fsutil, library, model, pdf, sandbox, search, visual};
use std::path::Path;

/// Go's `courseDirArg` plus `Validate`: prints findings and returns the exit flag.
pub(super) fn validate_command(input: &Path) -> i32 {
    let mut course = match std::path::absolute(input) {
        Ok(path) => path,
        Err(error) => {
            println!("{error}");
            return 1;
        }
    };
    if course.file_name().is_some_and(|name| name == "study") && course.join("course.json").exists()
    {
        course.pop();
    }
    if !course.join("study").join("course.json").exists() {
        println!(
            "{} is not a course folder (no study/course.json)",
            course.display()
        );
        return 1;
    }
    let report = library::validate::validate_course(&course);
    for warning in &report.warnings {
        println!("warning: {warning}");
    }
    for error in &report.errors {
        println!("{error}");
    }
    if report.errors.is_empty() {
        println!("OK");
        0
    } else {
        1
    }
}

pub(super) fn open_exam_store(course: &Path) -> Result<exam::Store, String> {
    let dir = search::course_dir(course)?;
    let meta: model::Course = fsutil::read_json(&dir.join("study").join("course.json"))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "course.json not found".to_owned())?;
    Ok(exam::Store::new(
        dir.join("study").join("exam"),
        meta.id,
        meta.primary_language,
    ))
}

/// Go's `recompute`: rebuild progress.json from every non-in-progress attempt.
pub(super) fn recompute_course(course: &Path) -> Result<usize, String> {
    let store = open_exam_store(course)?;
    let progress = store.recompute().map_err(|error| error.to_string())?;
    Ok(progress["concepts"]
        .as_object()
        .map_or(0, |concepts| concepts.len()))
}

/// Go's exact success line, kept separate so the CLI test can assert it.
pub(super) fn recompute_output(course: &Path) -> Result<String, String> {
    Ok(format!(
        "{} concepts with history",
        recompute_course(course)?
    ))
}

/// `carrel-rs recompute`: count rebuilt concepts or print the error, with Go's exit flag.
pub(super) fn recompute_command(course: &Path) -> i32 {
    match recompute_output(course) {
        Ok(line) => {
            println!("{line}");
            0
        }
        Err(message) => {
            println!("{message}");
            1
        }
    }
}

/// Go's `pending`: build the exam store the same way `recompute` does and
/// serialize its pending attempts as indented JSON with a trailing newline.
pub(super) fn pending_course(course: &Path) -> Result<String, String> {
    let store = open_exam_store(course)?;
    let pending = store.pending().map_err(|error| error.to_string())?;
    let json = serde_json::to_string_pretty(&pending).map_err(|error| error.to_string())?;
    Ok(format!("{json}\n"))
}

/// Test-facing name matching the other CLI output helpers.
pub(super) fn pending_output(course: &Path) -> Result<String, String> {
    pending_course(course)
}

/// `carrel-rs pending`: print Go's JSON, or the error on stdout with exit 1.
pub(super) fn pending_command(course: &Path) -> i32 {
    match pending_output(course) {
        Ok(text) => {
            print!("{text}");
            0
        }
        Err(message) => {
            println!("{message}");
            1
        }
    }
}

/// Go's `carrel grade`: apply a manual grade file and return the success text
/// plus whether any items were skipped (Go exits 1 in that case).
pub(super) fn grade_result(
    course: &Path,
    attempt: &str,
    file: &Path,
) -> Result<(String, bool), String> {
    use exam::grade::{GradeOutput, apply_grades};

    // Go's fsutil.ReadJSON: a missing file is an empty grade output, not an error.
    let output: GradeOutput = match std::fs::read(file) {
        Ok(bytes) => {
            let bytes = fsutil::strip_bom(&bytes);
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            serde_json::from_slice(bytes).map_err(|error| format!("{name}: {error}"))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => GradeOutput::default(),
        Err(error) => return Err(error.to_string()),
    };
    let store = open_exam_store(course)?;
    let result = apply_grades(&store, attempt, &output).map_err(|error| error.to_string())?;
    let score = result.attempt.score.unwrap_or_default();
    let mut line = format!(
        "{}: {}, {:.2}/20, pending {}",
        result.attempt.id, result.attempt.status, score.on20, score.pending_items
    );
    if !result.missing.is_empty() {
        let missing = result
            .missing
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        line.push_str(&format!("\nnot graded: [{missing}]"));
    }
    Ok((line, !result.missing.is_empty()))
}

pub(super) fn grade_command(course: &Path, attempt: &str, file: &Path) -> i32 {
    match grade_result(course, attempt, file) {
        Ok((line, skipped)) => {
            println!("{line}");
            i32::from(skipped)
        }
        Err(message) => {
            println!("{message}");
            1
        }
    }
}

pub(super) fn merge_output(course: &Path, kind: &str, input: &[u8]) -> Result<String, String> {
    let course = search::course_dir(course)?;
    let count = match kind {
        "glossary" => library::merge::add_glossary_terms(&course, input),
        "bank" => library::merge::add_bank_concepts(&course, input),
        _ => unreachable!("merge kind is fixed by the CLI"),
    }
    .map_err(|error| error.to_string())?;
    Ok(format!("merged {count} {kind} item(s)"))
}

pub(super) fn merge_command(course: &Path, kind: &str, file: &str) -> i32 {
    use std::io::Read;

    let bytes = if file == "-" {
        let mut bytes = Vec::new();
        if let Err(error) = std::io::stdin().read_to_end(&mut bytes) {
            println!("{error}");
            return 1;
        }
        bytes
    } else {
        match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) => {
                println!("{error}");
                return 1;
            }
        }
    };
    match merge_output(course, kind, &bytes) {
        Ok(line) => {
            println!("{line}");
            0
        }
        Err(message) => {
            println!("{message}");
            1
        }
    }
}

/// `carrel-rs search`: resolve and guard the course, then print Go's hit lines.
pub(super) fn search_command(course: &Path, query: &str, k: usize, lessons: bool) -> i32 {
    let dir = match search::course_dir(course) {
        Ok(dir) => dir,
        Err(message) => {
            println!("{message}");
            return 1;
        }
    };
    if let Some(message) = search::restricted_error(&dir) {
        println!("{message}");
        return 1;
    }
    let mut kinds = vec![search::KIND_PAGE];
    if lessons {
        kinds.push(search::KIND_LESSON);
    }
    let hits = search::search(
        &dir,
        query,
        &search::Options {
            k,
            kinds,
            files: Vec::new(),
        },
    );
    print!("{}", search::render_hits(&hits));
    0
}

/// `carrel-rs pages`: existing digest text plus one newline, or a status line.
pub(super) fn pages_command(course: &Path, file: &str, range: &str) -> i32 {
    let dir = match search::course_dir(course) {
        Ok(dir) => dir,
        Err(message) => {
            println!("{message}");
            return 1;
        }
    };
    if let Some(message) = search::restricted_error(&dir) {
        println!("{message}");
        return 1;
    }
    let (from, to) = match digest::parse_page_range(range) {
        Ok(range) => range,
        Err(error) => {
            println!("{error}");
            return 2;
        }
    };
    let rel = match search::rel_file(&dir, file) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel,
        _ => {
            println!("{}", search::no_digest_message(file, from, to));
            return 1;
        }
    };
    let role = search::role(&dir, &rel);
    if search::role_weight(&role).is_none() {
        println!("{}", search::no_digest_message(file, from, to));
        return 1;
    }
    let rel = rel.to_string_lossy();
    let text = digest::pages(&dir.join("study"), &rel, from, to);
    if text.is_empty() {
        println!("{}", search::no_digest_message(file, from, to));
        return 1;
    }
    println!("{text}");
    0
}

pub(super) fn tools_command(action: ToolsAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        ToolsAction::Status => {
            let d2 = visual::detect_d2(true);
            let pdf = pdf::detect_pdf_tool(true);
            println!(
                "Tools dir: {}",
                config::config_dir().join("tools").display()
            );
            if d2.installed {
                let kind = if d2.managed { "managed" } else { "system" };
                println!("  D2:       OK ({} {kind}, {})", d2.version, d2.path);
            } else {
                println!("  D2:       missing (run `carrel tools install d2`)");
            }
            let puml = visual::detect_plantuml(true);
            println!(
                "  Java:     {}",
                if puml.native {
                    "not needed".to_owned()
                } else if puml.java {
                    format!("OK ({})", puml.java_version)
                } else {
                    "missing".to_owned()
                }
            );
            println!(
                "  PlantUML: {}",
                if puml.native || puml.jar {
                    format!("OK ({})", puml.jar_version)
                } else {
                    "missing (run `carrel tools install plantuml`)".to_owned()
                }
            );
            if pdf.installed {
                let kind = if pdf.managed { "managed" } else { "system" };
                println!("  PDF:      OK ({} {} {kind})", pdf.backend, pdf.version);
            } else {
                println!("  PDF:      missing ({})", pdf.hint);
            }
            Ok(())
        }
        ToolsAction::Install { targets } => {
            let expanded: Vec<String> =
                if targets.is_empty() || targets.iter().any(|t| t.eq_ignore_ascii_case("all")) {
                    vec!["d2".to_owned(), "plantuml".to_owned(), "pdf".to_owned()]
                } else {
                    targets
                        .into_iter()
                        .map(|t| t.to_ascii_lowercase())
                        .collect()
                };
            let explicit_all = expanded == ["d2", "plantuml", "pdf"];
            let progress = |msg: &str| println!("{msg}");
            for target in expanded {
                match target.as_str() {
                    "d2" => {
                        let path = visual::install_d2(&progress)?;
                        let info = visual::detect_d2(true);
                        println!("D2 ready: {} ({})", info.version, path.display());
                    }
                    "plantuml" => {
                        let path = visual::install_plantuml(&progress)?;
                        let info = visual::detect_plantuml(true);
                        println!("PlantUML ready: {} ({})", info.jar_version, path.display());
                    }
                    "pdf" => {
                        if explicit_all && !cfg!(windows) {
                            let info = pdf::detect_pdf_tool(true);
                            println!("PDF: {}", info.hint);
                            continue;
                        }
                        let dir = pdf::install_pdf_tools(&progress)?;
                        let info = pdf::detect_pdf_tool(true);
                        println!(
                            "PDF ready: {} {} ({})",
                            info.backend,
                            info.version,
                            dir.display()
                        );
                    }
                    other => {
                        return Err(format!(
                            "unknown tool target {other:?} (expected all, d2, plantuml, pdf)"
                        )
                        .into());
                    }
                }
            }
            Ok(())
        }
    }
}

pub(super) fn sandbox_command(action: SandboxAction) -> Result<(), Box<dyn std::error::Error>> {
    use sandbox::SandboxRuntime as _;
    let runtime = sandbox::OciRuntime;
    match action {
        SandboxAction::Status => {
            let status = runtime.detect(true);
            println!("Sandbox: {}", sandbox::format_status_line(&status));
            println!("  Available presets: {}", status.presets.join(", "));
            if status.cached_presets.is_empty() {
                println!("  Cached presets:    none");
            } else {
                println!("  Cached presets:    {}", status.cached_presets.join(", "));
            }
            Ok(())
        }
        SandboxAction::Pull { preset } => {
            let pulled = runtime.pull_preset(preset.trim())?;
            println!("Pulled preset {} ({})", pulled.preset, pulled.image);
            Ok(())
        }
    }
}

pub(super) fn update_command() -> Result<(), Box<dyn std::error::Error>> {
    let status = carrel_rs::update::check_latest(true);
    match status.status.as_str() {
        "up_to_date" => {
            println!("Carrel {} is up to date.", status.current_version);
        }
        "update_available" => {
            let latest = status.latest_version.as_deref().unwrap_or("unknown");
            println!("Update available: {} -> {latest}", status.current_version);
            if let Some(asset) = &status.asset {
                println!("  Download ({}): {}", asset.kind, asset.url);
                if let Some(sha) = &asset.sha256 {
                    println!("  SHA-256: {sha}");
                }
            }
            if let Some(fb) = &status.fallback_asset {
                println!("  Fallback ({}): {}", fb.kind, fb.url);
                if let Some(sha) = &fb.sha256 {
                    println!("  SHA-256: {sha}");
                }
            }
            if let Some(url) = &status.release_url {
                println!("  Release page: {url}");
            }
        }
        "offline" => {
            println!(
                "Could not reach GitHub Releases (offline): {}",
                status.error.as_deref().unwrap_or("network unavailable")
            );
        }
        _ => {
            println!(
                "Update check failed: {}",
                status.error.as_deref().unwrap_or("unknown error")
            );
        }
    }
    Ok(())
}
