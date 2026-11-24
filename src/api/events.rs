//! `GET /api/events` — live SSE stream over the injected EventHub.

use crate::api::event_hub::EventHub;
use crate::api::jobs::JobStore;
use crate::api::listener::RequestTrust;
use crate::api::remote_domain::RemoteState;
use axum::{
    body::{Body, Bytes},
    extract::Extension,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use std::{convert::Infallible, sync::Arc};
use tokio_stream::{
    StreamExt,
    wrappers::{BroadcastStream, errors::BroadcastStreamRecvError},
};

const DEVICE_COOKIE: &str = "carrel_device";

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value.trim()))
}

/// Go's `guestSees`: course changes, plus only that guest's own tasks.
fn guest_sees(event: &Value, learner: &str, store: &JobStore) -> bool {
    match event.get("type").and_then(Value::as_str) {
        Some("changed") => true,
        Some("job") => {
            event
                .get("job")
                .and_then(|job| job.get("params"))
                .and_then(|params| params.get("learner"))
                .and_then(Value::as_str)
                == Some(learner)
        }
        Some("job.log") => event
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| store.get(id))
            .is_some_and(|job| job.params.get("learner").and_then(Value::as_str) == Some(learner)),
        _ => false,
    }
}

pub async fn stream(
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(store): Extension<JobStore>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Response {
    // Resolve the caller once, at open: revocation only cuts off future ticks.
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let caller = cookie_value(&headers, DEVICE_COOKIE)
        .and_then(|cookie| remote.authenticate(cookie, client_ip));
    let learner = caller
        .as_ref()
        .filter(|device| device.is_guest())
        .and_then(|device| device.learner.clone());
    let device_id = caller.as_ref().map(|device| device.id.clone());

    let ping_remote = remote.clone();
    let ping_device = device_id.clone();
    // `None` as an item ends the stream on the tick a device is revoked.
    let pings = BroadcastStream::new(hub.subscribe_pings()).filter_map(
        move |received: Result<(), BroadcastStreamRecvError>| match received {
            Ok(()) => {
                if let Some(id) = ping_device.as_deref()
                    && !ping_remote.has_device(id)
                {
                    Some(None)
                } else {
                    Some(Some(Bytes::from_static(b": ping\n\n")))
                }
            }
            Err(_) => None,
        },
    );

    let events = BroadcastStream::new(hub.subscribe()).filter_map(
        move |received: Result<String, BroadcastStreamRecvError>| {
            let Ok(payload) = received else {
                // A lagging subscriber skips stale frames rather than breaking.
                return None;
            };
            if let Some(learner) = learner.as_deref() {
                let Ok(event) = serde_json::from_str::<Value>(&payload) else {
                    return None;
                };
                if !guest_sees(&event, learner, &store) {
                    return None;
                }
            }
            Some(Some(Bytes::from(format!("data: {payload}\n\n"))))
        },
    );

    let connected = tokio_stream::once(Some(Bytes::from_static(b": connected\n\n")));
    let frames = connected
        .chain(pings.merge(events))
        .take_while(|frame| frame.is_some())
        .filter_map(|frame| frame)
        .map(Ok::<Bytes, Infallible>);

    let mut response = Body::from_stream(frames).into_response();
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
