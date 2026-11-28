use axum::{Router, middleware};
use carrel_rs::{
    agent, analytics, api, app, config, digest, doctor, exam, fsutil, jobexec, library, lock,
    model, pdf, remote, search, telemetry, trash, visual,
};
use clap::{Parser, Subcommand};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tracing::{info, warn};
use tracing_subscriber::prelude::*;

#[derive(Parser)]
#[command(name = "carrel-rs")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum VisualAction {
    Guide { names: Vec<String> },
}

#[derive(Subcommand)]
enum Commands {
    Serve {
        #[arg(long)]
        library: Option<PathBuf>,
        #[arg(long, default_value_t = 4517)]
        port: u16,
        #[arg(long)]
        web_dir: Option<PathBuf>,
        /// Do not open the app page in the browser
        #[arg(long)]
        no_browser: bool,
        #[arg(long)]
        lan: bool,
        #[arg(long, default_value_t = 0)]
        lan_port: u16,
        #[arg(long, default_value = "")]
        lan_bind: String,
    },
    Render {
        #[arg(long)]
        validate: Option<PathBuf>,
        #[arg(long)]
        lang: Option<String>,
        files: Vec<PathBuf>,
    },
    Crop {
        #[arg(long = "box")]
        box_arg: Option<String>,
        #[arg(long)]
        auto: bool,
        #[arg(long, default_value_t = 200)]
        dpi: i32,
        course: PathBuf,
        pdf_rel: String,
        page: i32,
        out_base: PathBuf,
    },
    Guide {
        names: Vec<String>,
    },
    Visual {
        #[command(subcommand)]
        action: VisualAction,
    },
    Asset {
        #[command(subcommand)]
        action: AssetAction,
    },
    Icon {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    Validate {
        course: PathBuf,
    },
    Recompute {
        course: PathBuf,
    },
    Pending {
        course: PathBuf,
    },
    Grade {
        course: PathBuf,
        attempt: String,
        file: PathBuf,
    },
    Glossary {
        #[command(subcommand)]
        action: MergeAction,
    },
    Bank {
        #[command(subcommand)]
        action: MergeAction,
    },
    Search {
        course: PathBuf,
        query: String,
        #[arg(long, default_value = "5")]
        k: std::num::NonZeroUsize,
        #[arg(long)]
        lessons: bool,
    },
    Pages {
        course: PathBuf,
        file: String,
        range: String,
    },
    Tools {
        #[command(subcommand)]
        action: ToolsAction,
    },
    Doctor,
    Version,
}

#[derive(Subcommand)]
enum ToolsAction {
    /// Show status of external tools (D2, PlantUML, PDF).
    Status,
    /// Install managed external tools (all, d2, plantuml, pdf).
    Install { targets: Vec<String> },
}

#[derive(Subcommand)]
enum MergeAction {
    Add { course: PathBuf, file: PathBuf },
}

#[derive(Subcommand)]
enum AssetAction {
    Search {
        #[arg(long, default_value = "")]
        pack: String,
        query: Vec<String>,
    },
    Fetch {
        #[arg(long, default_value_t = carrel_rs::assets::DEFAULT_SIZE)]
        size: i32,
        spec: String,
        out: PathBuf,
    },
    Resolve {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = carrel_rs::assets::DEFAULT_SIZE)]
        size: i32,
        items: Vec<String>,
    },
}

fn icons_cache_dir() -> PathBuf {
    config::config_dir().join("tools").join("icons")
}

fn is_in_study_dir(path: &Path) -> bool {
    let abs = match std::path::absolute(path) {
        Ok(p) => p,
        Err(_) => return false,
    };
    let mut stack = Vec::<String>::new();
    for comp in abs.components() {
        match comp {
            std::path::Component::ParentDir => {
                if stack.pop().is_none() {
                    return false;
                }
            }
            std::path::Component::Normal(seg) => {
                stack.push(seg.to_string_lossy().into_owned());
            }
            _ => {}
        }
    }
    stack.iter().any(|seg| seg == "study")
}

fn asset_command(action: AssetAction) -> Result<(), Box<dyn std::error::Error>> {
    let cache = icons_cache_dir();
    match action {
        AssetAction::Search { pack, query } => {
            let joined = query.join(" ");
            let matches = carrel_rs::assets::search(&cache, &pack, &joined)?;
            if matches.is_empty() {
                println!("no assets found");
                return Ok(());
            }
            for m in matches {
                if m.license.is_empty() {
                    println!("{} — {}", m.spec, m.title);
                } else {
                    println!("{} — {} ({})", m.spec, m.title, m.license);
                }
            }
            Ok(())
        }
        AssetAction::Fetch { size, spec, out } => {
            if !is_in_study_dir(&out) {
                return Err(
                    "write assets inside a course's study folder, e.g. study/lessons/<lesson>/diagrams/assets/<name>.svg"
                        .into(),
                );
            }
            let res = carrel_rs::assets::fetch(&cache, &spec, &out, size)?;
            println!("{}", res.description);
            if let Some(credit) = res.credit {
                println!("{}", serde_json::to_string(&credit)?);
            }
            Ok(())
        }
        AssetAction::Resolve { dir, size, items } => {
            if !is_in_study_dir(&dir) {
                return Err(
                    "write assets inside a course's study folder, e.g. study/lessons/<lesson>/diagrams/assets"
                        .into(),
                );
            }
            if items.is_empty() {
                return Err("provide alias=spec items to resolve".into());
            }
            let mut pairs = Vec::with_capacity(items.len());
            let mut seen = std::collections::HashSet::new();
            for item in &items {
                let Some((alias, spec)) = item.split_once('=') else {
                    return Err(format!("bad asset {item:?}: want alias=spec").into());
                };
                let alias = alias.trim();
                let spec = spec.trim();
                if alias.is_empty() || spec.is_empty() || !fsutil::valid_name(alias) {
                    return Err(format!("bad asset {item:?}: want alias=spec").into());
                }
                if !seen.insert(alias.to_owned()) {
                    return Err(format!("duplicate asset alias {alias:?}").into());
                }
                let ext = Path::new(spec)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| format!(".{}", s.to_ascii_lowercase()))
                    .filter(|e| matches!(e.as_str(), ".svg" | ".png" | ".jpg" | ".jpeg"))
                    .unwrap_or_else(|| ".svg".to_owned());
                pairs.push((alias.to_owned(), spec.to_owned(), ext));
            }
            std::fs::create_dir_all(&dir)?;
            let mut files = serde_json::Map::new();
            let mut credits = Vec::new();
            let mut errors = Vec::new();
            for chunk in pairs.chunks(8) {
                std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(chunk.len());
                    for (alias, spec, ext) in chunk {
                        let out_path = dir.join(format!("{alias}{ext}"));
                        let cache_ref = &cache;
                        let dir_ref = &dir;
                        handles.push((
                            alias.as_str(),
                            out_path.clone(),
                            scope.spawn(move || {
                                match carrel_rs::assets::fetch(cache_ref, spec, &out_path, size) {
                                    Ok(res) => Ok((res, out_path)),
                                    Err(err) if err.contains(".png") => {
                                        let png_path = dir_ref.join(format!("{alias}.png"));
                                        carrel_rs::assets::fetch(cache_ref, spec, &png_path, size)
                                            .map(|res| (res, png_path))
                                    }
                                    Err(err) => Err(err),
                                }
                            }),
                        ));
                    }
                    for (alias, _, handle) in handles {
                        match handle.join() {
                            Ok(Ok((res, final_path))) => {
                                files.insert(
                                    alias.to_owned(),
                                    serde_json::Value::String(
                                        final_path.to_string_lossy().into_owned(),
                                    ),
                                );
                                if let Some(c) = res.credit {
                                    credits.push(c);
                                }
                            }
                            Ok(Err(err)) => errors.push(format!("{alias}: {err}")),
                            Err(_) => errors.push(format!("{alias}: worker panicked")),
                        }
                    }
                });
            }
            if !errors.is_empty() {
                return Err(errors.join("; ").into());
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "files": files,
                    "credits": credits,
                }))?
            );
            Ok(())
        }
    }
}

