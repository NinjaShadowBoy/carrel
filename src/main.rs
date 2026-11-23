mod api;
mod app;
mod config;
mod digest;
mod fsutil;
mod library;
mod model;
mod visual;

use axum::Router;
use clap::{Parser, Subcommand};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tracing::warn;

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
        library: PathBuf,
        #[arg(long, default_value_t = 4517)]
        port: u16,
        #[arg(long)]
        web_dir: Option<PathBuf>,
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
    let _ = tracing_subscriber::fmt::try_init();

    let cli = Cli::parse();
    match cli.command {
        Commands::Serve {
            library,
            port,
            web_dir: explicit_web_dir,
        } => {
            let web = web_dir(explicit_web_dir);
            if !web.join("index.html").is_file() {
                warn!("web UI not built: no index.html in {}", web.display());
            }

            api::telemetry_domain::init_default();
            let state = app::AppState::new(&library, env!("CARGO_PKG_VERSION"))?;
            // The phone listener is not ported yet; never expose the owner router on
            // all interfaces from this binary.
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
            tracing::info!("listening on {}", listener.local_addr()?);

            let events = Arc::new(api::event_hub::EventHub::default());
            events.clone().spawn_heartbeat(Duration::from_secs(20));
            let router: Router = api::app_with_events(state, web, events);
            axum::serve(listener, router).await?;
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
    }
}
