//! Real phone/LAN listener lifecycle behind `ListenerController`.
//!
//! Binding is synchronous (like Go's `net.Listen`) so `status()` in the same
//! PUT sees the new listener; serving runs in a Tokio task with a shutdown
//! channel. Routers come from a factory so each bind can re-apply its gate.

use super::{ListenerController, listen_host};
use axum::Router;
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{sync::oneshot, task::JoinHandle};
use tracing::warn;

#[allow(dead_code)] // Wave E wires the live listener into main.
type RouterFactory = Arc<dyn Fn() -> Router + Send + Sync>;

#[allow(dead_code)] // Wave E wires the live listener into main.
#[derive(Debug, Default)]
struct State {
    generation: u64,
    running: bool,
    port: u16,
    bind: String,
    address: Option<String>,
    error: Option<String>,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

/// Serves a cloned or freshly built router on the phone/LAN port.
#[allow(dead_code)] // Wave E wires the live listener into main.
pub struct LiveListenerController {
    factory: RouterFactory,
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for LiveListenerController {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LiveListenerController")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[allow(dead_code)] // Wave E wires the live listener into main.
impl LiveListenerController {
    /// Production constructor: one shared, cloned router per restart.
    pub fn new(router: Router) -> Self {
        Self::with_factory(move || router.clone())
    }

    /// Rebuild the router on each bind (e.g. to re-apply the LAN gate).
    pub fn with_factory<F>(factory: F) -> Self
    where
        F: Fn() -> Router + Send + Sync + 'static,
    {
        Self {
            factory: Arc::new(factory),
            state: Arc::new(Mutex::new(State::default())),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn stop_locked(&self, state: &mut State) -> bool {
        let had_listener = state.running || state.shutdown.is_some() || state.task.is_some();
        state.running = false;
        state.address = None;
        if let Some(shutdown) = state.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(task) = state.task.take() {
            // SSE streams never finish on their own: close them after Go's 2s.
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(2)).await;
                task.abort();
            });
        }
        had_listener
    }
}

impl ListenerController for LiveListenerController {
    fn start(&self, port: u16, bind: &str) {
        let mut state = self.lock();
        if state.running && (state.port == port || port == 0) && state.bind == bind {
            return;
        }
        state.generation += 1;
        let generation = state.generation;
        let had_listener = self.stop_locked(&mut state);

        let target = format!("{}:{}", listen_host(bind), port);
        // After stop_locked(), the previous accept task may need a few milliseconds
        // to release the socket before rebinding the same port.
        let std_listener = if had_listener && port != 0 {
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            loop {
                match std::net::TcpListener::bind(&target) {
                    Ok(listener) => break Ok(listener),
                    Err(error)
                        if error.kind() == std::io::ErrorKind::AddrInUse
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    Err(error) => break Err(error),
                }
            }
        } else {
            std::net::TcpListener::bind(&target)
        };
        let std_listener = match std_listener {
            Ok(listener) => listener,
            Err(error) => {
                state.error = Some(format!("cannot listen on {target}: {error}"));
                return;
            }
        };
        if let Err(error) = std_listener.set_nonblocking(true) {
            state.error = Some(format!("cannot listen on {target}: {error}"));
            return;
        }
        let listener = match tokio::net::TcpListener::from_std(std_listener) {
            Ok(listener) => listener,
            Err(error) => {
                state.error = Some(format!("cannot listen on {target}: {error}"));
                return;
            }
        };
        let port = listener
            .local_addr()
            .map(|addr| addr.port())
            .unwrap_or(port);
        let router = (self.factory)();
        let (shutdown, receiver) = oneshot::channel::<()>();
        let state_arc = self.state.clone();
        let task = tokio::spawn(async move {
            let served = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async {
                let _ = receiver.await;
            })
            .await;
            if let Some(error) = served.as_ref().err() {
                warn!(error = %error, "phone listener stopped");
            }
            let mut state = state_arc.lock().unwrap_or_else(|error| error.into_inner());
            if state.generation == generation {
                state.running = false;
                state.address = None;
                if let Err(error) = served {
                    state.error = Some(error.to_string());
                }
            }
        });
        state.running = true;
        state.port = port;
        state.bind = bind.to_owned();
        state.address = Some(format!("{}:{port}", listen_host(bind)));
        state.error = None;
        state.shutdown = Some(shutdown);
        state.task = Some(task);
    }

    fn stop(&self) {
        let mut state = self.lock();
        state.generation += 1;
        self.stop_locked(&mut state);
    }

    fn running(&self) -> bool {
        self.lock().running
    }

    fn address(&self) -> Option<String> {
        self.lock().address.clone()
    }

    fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }
}