fn icon_command(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let cache = icons_cache_dir();
    if args.first().map(String::as_str) == Some("search") {
        let query = args[1..].join(" ");
        let matches = carrel_rs::icons::search(&cache, &query)?;
        if matches.is_empty() {
            println!("no icons found");
            return Ok(());
        }
        for m in matches {
            println!("{} — {}", m.spec, m.title);
        }
        return Ok(());
    }
    if args.len() != 2 {
        return Err("usage: carrel icon search <query> | carrel icon <spec> <out.svg>".into());
    }
    let out = PathBuf::from(&args[1]);
    if !is_in_study_dir(&out) {
        return Err(
            "write icons inside a course's study folder, e.g. study/lessons/<lesson>/diagrams/icons/<name>.svg"
                .into(),
        );
    }
    let msg = carrel_rs::icons::fetch(&cache, &args[0], &out)?;
    println!("{msg}");
    Ok(())
}

fn version_output() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn is_version_alias(arg: &std::ffi::OsStr) -> bool {
    arg == std::ffi::OsStr::new("--version") || arg == std::ffi::OsStr::new("-v")
}

fn normalize_cli_args(mut args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let insert_serve = match args.get(1).and_then(|s| s.to_str()) {
        None => true,
        Some(first) => {
            first.starts_with('-') && !matches!(first, "-h" | "--help" | "-V" | "--version" | "-v")
        }
    };
    if insert_serve {
        args.insert(1, std::ffi::OsString::from("serve"));
    }
    args
}

/// Open the app page unless `--no-browser` was passed. On failure the URL is
/// logged so it can still be opened by hand.
fn open_app_browser(url: &str, no_browser: bool) {
    if no_browser {
        return;
    }
    info!(%url, "opening the app in your browser");
    if let Err(error) = fsutil::open_browser_url(url) {
        warn!(%url, error = %error, "failed to open the browser; open this URL by hand");
    }
}

/// True when a Carrel answers on `port`, so a second launch reuses the running
/// instance instead of failing to bind. Asks for the SPA shell rather than
/// `/api/app`, whose first call can spend seconds probing provider CLIs.
async fn carrel_answering(port: u16) -> bool {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let connect = tokio::time::timeout(
        Duration::from_millis(500),
        tokio::net::TcpStream::connect(("127.0.0.1", port)),
    )
    .await;
    let Ok(Ok(mut stream)) = connect else {
        return false;
    };
    let request = format!("GET / HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if tokio::time::timeout(
        Duration::from_millis(500),
        stream.write_all(request.as_bytes()),
    )
    .await
    .is_err()
    {
        return false;
    }
    let mut response = Vec::new();
    let mut chunk = [0u8; 2048];
    for _ in 0..4 {
        let read = tokio::time::timeout(Duration::from_secs(1), stream.read(&mut chunk)).await;
        let Ok(Ok(read)) = read else {
            break;
        };
        if read == 0 {
            break;
        }
        response.extend_from_slice(&chunk[..read]);
        if String::from_utf8_lossy(&response).contains("<title>Carrel</title>") {
            break;
        }
    }
    let response = String::from_utf8_lossy(&response);
    (response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200"))
        && response.contains("<title>Carrel</title>")
}

/// Production executor: real provider CLIs, bounded by `max_parallel_jobs`.
struct AsyncJobExecutor(Arc<jobexec::JobRuntime>);

impl api::jobs::JobExecutor for AsyncJobExecutor {
    fn enqueue(&self, job: api::jobs::Job) -> api::jobs::Job {
        self.0.clone().enqueue_async(job)
    }
}

fn provider_detector() -> app::InfoDetector {
    Arc::new(|force| {
        let providers = agent::detect::detect(force);
        serde_json::to_value(providers).unwrap_or_else(|_| serde_json::json!([]))
    })
}

fn plantuml_detector() -> app::InfoDetector {
    Arc::new(|force| {
        serde_json::to_value(visual::detect_plantuml(force))
            .unwrap_or_else(|_| serde_json::json!({"java": false, "jar": false}))
    })
}

fn tools_detector() -> app::InfoDetector {
    Arc::new(|force| {
        let (d2, pdf) = if force {
            std::thread::scope(|scope| {
                let d2 = scope.spawn(|| visual::detect_d2(true));
                let pdf = scope.spawn(|| pdf::detect_pdf_tool(true));
                (
                    d2.join().unwrap_or_default(),
                    pdf.join().unwrap_or_default(),
                )
            })
        } else {
            (visual::detect_d2(false), pdf::detect_pdf_tool(false))
        };
        serde_json::json!({
            "d2": d2,
            "pdf": pdf,
        })
    })
}

fn production_setup_hooks() -> remote::SetupHooks {
    remote::SetupHooks {
        log: Arc::new(|message| tracing::info!(tailscale = %message, "tailscale setup")),
        open_url: Arc::new(fsutil::open_browser_url),
    }
}

/// `None` means boot with no library, matching Go's nil `App.lib`.
fn choose_library_root_opt(explicit: Option<PathBuf>, recent: &[String]) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return std::path::absolute(path).ok();
    }
    recent.iter().find_map(|candidate| {
        let path = Path::new(candidate);
        library::Library::open(path)
            .ok()
            .and_then(|_| std::path::absolute(path).ok())
    })
}

