mod api;
mod app;
mod config;
mod fsutil;
mod library;
mod model;

use axum::Router;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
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
    let Commands::Serve {
        library,
        port,
        web_dir: explicit_web_dir,
    } = cli.command;

    let web = web_dir(explicit_web_dir);
    if !web.join("index.html").is_file() {
        warn!("web UI not built: no index.html in {}", web.display());
    }

    let state = app::AppState::new(&library, env!("CARGO_PKG_VERSION"))?;
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!("listening on {}", listener.local_addr()?);

    let router: Router = api::app(state, web);
    axum::serve(listener, router).await?;
    Ok(())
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
}
