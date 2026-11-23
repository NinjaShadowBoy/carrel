use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Request, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use std::path::PathBuf;
use tower_http::services::{ServeDir, ServeFile};

pub fn service(web_dir: PathBuf) -> Router {
    let index = web_dir.join("index.html");
    Router::new()
        .fallback_service(ServeDir::new(&web_dir).fallback(ServeFile::new(index)))
        .layer(middleware::from_fn(static_headers))
}

async fn static_headers(request: Request<Body>, next: Next) -> Response {
    if !matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) {
        return (StatusCode::METHOD_NOT_ALLOWED, "method not allowed").into_response();
    }

    let immutable = request.uri().path().starts_with("/assets/");
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if immutable {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    response
}
