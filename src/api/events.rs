//! `GET /api/events` — live SSE stream over the injected EventHub.

use crate::api::event_hub::EventHub;
use crate::api::http_util::{DEVICE_COOKIE, cookie_value};
use crate::api::listener::RequestTrust;
use crate::remote::RemoteState;
use axum::{
    body::{Body, Bytes},
    extract::Extension,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use std::{convert::Infallible, sync::Arc};
use tokio_stream::{
    StreamExt,
    wrappers::{BroadcastStream, WatchStream, errors::BroadcastStreamRecvError},
};

pub async fn stream(
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Response {
    // Resolve the caller once, at open: revocation only cuts off future ticks.
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let caller = cookie_value(&headers, DEVICE_COOKIE)
        .and_then(|cookie| remote.authenticate(&cookie, client_ip));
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
                    Some(Some(Bytes::from_static(b"event: ping\ndata: {}\n\n")))
                }
            }
            Err(_) => None,
        },
    );

    let events = BroadcastStream::new(hub.subscribe()).filter_map(
        move |received: Result<String, BroadcastStreamRecvError>| match received {
            Ok(payload) => Some(Some(Bytes::from(format!("data: {payload}\n\n")))),
            Err(BroadcastStreamRecvError::Lagged(skipped)) => {
                tracing::debug!(skipped, "SSE subscriber lagged; emitting resync frame");
                Some(Some(Bytes::from_static(
                    b"event: resync\ndata: {\"type\":\"resync\"}\n\n",
                )))
            }
        },
    );

    let shutdown = WatchStream::new(hub.subscribe_shutdown())
        .filter_map(|closed| if closed { Some(None) } else { None });

    let connected = tokio_stream::once(Some(Bytes::from_static(b": connected\n\n")));
    let frames = connected
        .chain(pings.merge(events).merge(shutdown))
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
