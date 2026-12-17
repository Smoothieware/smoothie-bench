//! Serves the built UI (`ui/dist`) from the main process (spec 01 `api.serve_ui`, plan 07): a file under the
//! UI directory by its path, otherwise `index.html` for a path without an extension so client-side routes
//! survive a reload. Paths under `/api` and unknown assets stay 404 JSON errors.
use super::error::ApiError;
use super::Shared;
use axum::extract::State;
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use std::path::{Component, Path, PathBuf};

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The file a request path names inside `root`, or `None` for an unsafe or empty path.
fn resolve(root: &Path, request_path: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for component in Path::new(request_path.trim_start_matches('/')).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(path)
}

/// The router fallback: the UI when one is configured, else the usual 404.
pub async fn serve(State(state): State<Shared>, method: Method, uri: Uri) -> Response {
    let not_found = || ApiError::not_found("not_found", "no such route").into_response();
    let path = uri.path();
    if path == "/control" || path.starts_with("/control/") {
        return serve_control(&state, &method, &path["/control".len()..]).await;
    }
    let Some(root) = state.config.ui_dir.as_ref() else { return not_found() };
    if path == "/api" || path.starts_with("/api/") || !matches!(method, Method::GET | Method::HEAD) {
        return not_found();
    }
    let Some(mut file) = resolve(root, path) else { return not_found() };
    if !tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_file()) {
        if Path::new(path).extension().is_some() {
            return not_found();
        }
        file = root.join("index.html");
    }
    // A HEAD request only needs to know the file exists: do not read it.
    let bytes = if method == Method::HEAD {
        if !tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_file()) {
            return not_found();
        }
        Vec::new()
    } else {
        let Ok(bytes) = tokio::fs::read(&file).await else { return not_found() };
        bytes
    };
    let cache = if path.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&file)));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    response
}

/// `/control/*`: the staged smoothie-control web app (a file by path, `index.html` for `/control/` itself).
/// The page is embedded by the workshop, so it is served same-origin and with a strict frame policy.
async fn serve_control(state: &Shared, method: &Method, inner: &str) -> Response {
    let not_found = || ApiError::not_found("control_not_staged", "the smoothie-control web build is not staged (run tools/stage_control.sh)").into_response();
    let Some(root) = state.config.control_dir.as_ref() else { return not_found() };
    if !matches!(*method, Method::GET | Method::HEAD) {
        return not_found();
    }
    let Some(mut file) = resolve(root, inner) else { return not_found() };
    if inner.is_empty() || inner.ends_with('/') || tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_dir()) {
        file = root.join(inner.trim_start_matches('/')).join("index.html");
    }
    let bytes = if *method == Method::HEAD {
        if !tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_file()) {
            return not_found();
        }
        Vec::new()
    } else {
        let Ok(bytes) = tokio::fs::read(&file).await else { return not_found() };
        bytes
    };
    let cache = if inner.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&file)));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    response
}
