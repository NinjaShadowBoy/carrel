//! `GET /api/events` — live SSE stream over the injected EventHub.

use crate::api::event_hub::EventHub;
use axum::{
    body::{Body, Bytes},
    extract::Extension,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use tokio_stream::{
    StreamExt,
    wrappers::{BroadcastStream, errors::BroadcastStreamRecvError},
};

pub async fn stream(Extension(hub): Extension<Arc<EventHub>>) -> Response {
    let events = BroadcastStream::new(hub.subscribe()).filter_map(|received| {
        // A lagged subscriber skips stale frames rather than breaking the stream.
        received.ok().map(|payload| {
            Ok::<Bytes, BroadcastStreamRecvError>(Bytes::from(format!("data: {payload}\n\n")))
        })
    });
    let connected = tokio_stream::iter([Ok::<Bytes, BroadcastStreamRecvError>(
        Bytes::from_static(b": connected\n\n"),
    )]);
    let mut response = Body::from_stream(connected.chain(events)).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}