#[cfg(test)]
fn choose_library_root(explicit: Option<PathBuf>, recent: &[String]) -> Result<PathBuf, String> {
    choose_library_root_opt(explicit, recent)
        .ok_or_else(|| "no library configured: pass --library or set a recent library".to_owned())
}

/// Go's `courseDirArg` plus `Validate`: prints findings and returns the exit flag.
fn validate_command(input: &Path) -> i32 {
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

fn open_exam_store(course: &Path) -> Result<exam::Store, String> {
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
fn recompute_course(course: &Path) -> Result<usize, String> {
    let store = open_exam_store(course)?;
    let progress = store.recompute().map_err(|error| error.to_string())?;
    Ok(progress["concepts"]
        .as_object()
        .map_or(0, |concepts| concepts.len()))
}

/// Go's exact success line, kept separate so the CLI test can assert it.
fn recompute_output(course: &Path) -> Result<String, String> {
    Ok(format!(
        "{} concepts with history",
        recompute_course(course)?
    ))
}

/// `carrel-rs recompute`: count rebuilt concepts or print the error, with Go's exit flag.
fn recompute_command(course: &Path) -> i32 {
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
fn pending_course(course: &Path) -> Result<String, String> {
    let store = open_exam_store(course)?;
    let pending = store.pending().map_err(|error| error.to_string())?;
    let json = serde_json::to_string_pretty(&pending).map_err(|error| error.to_string())?;
    Ok(format!("{json}\n"))
}

/// Test-facing name matching the other CLI output helpers.
fn pending_output(course: &Path) -> Result<String, String> {
    pending_course(course)
}

/// `carrel-rs pending`: print Go's JSON, or the error on stdout with exit 1.
fn pending_command(course: &Path) -> i32 {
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
fn grade_result(course: &Path, attempt: &str, file: &Path) -> Result<(String, bool), String> {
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

fn grade_command(course: &Path, attempt: &str, file: &Path) -> i32 {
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

fn merge_output(course: &Path, kind: &str, input: &[u8]) -> Result<String, String> {
    let course = search::course_dir(course)?;
    let count = match kind {
        "glossary" => library::merge::add_glossary_terms(&course, input),
        "bank" => library::merge::add_bank_concepts(&course, input),
        _ => unreachable!("merge kind is fixed by the CLI"),
    }
    .map_err(|error| error.to_string())?;
    Ok(format!("merged {count} {kind} item(s)"))
}

fn merge_command(course: &Path, kind: &str, file: &str) -> i32 {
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
fn search_command(course: &Path, query: &str, k: usize, lessons: bool) -> i32 {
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
fn pages_command(course: &Path, file: &str, range: &str) -> i32 {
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

fn web_dir(explicit: Option<PathBuf>) -> PathBuf {
    explicit.unwrap_or_default()
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(windows)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::windows::ctrl_break() {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(any(unix, windows)))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    info!("shutdown signal received; draining in-flight requests");
}

/// Run crash recovery (stale temp cleanup + staged delete reconciliation) only
/// after this instance holds its exclusive library lock and has bound its port.
/// Returns a held `ConfigLock` when this process is the sole config-dir holder
/// (skipping destructive config recovery if another instance shares `cfg_dir`).
fn run_startup_recovery(cfg_dir: &Path, library_root: Option<&Path>) -> Option<lock::ConfigLock> {
    let cfg_lock = lock::ConfigLock::try_acquire(cfg_dir);
    if cfg_lock.is_some() {
        let cleaned_cfg = fsutil::cleanup_stale_temps(cfg_dir);
        let cfg_reconcile = trash::reconcile(cfg_dir, true);
        if cleaned_cfg > 0
            || cfg_reconcile.rolled_back > 0
            || cfg_reconcile.restored > 0
            || cfg_reconcile.finalized > 0
        {
            info!(
                stale_temps = cleaned_cfg,
                rolled_back = cfg_reconcile.rolled_back,
                restored = cfg_reconcile.restored,
                finalized = cfg_reconcile.finalized,
                "startup config recovery complete"
            );
        }
    } else {
        info!(
            config_dir = %cfg_dir.display(),
            "another carrel instance holds the config lock; skipping destructive config recovery"
        );
    }

    if let Some(root) = library_root {
        let cleaned_lib = fsutil::cleanup_stale_temps(root);
        let lib_reconcile = trash::reconcile(root, true);
        if cleaned_lib > 0
            || lib_reconcile.rolled_back > 0
            || lib_reconcile.restored > 0
            || lib_reconcile.finalized > 0
        {
            info!(
                library = %root.display(),
                stale_temps = cleaned_lib,
                rolled_back = lib_reconcile.rolled_back,
                restored = lib_reconcile.restored,
                finalized = lib_reconcile.finalized,
                "startup library recovery complete"
            );
        }
    }
    cfg_lock
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Colour comes back once the console has VT processing switched on: the
    // one a double-click creates starts without it, so asking first keeps the
    // escape codes off the screen instead of printing them literally.
    let ansi = fsutil::enable_ansi_console();
    let subscriber = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_ansi(ansi))
        .with(api::system_routes::system::TraceRingLayer::new(
            api::system_routes::system::process_ring(),
        ));
    let _ = tracing::subscriber::set_global_default(subscriber);

    let args = normalize_cli_args(std::env::args_os().collect());
    if args.get(1).is_some_and(|arg| is_version_alias(arg)) {
        println!("{}", version_output());
        return Ok(());
    }
    let cli = Cli::parse_from(args);
    match cli.command {
        Commands::Serve {
            library,
            port,
            web_dir: explicit_web_dir,
            no_browser,
            lan,
            lan_port,
            lan_bind,
        } => {
            if fsutil::is_low_integrity_process() {
                warn!(
                    "running at Windows Low Integrity Level (inherited from a sandboxed folder); browser launch and writes outside the folder may be blocked — run `icacls <exe> /setintegritylevel Medium` or rebuild via scripts/build.ps1"
                );
            }
            let cfg_dir = config::config_dir();
            let explicit_library = library.is_some();
            let library_root =
                choose_library_root_opt(library, &config::Config::load().recent_libraries);
            let state = match &library_root {
                Some(root) => app::AppState::new(root, env!("CARGO_PKG_VERSION"))?,
                None => app::AppState::new_without_library(env!("CARGO_PKG_VERSION")),
            }
            .with_detectors(provider_detector(), plantuml_detector())
            .with_tools_detector(tools_detector());
            if let Err(err) = state.enable_instance_lock(port) {
                if let Some(root) = &library_root
                    && let lock::LockStatus::Locked(Some(holder)) = lock::LibraryLock::inspect(root)
                {
                    let url = if holder.url.is_empty() {
                        format!("http://127.0.0.1:{port}/")
                    } else {
                        holder.url
                    };
                    info!(
                        pid = holder.pid,
                        %url,
                        library = %root.display(),
                        "carrel is already open for this library; opening existing instance"
                    );
                    open_app_browser(&url, no_browser);
                    return Ok(());
                }
                return Err(err.into());
            }
            let web = web_dir(explicit_web_dir);
            if !web.as_os_str().is_empty() && !web.join("index.html").is_file() {
                warn!(path = %web.display(), "web UI not built: no index.html");
            }

            telemetry::init_default();
            analytics::init_default();
            let (listener, actual_port) =
                match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                    Ok(listener) => {
                        let bound = listener.local_addr()?.port();
                        (listener, bound)
                    }
                    Err(error)
                        if error.kind() == std::io::ErrorKind::AddrInUse
                            && !explicit_library
                            && carrel_answering(port).await =>
                    {
                        state.release_lock();
                        let url = format!("http://127.0.0.1:{port}/");
                        info!(%url, "carrel is already running; opening it");
                        open_app_browser(&url, no_browser);
                        return Ok(());
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                        let (listener, chosen) =
                            api::listener::bind_loopback_with_fallback(port).await?;
                        warn!(
                            requested_port = port,
                            chosen_port = chosen,
                            url = %format!("http://127.0.0.1:{chosen}/"),
                            "requested port was in use; switched to fallback port"
                        );
                        (listener, chosen)
                    }
                    Err(error) => {
                        state.release_lock();
                        return Err(error.into());
                    }
                };
            state.update_lock_port(actual_port);
            let _cfg_lock = run_startup_recovery(&cfg_dir, library_root.as_deref());
            let local_url = format!("http://127.0.0.1:{actual_port}/");
            tracing::info!(url = %local_url, "listening on http://127.0.0.1:{actual_port}/");

            let saved = remote::load_saved_runtime();
            let start_lan = saved.enabled || lan;
            let remote_port = if lan_port > 0 { lan_port } else { saved.port };
            let remote = Arc::new(remote::RemoteState::open(
                config::config_dir().join("devices.json"),
            ));
            remote.enable_live_os();
            remote
                .set_runtime(remote::RuntimeUpdate {
                    enabled: Some(start_lan),
                    port: Some(remote_port),
                    hosts: Some(saved.hosts),
                    local_only: Some(saved.local_only),
                })
                .map_err(|error| std::io::Error::other(error.message()))?;
            if !lan_bind.is_empty() {
                remote.set_bind(lan_bind);
            }

            let events = Arc::new(api::event_hub::EventHub::default());
            events.clone().spawn_heartbeat(Duration::from_secs(20));
            let detect_events = events.clone();
            agent::detect::set_refresh_hook(Arc::new(move || {
                detect_events.publish(serde_json::json!({ "type": "changed", "what": "settings" }));
            }));
            state.warm_up();
            let store =
                api::jobs::JobStore::open(config::config_dir().join("jobs").join("store.json"));
            let analytics_store = analytics::AnalyticsStore::new(config::config_dir().join("jobs"));
            if let Err(error) = analytics::startup_backfill(&analytics_store, &store.list()) {
                tracing::warn!(error = %error, "analytics backfill failed");
            }
            let provider: Arc<dyn jobexec::ProviderCli> = Arc::new(jobexec::CliProvider::default());
            let runtime = Arc::new(
                jobexec::JobRuntime::new(state.clone(), store.clone(), events.clone(), provider)
                    .with_tool_installer(Arc::new(jobexec::LiveToolInstaller))
                    .with_pdf_factory(Arc::new(|dir| pdf::production_engine(dir))),
            );
            let executor: Arc<dyn api::jobs::JobExecutor> = Arc::new(AsyncJobExecutor(runtime));
            let router: Router = api::app_with_shared_parts(
                state.clone(),
                web,
                events.clone(),
                store.clone(),
                executor.clone(),
                remote.clone(),
            )
            .layer(axum::Extension(
                Arc::new(agent::detect::RealProbe) as Arc<dyn agent::detect::DetectProbe>
            ))
            .layer(axum::Extension(Arc::new(agent::detect::RealSignInLauncher)
                as Arc<dyn agent::detect::SignInLauncher>))
            .layer(axum::Extension(api::jobs::ImplicitDigestDeps));
            let hosts = api::listener::LanHosts::new();
            let owner_hosts = hosts.clone();
            let owner_remote = remote.clone();
            let owner = router
                .clone()
                .layer(middleware::from_fn(move |request, next| {
                    api::listener::listener_gate(
                        api::listener::ListenerMode::Owner,
                        owner_hosts.clone(),
                        owner_remote.clone(),
                        request,
                        next,
                    )
                }));
            let lan_hosts = hosts.clone();
            let lan_remote = remote.clone();
            let lan = router.layer(middleware::from_fn(move |request, next| {
                api::listener::listener_gate(
                    api::listener::ListenerMode::Lan,
                    lan_hosts.clone(),
                    lan_remote.clone(),
                    request,
                    next,
                )
            }));
            remote.set_controller(Arc::new(remote::LiveListenerController::new(lan)));
            remote.set_tailscale_probe(Arc::new(remote::CliTailscaleProbe::new()));
            remote.set_tailscale_setup(Arc::new(remote::CliTailscaleSetup::new(
                production_setup_hooks(),
            )));
            if start_lan {
                tracing::info!(
                    bind = %remote.effective_bind(),
                    port = remote_port,
                    "starting phone listener"
                );
                remote.sync_controller(Some(true));
            }

            let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
            let watch_state = state.clone();
            let watch_store = store;
            let watch_exec = executor;
            let watch_events = events;
            let mut watch_shutdown = shutdown_rx.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                    _ = watch_shutdown.changed() => return,
                }
                let mut interval = tokio::time::interval(Duration::from_secs(60));
                loop {
                    tokio::select! {
                        _ = interval.tick() => {
                            let s = watch_state.clone();
                            let st = watch_store.clone();
                            let ex = watch_exec.clone();
                            let ev = watch_events.clone();
                            if let Err(error) = tokio::task::spawn_blocking(move || {
                                api::content_routes::course::scan_library_once(&s, &st, ex.as_ref(), &ev);
                            })
                            .await
                            {
                                warn!(error = %error, "library rescan task failed");
                            }
                        }
                        _ = watch_shutdown.changed() => break,
                    }
                }
            });

            // Reap expired server-side staged deletes every 5 seconds.
            let reaper_state = state.clone();
            let mut reaper_shutdown = shutdown_rx;
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(5));
                loop {
                    tokio::select! {
                        _ = interval.tick() => {
                            let s = reaper_state.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                let _ = trash::reconcile(&config::config_dir(), false);
                                if s.has_library() {
                                    let root = s.library_root_display();
                                    if !root.is_empty() {
                                        let _ = trash::reconcile(Path::new(&root), false);
                                    }
                                }
                            }).await;
                        }
                        _ = reaper_shutdown.changed() => break,
                    }
                }
            });

            // Opening runs off-thread so a slow shell hand-off (or a modal
            // "how do you want to open this?" dialog) cannot delay the server.
            let browser_url = local_url.clone();
            tokio::task::spawn_blocking(move || open_app_browser(&browser_url, no_browser));
            axum::serve(
                listener,
                owner.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown_signal())
            .await?;

            let _ = shutdown_tx.send(true);
            remote.sync_controller(Some(false));
            state.release_lock();
            info!("carrel shut down cleanly");
            Ok(())
        }
        Commands::Render {
            validate,
            lang,
            files,
        } => {
            use std::io::Write;
            visual::render_command(&files, lang.as_deref())?;
            if let Some(course_dir) = validate {
                let flag = validate_command(&course_dir);
                let _ = std::io::stdout().flush();
                if flag != 0 {
                    std::process::exit(flag);
                }
            }
            Ok(())
        }
        Commands::Crop {
            box_arg,
            auto,
            dpi,
            course,
            pdf_rel,
            page,
            out_base,
        } => visual::crop_command(
            &course,
            &pdf_rel,
            page,
            &out_base,
            box_arg.as_deref(),
            auto,
            dpi,
        )
        .map_err(Into::into),
        Commands::Guide { names }
        | Commands::Visual {
            action: VisualAction::Guide { names },
        } => {
            let names = if names.is_empty() {
                vec!["all".to_owned()]
            } else {
                names
            };
            for name in names {
                println!("{}", visual::guide(&name)?);
            }
            Ok(())
        }
        Commands::Asset { action } => asset_command(action),
        Commands::Icon { args } => icon_command(&args),
        Commands::Validate { course } => {
            use std::io::Write;
            let flag = validate_command(&course);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Recompute { course } => {
            use std::io::Write;
            let flag = recompute_command(&course);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Pending { course } => {
            use std::io::Write;
            let flag = pending_command(&course);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Grade {
            course,
            attempt,
            file,
        } => {
            use std::io::Write;
            let flag = grade_command(&course, &attempt, &file);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Glossary { action } => {
            use std::io::Write;
            let MergeAction::Add { course, file } = action;
            let flag = merge_command(&course, "glossary", &file.to_string_lossy());
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Bank { action } => {
            use std::io::Write;
            let MergeAction::Add { course, file } = action;
            let flag = merge_command(&course, "bank", &file.to_string_lossy());
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Search {
            course,
            query,
            k,
            lessons,
        } => {
            use std::io::Write;
            let flag = search_command(&course, &query, k.get(), lessons);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Pages {
            course,
            file,
            range,
        } => {
            use std::io::Write;
            let flag = pages_command(&course, &file, &range);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Tools { action } => tools_command(action),
        Commands::Doctor => {
            use std::io::Write;
            let flag = doctor::command();
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Version => {
            println!("{}", version_output());
            Ok(())
        }
    }
}

fn tools_command(action: ToolsAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        ToolsAction::Status => {
            let d2 = visual::detect_d2(true);
            let puml = visual::detect_plantuml(true);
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
            println!(
                "  Java:     {}",
                if puml.java {
                    format!("OK ({})", puml.java_version)
                } else {
                    "missing".to_owned()
                }
            );
            println!(
                "  PlantUML: {}",
                if puml.jar {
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
                        let tools_dir = config::config_dir().join("tools");
                        std::fs::create_dir_all(&tools_dir)?;
                        let path = visual::install_plantuml_in(
                            &tools_dir,
                            &visual::render::HttpDownloader,
                            &progress,
                        )?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::{Request, header},
    };
    use tower::ServiceExt;

    fn test_state() -> (tempfile::TempDir, app::AppState) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("carrel.json"), "{}").unwrap();
        let state = app::AppState::new(dir.path(), "test").unwrap();
        (dir, state)
    }

    fn request(uri: &str) -> Request<Body> {
        Request::builder()
            .uri(uri)
            .header(header::HOST, "localhost:4517")
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn courses_empty_with_no_store() {
        let (_dir, state) = test_state();
        let response = api::app(state, PathBuf::new())
            .oneshot(request("/api/courses"))
            .await
            .unwrap();

        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&body[..], b"[]");
    }

    #[tokio::test]
    async fn unknown_api_route_is_json_404() {
        let (_dir, state) = test_state();
        let response = api::app(state, PathBuf::new())
            .oneshot(request("/api/nope"))
            .await
            .unwrap();

        assert_eq!(response.status(), 404);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"],
            "not found"
        );
    }

    #[tokio::test]
    async fn foreign_host_is_forbidden() {
        let (_dir, state) = test_state();
        let request = Request::builder()
            .uri("/api/courses")
            .header(header::HOST, "evil.example")
            .body(Body::empty())
            .unwrap();
        let response = api::app(state, PathBuf::new())
            .oneshot(request)
            .await
            .unwrap();

        assert_eq!(response.status(), 403);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&body[..], b"forbidden host");
    }

    #[test]
    fn visual_subcommands_parse() {
        let cli = Cli::try_parse_from(["carrel-rs", "guide", "crop"]).unwrap();
        match cli.command {
            Commands::Guide { names } => assert_eq!(names, vec!["crop".to_owned()]),
            _ => panic!("expected guide"),
        }
        let cli =
            Cli::try_parse_from(["carrel-rs", "render", "--lang", "fr", "a.fig.json"]).unwrap();
        match cli.command {
            Commands::Render { lang, files, .. } => {
                assert_eq!(lang.as_deref(), Some("fr"));
                assert_eq!(files.len(), 1);
            }
            _ => panic!("expected render"),
        }
        let cli = Cli::try_parse_from(["carrel-rs", "crop", "C", "a.pdf", "24", "out"]).unwrap();
        assert!(matches!(cli.command, Commands::Crop { dpi: 200, .. }));
        let cli = Cli::try_parse_from(["carrel-rs", "validate", "C"]).unwrap();
        match cli.command {
            Commands::Validate { course } => assert_eq!(course, PathBuf::from("C")),
            _ => panic!("expected validate"),
        }
        let cli = Cli::try_parse_from(["carrel-rs", "doctor"]).unwrap();
        assert!(matches!(cli.command, Commands::Doctor));

        let cli = Cli::try_parse_from([
            "carrel-rs",
            "search",
            "C",
            "two phase commit",
            "--k",
            "3",
            "--lessons",
        ])
        .unwrap();
        match cli.command {
            Commands::Search {
                course,
                query,
                k,
                lessons,
            } => {
                assert_eq!(course, PathBuf::from("C"));
                assert_eq!(query, "two phase commit");
                assert_eq!(k.get(), 3);
                assert!(lessons);
            }
            _ => panic!("expected search"),
        }
        let cli = Cli::try_parse_from(["carrel-rs", "pages", "C", "Cours1.pdf", "9-12"]).unwrap();
        match cli.command {
            Commands::Pages {
                course,
                file,
                range,
            } => {
                assert_eq!(course, PathBuf::from("C"));
                assert_eq!(file, "Cours1.pdf");
                assert_eq!(range, "9-12");
            }
            _ => panic!("expected pages"),
        }
        let cli = Cli::try_parse_from(["carrel-rs", "search", "C", "q", "--k", "0"]);
        assert!(cli.is_err());

        let cli = Cli::try_parse_from([
            "carrel-rs",
            "serve",
            "--library",
            ".",
            "--no-browser",
            "--lan",
            "--lan-port",
            "4581",
            "--lan-bind",
            "127.0.0.1",
        ])
        .unwrap();
        match cli.command {
            Commands::Serve {
                no_browser,
                lan,
                lan_port,
                lan_bind,
                ..
            } => {
                assert!(no_browser);
                assert!(lan);
                assert_eq!(lan_port, 4581);
                assert_eq!(lan_bind, "127.0.0.1");
            }
            _ => panic!("expected serve"),
        }

        let norm_empty = normalize_cli_args(vec!["carrel-rs".into()]);
        assert_eq!(norm_empty, vec!["carrel-rs", "serve"]);
        let norm_flags = normalize_cli_args(vec![
            "carrel-rs".into(),
            "--port".into(),
            "8080".into(),
            "--no-browser".into(),
        ]);
        assert!(matches!(
            Cli::try_parse_from(norm_flags).unwrap().command,
            Commands::Serve {
                port: 8080,
                no_browser: true,
                ..
            }
        ));
        let norm_help = normalize_cli_args(vec!["carrel-rs".into(), "--help".into()]);
        assert_eq!(norm_help, vec!["carrel-rs", "--help"]);
        let cli = Cli::try_parse_from(["carrel-rs", "visual", "guide", "plot"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Visual {
                action: VisualAction::Guide { .. }
            }
        ));
    }

    #[test]
    fn serve_library_falls_back_to_first_recent_library() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("carrel.json"), "{}").unwrap();
        std::fs::write(second.join("carrel.json"), "{}").unwrap();
        let stale = dir.path().join("missing").to_string_lossy().into_owned();

        assert_eq!(
            choose_library_root(
                Some(second.clone()),
                &[first.to_string_lossy().into_owned()]
            )
            .unwrap(),
            std::path::absolute(&second).unwrap()
        );
        assert_eq!(
            choose_library_root(None, &[stale.clone(), first.to_string_lossy().into_owned()])
                .unwrap(),
            std::path::absolute(&first).unwrap()
        );
        assert_eq!(
            choose_library_root(None, &[stale]).unwrap_err(),
            "no library configured: pass --library or set a recent library"
        );
    }

    #[test]
    fn recompute_subcommand_parses() {
        let cli = Cli::try_parse_from(["carrel-rs", "recompute", "C"]).unwrap();
        match cli.command {
            Commands::Recompute { course } => assert_eq!(course, PathBuf::from("C")),
            _ => panic!("expected recompute"),
        }
    }

    #[test]
    fn recompute_rebuilds_progress_with_history() {
        let dir = tempfile::tempdir().unwrap();
        let course = dir.path().join("C");
        let study = course.join("study");
        let exam = study.join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            study.join("course.json"),
            r#"{"id":"C","primary_language":"en"}"#,
        )
        .unwrap();
        std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"","kind":"","status":"submitted",
                "created":"2026-01-02T03:04:05Z","finished":"2026-01-02T03:14:05Z",
                "limit_min":0,"bank_version":{},
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1",
                    "variant":"c1.a","points":1.0,"sources":[],
                    "q":{"format":"mcq"},"answer":{},"auto":{"pts":1.0,"max":1.0}}]
            }"#,
        )
        .unwrap();

        assert_eq!(recompute_command(&course), 0);
        assert_eq!(
            recompute_output(&course).unwrap(),
            "1 concepts with history"
        );

        let bytes = std::fs::read(exam.join("progress.json")).unwrap();
        let progress: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(progress["course"], "C");
        assert_eq!(progress["concepts"]["c1"]["history"][0]["attempt"], "a1");
        assert_eq!(recompute_course(&study).unwrap(), 1);
    }

    #[test]
    fn recompute_rejects_non_course_path() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("nope");
        let expected = format!(
            "{} is not a course folder (no study/course.json)",
            std::path::absolute(&input).unwrap().display()
        );

        assert_eq!(recompute_course(&input).unwrap_err(), expected);
        assert_eq!(recompute_command(&input), 1);
    }

    #[test]
    fn merge_subcommands_parse() {
        for (kind, expected) in [("glossary", "glossary"), ("bank", "bank")] {
            let cli = Cli::try_parse_from(["carrel-rs", kind, "add", "C", "input.json"]).unwrap();
            match cli.command {
                Commands::Glossary { action } | Commands::Bank { action } => match action {
                    MergeAction::Add { course, file } => {
                        assert_eq!(course, PathBuf::from("C"));
                        assert_eq!(file, PathBuf::from("input.json"));
                        assert_eq!(
                            expected,
                            if kind == "glossary" {
                                "glossary"
                            } else {
                                "bank"
                            }
                        );
                    }
                },
                _ => panic!("expected {kind}"),
            }
        }
        assert!(Cli::try_parse_from(["carrel-rs", "glossary"]).is_err());
    }

    #[test]
    fn merge_output_merges_glossary_terms() {
        let dir = tempfile::tempdir().unwrap();
        let course = dir.path().join("Course");
        let study = course.join("study");
        std::fs::create_dir_all(study.join("exam")).unwrap();
        std::fs::write(
            study.join("course.json"),
            r#"{"title":"Bases","languages":["fr"],"primary_language":"fr","mode":"materials","created":"2026-01-01T00:00:00Z"}"#,
        )
        .unwrap();
        std::fs::write(
            study.join("syllabus.json"),
            r#"{"created":"2026-01-01T00:00:00Z","modules":[]}"#,
        )
        .unwrap();
        let input = br#"{"terms":[{"id":"t1","term":"Foo","definition":"Bar","lessons":[]}]}"#;

        assert_eq!(
            merge_output(&course, "glossary", input).unwrap(),
            "merged 1 glossary item(s)"
        );
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(study.join("glossary.json")).unwrap()).unwrap();
        assert_eq!(doc["terms"][0]["id"], "t1");

        let input = br#"{"terms":[{"id":"t2","term":"Bar","definition":"Baz","lessons":[]}]}"#;
        assert_eq!(
            merge_output(&study, "glossary", input).unwrap(),
            "merged 1 glossary item(s)"
        );
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(study.join("glossary.json")).unwrap()).unwrap();
        assert_eq!(doc["terms"][1]["id"], "t2");
    }

    #[test]
    fn grade_subcommand_parses() {
        let cli = Cli::try_parse_from(["carrel-rs", "grade", "C", "a1", "grades.json"]).unwrap();
        match cli.command {
            Commands::Grade {
                course,
                attempt,
                file,
            } => {
                assert_eq!(course, PathBuf::from("C"));
                assert_eq!(attempt, "a1");
                assert_eq!(file, PathBuf::from("grades.json"));
            }
            _ => panic!("expected grade"),
        }
        assert!(Cli::try_parse_from(["carrel-rs", "grade", "C", "a1"]).is_err());
    }

    #[test]
    fn grade_output_applies_manual_grades() {
        let dir = tempfile::tempdir().unwrap();
        let course = dir.path().join("C");
        let exam = course.join("study").join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            course.join("study").join("course.json"),
            r#"{"id":"C","primary_language":"en"}"#,
        )
        .unwrap();
        std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted",
                "created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{},
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1","variant":"v1",
                    "points":2,"sources":[],"q":{"format":"short","rubric":[{"id":"r1","pts":2,"point":"x"}]},
                    "answer":{}}]
            }"#,
        )
        .unwrap();
        let grades = dir.path().join("grades.json");
        std::fs::write(
            &grades,
            r#"{"items":{"1":{"points":[{"id":"r1","award":0.5}],"feedback":"ok"}}}"#,
        )
        .unwrap();

        assert_eq!(
            grade_result(&course, "a1", &grades).unwrap().0,
            "a1: graded, 10.00/20, pending 0"
        );
        let bytes = std::fs::read(exam.join("attempts").join("a1.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["status"], "graded");
        assert_eq!(saved["items"][0]["grading"]["grader"], "manual");
        assert_eq!(saved["items"][0]["grading"]["pts"], 1.0);
        assert!(exam.join("progress.json").is_file());
    }

    #[test]
    fn grade_missing_file_applies_empty_grades_and_finalizes() {
        let dir = tempfile::tempdir().unwrap();
        let course = dir.path().join("C");
        let exam = course.join("study").join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            course.join("study").join("course.json"),
            r#"{"id":"C","primary_language":"en"}"#,
        )
        .unwrap();
        std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted",
                "created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{},
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1","variant":"v1",
                    "points":2,"sources":[],"q":{"format":"short","rubric":[{"id":"r1","pts":2,"point":"x"}]},
                    "answer":{}}]
            }"#,
        )
        .unwrap();

        let (line, skipped) = grade_result(&course, "a1", &dir.path().join("absent.json")).unwrap();
        assert!(skipped);
        assert!(line.contains("not graded: [1]"), "{line}");
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(exam.join("attempts").join("a1.json")).unwrap())
                .unwrap();
        assert_eq!(saved["status"], "submitted");
        assert_eq!(saved["items"][0]["grading"]["status"], "error");
        assert!(exam.join("progress.json").is_file());
    }

    #[test]
    fn grade_missing_items_use_go_spacing() {
        let dir = tempfile::tempdir().unwrap();
        let course = dir.path().join("C");
        let exam = course.join("study").join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            course.join("study").join("course.json"),
            r#"{"id":"C","primary_language":"en"}"#,
        )
        .unwrap();
        let items = (1..=2)
            .map(|n| {
                format!(
                    r#"{{"n":{n},"concept":"c{n}","concept_title":"C{n}","topic":"m","variant":"v","points":2,"sources":[],"q":{{"format":"short","rubric":[{{"id":"r","pts":2,"point":"x"}}]}},"answer":{{}}}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        std::fs::write(
            exam.join("attempts").join("a1.json"),
            format!(
                r#"{{"id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted","created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{{}},"items":[{items}]}}"#
            ),
        )
        .unwrap();
        let grades = dir.path().join("grades.json");
        std::fs::write(&grades, "{}").unwrap();

        let (line, skipped) = grade_result(&course, "a1", &grades).unwrap();
        assert!(skipped);
        assert!(line.contains("\nnot graded: [1 2]"), "{line}");
    }

    #[test]
    fn version_subcommand_parses() {
        let cli = Cli::try_parse_from(["carrel-rs", "version"]).unwrap();
        assert!(matches!(cli.command, Commands::Version));
        assert_eq!(version_output(), env!("CARGO_PKG_VERSION"));
        assert!(is_version_alias(std::ffi::OsStr::new("--version")));
        assert!(is_version_alias(std::ffi::OsStr::new("-v")));
        assert!(!is_version_alias(std::ffi::OsStr::new("serve")));
    }

    #[test]
    fn pending_subcommand_parses() {
        let cli = Cli::try_parse_from(["carrel-rs", "pending", "C"]).unwrap();
        match cli.command {
            Commands::Pending { course } => assert_eq!(course, PathBuf::from("C")),
            _ => panic!("expected pending"),
        }
        assert!(Cli::try_parse_from(["carrel-rs", "pending"]).is_err());
    }

    #[test]
    fn pending_output_is_pretty_json_ending_in_newline() {
        let dir = tempfile::tempdir().unwrap();
        let course = dir.path().join("C");
        let study = course.join("study");
        let exam = study.join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            study.join("course.json"),
            r#"{"id":"C","primary_language":"en"}"#,
        )
        .unwrap();

        assert_eq!(pending_output(&course).unwrap(), "[]\n");

        std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted",
                "created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{},
                "lang":"fr","needs_transcription":true,
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1","variant":"v1","points":1,
                    "q":{"format":"short","rubric":[{"id":"r1","pts":1,"point":"x"}]},"answer":{}}]
            }"#,
        )
        .unwrap();

        let text = pending_output(&course).unwrap();
        assert!(text.ends_with("\n]\n"), "{text}");
        assert!(
            text.starts_with(
                "[\n  {\n    \"attempt\": \"a1\",\n    \"mode\": \"screen\",\n    \"lang\": \"fr\",\n    \"needs_transcription\": true,\n    \"scans\": "
            ),
            "{text}"
        );
        let shape: serde_json::Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!(shape[0]["attempt"], "a1");
        assert_eq!(shape[0]["lang"], "fr");
        assert_eq!(shape[0]["needs_transcription"], true);
        assert_eq!(shape[0]["items"][0]["n"], 1);
        assert_eq!(shape[0]["items"][0]["rubric"][0]["id"], "r1");
        assert_eq!(pending_command(&course), 0);
    }

    #[test]
    fn pending_rejects_non_course_path() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("nope");
        let expected = format!(
            "{} is not a course folder (no study/course.json)",
            std::path::absolute(&input).unwrap().display()
        );

        assert_eq!(pending_course(&input).unwrap_err(), expected);
        assert_eq!(pending_command(&input), 1);
    }

    #[test]
    fn asset_and_icon_subcommands_parse_and_check_study_jail() {
        let cli =
            Cli::try_parse_from(["carrel-rs", "asset", "search", "--pack", "elec", "resistor"])
                .unwrap();
        assert!(matches!(
            cli.command,
            Commands::Asset {
                action: AssetAction::Search { .. }
            }
        ));

        let cli = Cli::try_parse_from([
            "carrel-rs",
            "asset",
            "fetch",
            "elec:resistor",
            "C/study/r.svg",
            "--size",
            "48",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Commands::Asset {
                action: AssetAction::Fetch { .. }
            }
        ));

        let cli = Cli::try_parse_from([
            "carrel-rs",
            "asset",
            "resolve",
            "--dir",
            "C/study/diagrams/assets",
            "r=elec:resistor",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Commands::Asset {
                action: AssetAction::Resolve { .. }
            }
        ));

        let cli = Cli::try_parse_from(["carrel-rs", "icon", "search", "rust"]).unwrap();
        assert!(matches!(cli.command, Commands::Icon { .. }));
        let cli =
            Cli::try_parse_from(["carrel-rs", "icon", "devicon:rust", "C/study/rust.svg"]).unwrap();
        assert!(matches!(cli.command, Commands::Icon { .. }));

        assert!(is_in_study_dir(Path::new("C/study/diagrams/r.svg")));
        assert!(!is_in_study_dir(Path::new("C/outside/r.svg")));
        assert!(!is_in_study_dir(Path::new("C/study/../outside/r.svg")));
    }

    #[test]
    fn offline_elec_asset_search_and_fetch_work_in_study_dir() {
        let dir = tempfile::tempdir().unwrap();
        let study_out = dir.path().join("C/study/diagrams/assets/resistor.svg");
        let resolve_dir = dir.path().join("C/study/diagrams/resolved");

        asset_command(AssetAction::Search {
            pack: "elec".to_owned(),
            query: vec!["resistor".to_owned()],
        })
        .unwrap();

        asset_command(AssetAction::Fetch {
            size: 48,
            spec: "elec:resistor".to_owned(),
            out: study_out.clone(),
        })
        .unwrap();
        assert!(study_out.is_file());

        asset_command(AssetAction::Resolve {
            dir: resolve_dir.clone(),
            size: 48,
            items: vec!["r=elec:resistor".to_owned(), "bat=elec:battery".to_owned()],
        })
        .unwrap();
        assert!(resolve_dir.join("r.svg").is_file());
        assert!(resolve_dir.join("bat.svg").is_file());

        let outside = dir.path().join("C/not_study/r.svg");
        assert!(
            asset_command(AssetAction::Fetch {
                size: 48,
                spec: "elec:resistor".to_owned(),
                out: outside,
            })
            .is_err()
        );
    }

    #[test]
    fn tools_cli_parses_status_and_install() {
        let cli = Cli::try_parse_from(["carrel-rs", "tools", "status"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Tools {
                action: ToolsAction::Status
            }
        ));

        let cli = Cli::try_parse_from(["carrel-rs", "tools", "install", "d2", "pdf"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Tools {
                action: ToolsAction::Install { ref targets }
            } if targets == &["d2", "pdf"]
        ));
    }
}
