use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Method, Request, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;
use std::path::PathBuf;
use tower_http::services::{ServeDir, ServeFile};

#[derive(RustEmbed)]
#[folder = "web/dist"]
struct EmbeddedWeb;

pub fn service(web_dir: PathBuf) -> Router {
    let base = if !web_dir.as_os_str().is_empty() {
        let index = web_dir.join("index.html");
        Router::new().fallback_service(ServeDir::new(&web_dir).fallback(ServeFile::new(index)))
    } else {
        Router::new().fallback(serve_embedded)
    };
    base.layer(middleware::from_fn(static_headers))
}

async fn serve_embedded(request: Request<Body>) -> Response {
    let is_head = *request.method() == Method::HEAD;
    let raw = request.uri().path().trim_start_matches('/');
    if raw.contains("..") || raw.contains('\\') || raw.starts_with('.') {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let (served_path, asset) = if !raw.is_empty() {
        match EmbeddedWeb::get(raw) {
            Some(found) => (raw, found),
            None => match EmbeddedWeb::get("index.html") {
                Some(index) => ("index.html", index),
                None => return (StatusCode::NOT_FOUND, "web UI not built").into_response(),
            },
        }
    } else {
        match EmbeddedWeb::get("index.html") {
            Some(index) => ("index.html", index),
            None => return (StatusCode::NOT_FOUND, "web UI not built").into_response(),
        }
    };
    let bytes = asset.data.into_owned();
    let len = bytes.len();
    let body = if is_head {
        Body::empty()
    } else {
        Body::from(bytes)
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_for_path(served_path))
        .header(header::CONTENT_LENGTH, len.to_string())
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn mime_for_path(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

async fn static_headers(request: Request<Body>, next: Next) -> Response {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return (StatusCode::METHOD_NOT_ALLOWED, "method not allowed").into_response();
    }

    let immutable =
        request.uri().path().starts_with("/assets/") || request.uri().path().starts_with("/_nuxt/");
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use tower::ServiceExt;

    #[tokio::test]
    async fn embedded_spa_serves_index_fallback_assets_and_head() {
        let app = service(PathBuf::new());

        let root_res = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(root_res.status(), StatusCode::OK);
        assert_eq!(root_res.headers()[header::CACHE_CONTROL], "no-cache");
        assert_eq!(
            root_res.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        let root_body = to_bytes(root_res.into_body(), usize::MAX).await.unwrap();
        assert!(String::from_utf8_lossy(&root_body).contains("<html"));

        let spa_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/courses/some-course")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spa_res.status(), StatusCode::OK);
        assert_eq!(spa_res.headers()[header::CACHE_CONTROL], "no-cache");
        assert_eq!(
            to_bytes(spa_res.into_body(), usize::MAX).await.unwrap(),
            root_body
        );

        let asset_name = EmbeddedWeb::iter().find(|name| name.starts_with("assets/"));
        if let Some(asset_name) = asset_name {
            let asset_res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/{asset_name}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(asset_res.status(), StatusCode::OK);
            assert_eq!(
                asset_res.headers()[header::CACHE_CONTROL],
                "public, max-age=31536000, immutable"
            );
        }

        let head_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::HEAD)
                    .uri("/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(head_res.status(), StatusCode::OK);
        assert!(
            to_bytes(head_res.into_body(), usize::MAX)
                .await
                .unwrap()
                .is_empty()
        );

        let post_res = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post_res.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}
