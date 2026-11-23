// Source modules are included wholesale by #[path]; unused helpers are expected here.
#![allow(dead_code)]

#[path = "../src/api/mod.rs"]
mod api;
#[path = "../src/app.rs"]
mod app;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/fsutil.rs"]
mod fsutil;
#[path = "../src/library.rs"]
mod library;
#[path = "../src/model.rs"]
mod model;

mod support;

use axum::http::{HeaderMap, StatusCode};
use std::fmt;
use std::sync::{Arc, Mutex};
use support::*;
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;

#[derive(Clone, Default)]
struct RequestIdLayer {
    ids: Arc<Mutex<Vec<String>>>,
}

impl<S> Layer<S> for RequestIdLayer
where
    S: tracing::Subscriber,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        _id: &tracing::Id,
        _ctx: Context<'_, S>,
    ) {
        struct Collector(Arc<Mutex<Vec<String>>>);
        impl Visit for Collector {
            fn record_str(&mut self, field: &Field, value: &str) {
                if field.name() == "request_id" {
                    self.0
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .push(value.to_owned());
                }
            }

            fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
                if field.name() == "request_id" {
                    let value = format!("{value:?}");
                    self.0
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .push(value.trim_matches('"').to_owned());
                }
            }
        }
        attrs.record(&mut Collector(self.ids.clone()));
    }
}

async fn traced_get(uri: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, Vec<String>) {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let captured = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(RequestIdLayer {
        ids: captured.clone(),
    });
    let (status, _, response_headers) = request(&router, "GET", uri, headers, "")
        .with_subscriber(subscriber)
        .await;
    let ids = captured
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    (status, response_headers, ids)
}

fn is_fresh_id(value: &str) -> bool {
    value.len() == 12
        && value.starts_with("req-")
        && value[4..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[tokio::test]
async fn accepted_request_id_is_echoed_and_captured_in_the_span() {
    let (status, headers, ids) = traced_get("/api/app", &[("x-request-id", "req-cafe1234")]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("x-request-id").unwrap(), "req-cafe1234");
    assert!(
        ids.iter().any(|id| id == "req-cafe1234"),
        "captured: {ids:?}"
    );
}

#[tokio::test]
async fn invalid_request_id_is_generated_for_header_and_span() {
    let (status, headers, ids) = traced_get("/api/app", &[("x-request-id", "not valid!")]).await;
    assert_eq!(status, StatusCode::OK);
    let echoed = headers.get("x-request-id").unwrap().to_str().unwrap();
    assert!(is_fresh_id(echoed), "echoed: {echoed}");
    assert!(ids.iter().any(|id| id == echoed), "captured: {ids:?}");
}
