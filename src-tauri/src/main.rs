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
use std::sync::Arc;
use tokio::sync::Mutex;

fn main() {
    server::init_tracing();
    if let Err(error) = run() {
        tracing::error!(error = %error, "carrel desktop failed");
        eprintln!("carrel desktop failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(debug_assertions))]
fn auto_update_disabled() -> bool {
    std::env::var("CARREL_NO_AUTO_UPDATE")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

#[cfg(not(debug_assertions))]
fn spawn_updater_check(
    app: tauri::AppHandle,
    server_handle: Arc<Mutex<Option<server::ServerHandle>>>,
    runtime: tokio::runtime::Handle,
) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    use tauri_plugin_updater::UpdaterExt;

    if auto_update_disabled() {
        tracing::debug!("desktop auto-update check disabled via CARREL_NO_AUTO_UPDATE");
        return;
    }

    tauri::async_runtime::spawn(async move {
        // Let the main window settle and stay responsive during cold start.
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let updater = match app.updater() {
            Ok(updater) => updater,
            Err(error) => {
                tracing::debug!(error = %error, "desktop updater unavailable");
                return;
            }
        };
        let update = match updater.check().await {
            Ok(Some(update)) => update,
            Ok(None) => {
                tracing::debug!("desktop app is up to date");
                return;
            }
            Err(error) => {
                // Offline hosts or repos without a published latest.json are expected.
                tracing::debug!(error = %error, "desktop update check skipped");
                return;
            }
        };

        let next_version = update.version.clone();
        let current_version = update.current_version.clone();
        let prompt = format!(
            "Carrel v{next_version} is available (you are running v{current_version}).\n\nDownload, install, and restart now?"
        );
        let app_for_dialog = app.clone();
        app.dialog()
            .message(prompt)
            .kind(MessageDialogKind::Info)
            .title("Carrel Update Available")
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Install & Restart".to_owned(),
                "Later".to_owned(),
            ))
            .show(move |accepted| {
                if !accepted {
                    return;
                }
                let app_for_install = app_for_dialog.clone();
                let handle_for_install = Arc::clone(&server_handle);
                let rt_for_install = runtime.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = update.download_and_install(|_, _| {}, || {}).await {
                        tracing::warn!(error = %error, version = %next_version, "desktop update failed");
                        app_for_install
                            .dialog()
                            .message(format!(
                                "Could not install Carrel v{next_version}:\n\n{error}\n\nYou can also download it from Settings → Check for updates."
                            ))
                            .kind(MessageDialogKind::Warning)
                            .title("Carrel Update Failed")
                            .show(|_| {});
                        return;
                    }
                    // Release `.carrel.lock` cleanly before spawning the updated binary.
                    let maybe_handle = handle_for_install.lock().await.take();
                    if let Some(h) = maybe_handle
                        && let Err(error) = rt_for_install.spawn(h.shutdown()).await
                    {
                        tracing::warn!(error = %error, "server shutdown before restart failed");
                    }
                    app_for_install.restart();
                });
            });
    });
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
    let shared_handle = Arc::new(Mutex::new(handle));
    #[cfg(not(debug_assertions))]
    let updater_handle = Arc::clone(&shared_handle);
    #[cfg(not(debug_assertions))]
    let updater_rt = runtime.handle().clone();

    let context = tauri::generate_context!();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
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
            #[cfg(not(debug_assertions))]
            spawn_updater_check(app.handle().clone(), updater_handle, updater_rt);
            Ok(())
        })
        .build(context)?;

    let code = app.run_return(|_app, _event| {});
    let remaining = runtime.block_on(async { shared_handle.lock().await.take() });
    if let Some(handle) = remaining {
        runtime.block_on(handle.shutdown())?;
    }
    runtime.shutdown_timeout(std::time::Duration::from_millis(500));
    std::process::exit(code);
}
