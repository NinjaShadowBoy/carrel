#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Tauri desktop shell for Carrel.
//!
//! Boots the existing Axum server in-process on an ephemeral loopback port and
//! points the native window at it. Serving the SPA from the same origin keeps
//! the security model (loopback `Origin` checks, cookies, SSE) unchanged; the
//! Tauri layer only supplies the desktop window, lifecycle, and packaging.
//!
//! Set `CARREL_LIBRARY` to open a specific library folder; otherwise the most
//! recent library is used, matching `carrel-rs serve`.

use carrel_rs::server::{self, StartOptions, StartOutcome};

fn main() {
    server::init_tracing();
    if let Err(error) = run() {
        tracing::error!(error = %error, "carrel desktop failed");
        eprintln!("carrel desktop failed: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let library = std::env::var_os("CARREL_LIBRARY").map(std::path::PathBuf::from);
    let outcome = runtime.block_on(server::start(StartOptions {
        library,
        port: 0,
        open_browser: false,
        ..StartOptions::default()
    }))?;
    let (url, handle) = match outcome {
        StartOutcome::Running(handle) => (handle.url().to_owned(), Some(handle)),
        StartOutcome::AlreadyRunning { url } => (url, None),
    };

    let mut stopped = handle.as_ref().map(|handle| handle.shutdown_signal());
    let context = tauri::generate_context!();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let target: tauri::Url = url.parse()?;
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(target))
                .title("Carrel")
                .inner_size(1280.0, 860.0)
                .min_inner_size(320.0, 480.0)
                .resizable(true)
                .build()?;
            if let Some(mut stopped) = stopped.take() {
                let app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = stopped.wait_for(|requested| *requested).await;
                    app.exit(0);
                });
            }
            Ok(())
        })
        .build(context)?;

    let code = app.run_return(|_app, _event| {});
    if let Some(handle) = handle {
        runtime.block_on(handle.shutdown())?;
    }
    runtime.shutdown_timeout(std::time::Duration::from_millis(500));
    std::process::exit(code);
}
