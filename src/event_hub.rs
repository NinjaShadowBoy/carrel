//! In-process SSE fan-out.

use std::{sync::Arc, time::Duration};
use tokio::sync::{broadcast, watch};

const CHANNEL_CAPACITY: usize = 1024;

#[derive(Clone, Debug)]
pub struct EventHub {
    tx: broadcast::Sender<String>,
    pings: broadcast::Sender<()>,
    shutdown: watch::Sender<bool>,
}

impl Default for EventHub {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(CHANNEL_CAPACITY);
        let (pings, _) = broadcast::channel(CHANNEL_CAPACITY);
        let (shutdown, _) = watch::channel(false);
        Self {
            tx,
            pings,
            shutdown,
        }
    }
}

impl EventHub {
    pub fn publish(&self, event: serde_json::Value) {
        let _ = self.tx.send(event.to_string());
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.tx.subscribe()
    }

    /// Manual heartbeat seam: tests call this instead of running a timer.
    pub fn ping(&self) {
        let _ = self.pings.send(());
    }

    pub fn subscribe_pings(&self) -> broadcast::Receiver<()> {
        self.pings.subscribe()
    }

    /// Signal all open SSE streams to terminate so graceful server shutdown
    /// completes immediately instead of waiting on long-lived connections.
    pub fn close(&self) {
        let _ = self.shutdown.send(true);
    }

    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    /// Spawn the 20 s heartbeat. Callers must be inside a Tokio runtime;
    /// `Default` never starts it so tests can stay timer-free.
    pub fn spawn_heartbeat(self: Arc<Self>, every: Duration) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(every);
            ticker.tick().await; // interval's first tick is immediate
            loop {
                ticker.tick().await;
                self.ping();
            }
        });
    }
}
