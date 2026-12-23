use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderValue, Method, Request, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use std::io::Read;
use std::path::PathBuf;
use tower_http::services::{ServeDir, ServeFile};

struct Asset {
    name: &'static str,
    start: usize,
    end: usize,
    len: usize,
}
include!(concat!(env!("OUT_DIR"), "/web.rs"));
static DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/web.bin"));

fn find_asset(name: &str) -> Option<&'static Asset> {
    ASSETS
        .binary_search_by_key(&name, |a| a.name)
        .ok()
        .map(|i| &ASSETS[i])
}

fn accepts_gzip(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|encoding| {
            let mut fields = encoding.split(';').map(str::trim);
            fields
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("gzip"))
                && fields.all(|param| {
                    param.split_once('=').is_some_and(|(key, value)| {
                        key.trim().eq_ignore_ascii_case("q")
                            && value
                                .trim()
                                .parse::<f32>()
                                .is_ok_and(|q| q > 0.0 && q <= 1.0)
                    })
                })
        })
}

pub fn service(web_dir: PathBuf) -> Router {
    let root = (!web_dir.as_os_str().is_empty()).then(|| web_dir.clone());
    let base = match &root {
        Some(dir) => {
            let index = dir.join("index.html");
            Router::new().fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
        }
        None => Router::new().fallback(serve_embedded),
    };
    base.layer(middleware::from_fn_with_state(
        WebRoot(root),
        reject_missing_files,
    ))
    .layer(middleware::from_fn(static_headers))
}

/// Where the SPA is served from: an explicit --web-dir, else the binary.
#[derive(Clone)]
struct WebRoot(Option<PathBuf>);

/// A request for a file the build did not emit (say /assets/app-1a2b.js) answers
/// 404. Answering the shell instead hands the browser an HTML document under a
/// JSON or JS URL: the parse error is swallowed by the caller and the feature
/// silently disappears, which is how the missing icon collections hid.
fn has_windows_drive_prefix(rel: &str) -> bool {
    let b = rel.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn is_safe_static_rel(rel: &str) -> bool {
    !rel.starts_with('/')
        && !rel.starts_with('\\')
        && !rel.contains('\\')
        && !rel.contains('\0')
        && !has_windows_drive_prefix(rel)
        && !rel
            .split('/')
            .any(|segment| segment == ".." || segment == ".")
}

fn web_dir_contains_file(dir: &std::path::Path, rel: &str) -> bool {
    if !is_safe_static_rel(rel) {
        return false;
    }
    let Ok(canon_dir) = dir.canonicalize() else {
        return false;
    };
    let candidate = dir.join(rel);
    let Ok(canon_file) = candidate.canonicalize() else {
        return false;
    };
    canon_file.starts_with(&canon_dir) && canon_file.is_file()
}

async fn reject_missing_files(
    State(root): State<WebRoot>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let rel = percent_encoding::percent_decode_str(path.trim_start_matches('/'))
        .decode_utf8()
        .ok();
    if let Some(rel) = rel {
        if !is_safe_static_rel(&rel) {
            let mut response = (StatusCode::NOT_FOUND, "not found").into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            return response;
        }
        if looks_like_file(&rel) {
            let present = match &root.0 {
                Some(dir) => web_dir_contains_file(dir, &rel),
                None => find_asset(&rel).is_some(),
            };
            if !present {
                tracing::warn!(path, "static file missing from the build");
                let mut response = (StatusCode::NOT_FOUND, "not found").into_response();
                response
                    .headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                return response;
            }
        }
    }
    next.run(request).await
}

/// A hash-route fallback has no extension; a file request does.
fn looks_like_file(rel: &str) -> bool {
    rel.rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'))
}

async fn serve_embedded(request: Request<Body>) -> Response {
    let is_head = *request.method() == Method::HEAD;
    let raw = request.uri().path().trim_start_matches('/');
    if raw.contains("..") || raw.contains('\\') || raw.starts_with('.') {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let Some(asset) = find_asset(raw).or_else(|| find_asset("index.html")) else {
        return (StatusCode::NOT_FOUND, "web UI not built").into_response();
    };
    let bytes = &DATA[asset.start..asset.end];
    let compressed = bytes.len() < asset.len;
    let gzip = compressed && accepts_gzip(request.headers());
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_for_path(asset.name))
        .header(
            header::CONTENT_LENGTH,
            if gzip { bytes.len() } else { asset.len },
        );
    if compressed {
        response = response.header(header::VARY, "Accept-Encoding");
    }
    if gzip {
        response = response.header(header::CONTENT_ENCODING, "gzip");
    }
    let body = if is_head {
        Body::empty()
    } else if compressed && !gzip {
        let mut decoded = Vec::with_capacity(asset.len);
        if flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut decoded)
            .is_err()
        {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        Body::from(decoded)
    } else {
        Body::from(bytes)
    };
    response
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
        "mp3" => "audio/mpeg",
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
    // Never let an error inherit the asset folder's one-year immutable rule.
    let cache = if !response.status().is_success() {
        "no-store"
    } else if immutable {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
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

        let asset_name = ASSETS
            .iter()
            .map(|a| a.name)
            .find(|name| name.starts_with("assets/"));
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

        let missing_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/assets/missing-0000.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_res.status(), StatusCode::NOT_FOUND);
        assert_eq!(missing_res.headers()[header::CACHE_CONTROL], "no-store");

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

    #[tokio::test]
    async fn negotiated_asset_roundtrips_and_respects_q_zero() {
        let app = service(PathBuf::new());
        let mut bodies = Vec::new();
        for (enc, gzip) in [("br, gzip", true), ("gzip;q=0, *", false)] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/")
                        .header(header::ACCEPT_ENCODING, enc)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.headers().contains_key(header::CONTENT_ENCODING),
                gzip
            );
            assert_eq!(response.headers()[header::VARY], "Accept-Encoding");
            let len = response.headers()[header::CONTENT_LENGTH]
                .to_str()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(bytes.len(), len);
            bodies.push(bytes);
        }
        let mut decoded = Vec::new();
        flate2::read::GzDecoder::new(&bodies[0][..])
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, bodies[1]);
    }

    #[tokio::test]
    async fn explicit_web_dir_rejects_missing_files_and_keeps_routes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>app</html>").unwrap();
        let app = service(dir.path().to_path_buf());

        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/assets/app-1a2b.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_eq!(missing.headers()[header::CACHE_CONTROL], "no-store");

        let route = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/courses/some-course")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(route.status(), StatusCode::OK);
        assert_eq!(route.headers()[header::CACHE_CONTROL], "no-cache");
    }

    #[tokio::test]
    async fn explicit_web_dir_blocks_encoded_absolute_and_traversal_paths() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>app</html>").unwrap();
        let app = service(dir.path().to_path_buf());

        for uri in [
            "/%2Fetc%2Fpasswd",
            "/%5Cetc%5Cpasswd",
            "/C:%5CWindows%5Cwin.ini",
            "/..%2Fsecret.txt",
        ] {
            let res = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::NOT_FOUND, "uri={uri}");
            assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        }
    }
}
