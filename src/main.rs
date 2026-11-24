mod api;
mod app;
mod config;
mod digest;
mod doctor;
mod fsutil;
mod library;
mod model;
#[allow(dead_code)] // the nested copy in library.rs serves the shared store
mod tutor;
mod visual;

use axum::{Router, middleware};
use clap::{Parser, Subcommand};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tracing::warn;
use tracing_subscriber::prelude::*;

#[derive(Parser)]
#[command(name = "carrel-rs")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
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
    Validate {
        course: PathBuf,
    },
    Recompute {
        course: PathBuf,
    },
    Pending {
        course: PathBuf,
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
    Doctor,
    Version,
}

fn version_output() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn is_version_alias(arg: &std::ffi::OsStr) -> bool {
    arg == std::ffi::OsStr::new("--version") || arg == std::ffi::OsStr::new("-v")
}

fn choose_library_root(explicit: Option<PathBuf>, recent: &[String]) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return std::path::absolute(path).map_err(|error| error.to_string());
    }
    for candidate in recent {
        let path = Path::new(candidate);
        if library::Library::open(path).is_ok() {
            return std::path::absolute(path).map_err(|error| error.to_string());
        }
    }
    Err("no library configured: pass --library or set a recent library".to_owned())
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

/// Go's `recompute`: rebuild progress.json from every non-in-progress attempt.
fn recompute_course(course: &Path) -> Result<usize, String> {
    let dir = library::search::course_dir(course)?;
    let bytes =
        std::fs::read(dir.join("study").join("course.json")).map_err(|error| error.to_string())?;
    let meta: model::Course =
        serde_json::from_str(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
    let store = api::exam_domain::Store::new(
        dir.join("study").join("exam"),
        meta.id,
        meta.primary_language,
    );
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
    let dir = library::search::course_dir(course)?;
    let bytes =
        std::fs::read(dir.join("study").join("course.json")).map_err(|error| error.to_string())?;
    let meta: model::Course =
        serde_json::from_str(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
    let store = api::exam_domain::Store::new(
        dir.join("study").join("exam"),
        meta.id,
        meta.primary_language,
    );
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

/// `carrel-rs search`: resolve and guard the course, then print Go's hit lines.
fn search_command(course: &Path, query: &str, k: usize, lessons: bool) -> i32 {
    let dir = match library::search::course_dir(course) {
        Ok(dir) => dir,
        Err(message) => {
            println!("{message}");
            return 1;
        }
    };
    if let Some(message) = library::search::restricted_error(&dir) {
        println!("{message}");
        return 1;
    }
    let mut kinds = vec![library::search::KIND_PAGE];
    if lessons {
        kinds.push(library::search::KIND_LESSON);
    }
    let hits = library::search::search(
        &dir,
        query,
        &library::search::Options {
            k,
            kinds,
            files: Vec::new(),
        },
    );
    print!("{}", library::search::render_hits(&hits));
    0
}

/// `carrel-rs pages`: existing digest text plus one newline, or a status line.
fn pages_command(course: &Path, file: &str, range: &str) -> i32 {
    let dir = match library::search::course_dir(course) {
        Ok(dir) => dir,
        Err(message) => {
            println!("{message}");
            return 1;
        }
    };
    if let Some(message) = library::search::restricted_error(&dir) {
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
    let text = digest::pages(&dir.join("study"), file, from, to);
    if text.is_empty() {
        println!("{}", library::search::no_digest_message(file, from, to));
        return 1;
    }
    println!("{text}");
    0
}

fn web_dir(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let subscriber = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(api::system_routes::system::TraceRingLayer::new(
            api::system_routes::system::process_ring(),
        ));
    tracing::subscriber::set_global_default(subscriber)
        .expect("tracing subscriber is already installed");

    let args: Vec<_> = std::env::args_os().collect();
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
            lan,
            lan_port,
            lan_bind,
        } => {
            let library = choose_library_root(library, &config::Config::load().recent_libraries)?;
            let web = web_dir(explicit_web_dir);
            if !web.join("index.html").is_file() {
                warn!(path = %web.display(), "web UI not built: no index.html");
            }

            api::telemetry_domain::init_default();
            api::analytics_domain::init_default();
            let state = app::AppState::new(&library, env!("CARGO_PKG_VERSION"))?;
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
            tracing::info!("listening on {}", listener.local_addr()?);

            let saved = api::remote_domain::load_saved_runtime();
            let start_lan = saved.enabled || lan;
            let remote_port = if lan_port > 0 { lan_port } else { saved.port };
            let remote = Arc::new(api::remote_domain::RemoteState::open(
                config::config_dir().join("devices.json"),
            ));
            remote
                .set_runtime(api::remote_domain::RuntimeUpdate {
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
            let store = api::jobs::JobStore::default();
            let provider: Arc<dyn api::jobexec_domain::ProviderCli> =
                Arc::new(api::jobexec_domain::OfflineProvider);
            let executor: Arc<dyn api::jobs::JobExecutor> =
                Arc::new(api::jobexec_domain::JobRuntime::new(
                    state.clone(),
                    store.clone(),
                    events.clone(),
                    provider,
                ));
            let router: Router =
                api::app_with_shared_parts(state, web, events, store, executor, remote.clone());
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
            if start_lan {
                let raw_bind = remote.runtime().bind;
                let bind = remote.effective_bind();
                let target = api::remote_domain::listen_host(if bind.is_empty() {
                    &raw_bind
                } else {
                    &bind
                });
                let lan_listener =
                    tokio::net::TcpListener::bind(format!("{target}:{remote_port}")).await?;
                tracing::info!(
                    address = %lan_listener.local_addr()?,
                    "phone listener started (paired devices only)"
                );
                let lan = router.layer(middleware::from_fn(move |request, next| {
                    api::listener::listener_gate(
                        api::listener::ListenerMode::Lan,
                        hosts.clone(),
                        remote.clone(),
                        request,
                        next,
                    )
                }));
                tokio::spawn(async move {
                    if let Err(error) = axum::serve(
                        lan_listener,
                        lan.into_make_service_with_connect_info::<SocketAddr>(),
                    )
                    .await
                    {
                        tracing::error!(error = %error, "phone listener stopped");
                    }
                });
            }
            axum::serve(
                listener,
                owner.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await?;
            Ok(())
        }
        Commands::Render { files, .. } => {
            let Some(path) = files.first() else {
                return Err(
                    "render: unported in Rust port (no diagram sources are rendered)".into(),
                );
            };
            visual::render_unported(path).map_err(Into::into)
        }
        Commands::Crop { course, .. } => visual::crop_unported(&course).map_err(Into::into),
        Commands::Guide { names } => {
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
            "--lan",
            "--lan-port",
            "4581",
            "--lan-bind",
            "127.0.0.1",
        ])
        .unwrap();
        match cli.command {
            Commands::Serve {
                lan,
                lan_port,
                lan_bind,
                ..
            } => {
                assert!(lan);
                assert_eq!(lan_port, 4581);
                assert_eq!(lan_bind, "127.0.0.1");
            }
            _ => panic!("expected serve"),
        }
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
}
