//! `serve` command: parses CLI flags, boots the shared server, and waits for shutdown.

use carrel_rs::server::{self, StartOptions, StartOutcome};
use std::path::PathBuf;
use tracing::info;

#[cfg(test)]
pub(super) use carrel_rs::server::choose_library_root;

pub(super) struct ServeArgs {
    pub library: Option<PathBuf>,
    pub no_library: bool,
    pub port: u16,
    pub web_dir: Option<PathBuf>,
    pub no_browser: bool,
    pub lan: bool,
    pub lan_port: u16,
    pub lan_bind: String,
}

pub(super) async fn shutdown_signal() {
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

pub(super) async fn serve_command(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let ServeArgs {
        library,
        no_library,
        port,
        web_dir,
        no_browser,
        lan,
        lan_port,
        lan_bind,
    } = args;
    // A double-click should show only the app; Quit is in its menu. With
    // `--no-browser` the console is the only window, so it stays.
    if !no_browser {
        carrel_rs::procutil::close_own_console();
    }
    let outcome = server::start(StartOptions {
        library,
        no_library,
        port,
        web_dir,
        lan,
        lan_port,
        lan_bind,
        open_browser: !no_browser,
    })
    .await?;
    let handle = match outcome {
        StartOutcome::Running(handle) => handle,
        StartOutcome::AlreadyRunning { url } => {
            server::open_app_browser(&url, no_browser);
            return Ok(());
        }
    };
    let mut stopped = handle.shutdown_signal();
    tokio::select! {
        _ = shutdown_signal() => {}
        _ = stopped.wait_for(|requested| *requested) => {}
    }
    handle.shutdown().await?;
    Ok(())
}
