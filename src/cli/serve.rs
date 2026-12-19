//! HTTP server startup, instance locking, startup recovery, and graceful shutdown.

use axum::{Router, middleware};
use carrel_rs::{
    agent, analytics, api, app, config, fsutil, jobs, library, lock, pdf, remote, sandbox,
    telemetry, visual,
};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

/// Open the app page unless `--no-browser` was passed. On failure the URL is
/// logged so it can still be opened by hand.
pub(super) fn open_app_browser(url: &str, no_browser: bool) {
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
pub(super) async fn carrel_answering(port: u16) -> bool {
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
pub(super) struct AsyncJobExecutor(Arc<jobs::JobRuntime>);

impl api::jobs::JobExecutor for AsyncJobExecutor {
    fn enqueue(&self, job: api::jobs::Job) -> api::jobs::Job {
        self.0.clone().enqueue_async(job)
    }
}

pub(super) fn provider_detector() -> app::InfoDetector {
    Arc::new(|force| {
        let providers = agent::detect::detect(force);
        serde_json::to_value(providers).unwrap_or_else(|_| serde_json::json!([]))
    })
}

pub(super) fn tools_detector() -> app::InfoDetector {
    use sandbox::SandboxRuntime as _;
    Arc::new(|force| {
        let (d2, pdf, sb) = if force {
            std::thread::scope(|scope| {
                let d2 = scope.spawn(|| visual::detect_d2(true));
                let pdf = scope.spawn(|| pdf::detect_pdf_tool(true));
                let sb = scope.spawn(|| sandbox::OciRuntime.detect(true));
                (
                    d2.join().unwrap_or_default(),
                    pdf.join().unwrap_or_default(),
                    sb.join()
                        .unwrap_or_else(|_| sandbox::SandboxStatus::unavailable()),
                )
            })
        } else {
            (
                visual::detect_d2(false),
                pdf::detect_pdf_tool(false),
                sandbox::OciRuntime.detect(false),
            )
        };
        serde_json::json!({
            "d2": d2,
            "pdf": pdf,
            "sandbox": sb,
        })
    })
}

/// `None` means boot with no library, matching Go's nil `App.lib`.
pub(super) fn choose_library_root_opt(
    explicit: Option<PathBuf>,
    recent: &[String],
) -> Option<PathBuf> {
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
pub(super) fn choose_library_root(
    explicit: Option<PathBuf>,
    recent: &[String],
) -> Result<PathBuf, String> {
    choose_library_root_opt(explicit, recent)
        .ok_or_else(|| "no library configured: pass --library or set a recent library".to_owned())
}

pub(super) fn web_dir(explicit: Option<PathBuf>) -> PathBuf {
    explicit.unwrap_or_default()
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

/// Run crash recovery (stale temp cleanup) only after this instance holds its
/// exclusive library lock and has bound its port. Returns a held `ConfigLock`
/// when this process is the sole config-dir holder.
pub(super) fn run_startup_recovery(
    cfg_dir: &Path,
    library_root: Option<&Path>,
) -> Option<lock::ConfigLock> {
    let cfg_lock = lock::ConfigLock::try_acquire(cfg_dir);
    if cfg_lock.is_some() {
        let cleaned_cfg = fsutil::cleanup_stale_temps(cfg_dir);
        let cleaned_chat = carrel_rs::api::chat::cleanup_stale_chat_dirs(
            cfg_dir,
            std::time::Duration::from_secs(7 * 24 * 3600),
        );
        if cleaned_cfg > 0 || cleaned_chat > 0 {
            info!(
                stale_temps = cleaned_cfg,
                stale_chat_dirs = cleaned_chat,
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
        if cleaned_lib > 0 {
            info!(
                library = %root.display(),
                stale_temps = cleaned_lib,
                "startup library recovery complete"
            );
        }
    }
    cfg_lock
}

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

pub(super) async fn serve_command(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let ServeArgs {
        library,
        no_library,
        port,
        web_dir: explicit_web_dir,
        no_browser,
        lan,
        lan_port,
        lan_bind,
    } = args;
    if fsutil::is_low_integrity_process() {
        warn!(
            "running at Windows Low Integrity Level (inherited from a sandboxed folder); browser launch and writes outside the folder may be blocked — run `icacls <exe> /setintegritylevel Medium` or rebuild via scripts/build.ps1"
        );
    }
    let cfg_dir = config::config_dir();
    let explicit_library = library.is_some() || no_library;
    let library_root = if no_library {
        None
    } else {
        choose_library_root_opt(library, &config::Config::load().recent_libraries)
    };
    let state = match &library_root {
        Some(root) => app::AppState::new(root, env!("CARGO_PKG_VERSION"))?,
        None => app::AppState::new_without_library(env!("CARGO_PKG_VERSION")),
    }
    .with_detectors(provider_detector())
    .with_tools_detector(tools_detector())
    .with_sandbox(Arc::new(sandbox::OciRuntime));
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
    let (listener, actual_port) = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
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
            let (listener, chosen) = api::listener::bind_loopback_with_fallback(port).await?;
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
    let store = api::jobs::JobStore::open(config::config_dir().join("jobs").join("store.json"));
    let analytics_store = analytics::AnalyticsStore::new(config::config_dir().join("jobs"));
    if let Err(error) = analytics::startup_backfill(&analytics_store, &store.list()) {
        tracing::warn!(error = %error, "analytics backfill failed");
    }
    let provider: Arc<dyn jobs::ProviderCli> = Arc::new(jobs::CliProvider::default());
    let runtime = Arc::new(
        jobs::JobRuntime::new(state.clone(), store.clone(), events.clone(), provider)
            .with_tool_installer(Arc::new(jobs::LiveToolInstaller))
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
    .layer(axum::Extension(
        Arc::new(agent::detect::RealSignInLauncher) as Arc<dyn agent::detect::SignInLauncher>
    ))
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
    let watch_events = events.clone();
    let shutdown_events = events;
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

    drop(shutdown_rx);

    // Opening runs off-thread so a slow shell hand-off (or a modal
    // "how do you want to open this?" dialog) cannot delay the server.
    let browser_url = local_url.clone();
    tokio::task::spawn_blocking(move || open_app_browser(&browser_url, no_browser));
    axum::serve(
        listener,
        owner.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        // Close open SSE streams immediately so graceful shutdown does not hang.
        shutdown_events.close();
    })
    .await?;

    let _ = shutdown_tx.send(true);
    remote.sync_controller(Some(false));
    state.release_lock();
    info!("carrel shut down cleanly");
    Ok(())
}
