//! The main process serves the built UI (spec 01 `api.serve_ui`): files by path, `index.html` for client routes,
//! JSON 404 for the API and unknown assets, and nothing when no UI directory is configured.
mod common;
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_server::http::router;
use common::{fixture, Fixture};
use std::sync::Arc;
use tower::ServiceExt;

async fn get(fx: &Fixture, method: Method, uri: &str) -> Response {
    let request = Request::builder().method(method).uri(uri).body(Body::empty()).unwrap();
    router(Arc::clone(&fx.state)).oneshot(request).await.unwrap()
}

async fn text(response: Response) -> String {
    String::from_utf8(to_bytes(response.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap()
}

fn ui_fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("bench-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<html>bench ui</html>").unwrap();
    std::fs::write(dir.join("assets/app.js"), "console.log(1)").unwrap();
    std::fs::write(dir.join("secret.txt"), "outside-not-served-by-name").unwrap();
    fixture(name, |config| config.ui_dir = Some(dir.clone()))
}

#[tokio::test]
async fn files_client_routes_and_errors() {
    let fx = ui_fixture("serving");
    let root = get(&fx, Method::GET, "/").await;
    assert_eq!(root.status(), StatusCode::OK);
    assert_eq!(root.headers()[header::CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(root.headers()[header::CACHE_CONTROL], "no-cache");
    assert_eq!(text(root).await, "<html>bench ui</html>");

    let asset = get(&fx, Method::GET, "/assets/app.js").await;
    assert_eq!(asset.headers()[header::CONTENT_TYPE], "text/javascript; charset=utf-8");
    assert!(asset.headers()[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));

    let route = get(&fx, Method::GET, "/simulation/live_mill").await;
    assert_eq!(text(route).await, "<html>bench ui</html>", "a client route falls back to index.html");

    let missing_asset = get(&fx, Method::GET, "/assets/missing.js").await;
    assert_eq!(missing_asset.status(), StatusCode::NOT_FOUND);
    let unknown_api = get(&fx, Method::GET, "/api/v1/nonsense").await;
    assert_eq!(unknown_api.status(), StatusCode::NOT_FOUND);
    assert!(text(unknown_api).await.contains("not_found"), "the API keeps its JSON error");
    let post = get(&fx, Method::POST, "/").await;
    assert_eq!(post.status(), StatusCode::NOT_FOUND);
    let traversal = get(&fx, Method::GET, "/..%2f..%2fetc/passwd").await;
    assert_ne!(text(traversal).await, "root", "a traversal never leaves the UI directory");
    let head = get(&fx, Method::HEAD, "/").await;
    assert_eq!(head.status(), StatusCode::OK);
    assert!(text(head).await.is_empty());
}

#[tokio::test]
async fn no_ui_directory_means_the_api_only() {
    let fx = fixture("noui", |_| {});
    assert_eq!(get(&fx, Method::GET, "/").await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn control_app_is_served_under_control_and_only_when_staged() {
    let dir = std::env::temp_dir().join(format!("bench-control-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<html>control</html>").unwrap();
    std::fs::write(dir.join("assets/x.js"), "1").unwrap();
    let staged = fixture("control-staged", |config| config.control_dir = Some(dir.clone()));
    for uri in ["/control", "/control/", "/control/?embed=1"] {
        let page = get(&staged, Method::GET, uri).await;
        assert_eq!(page.status(), StatusCode::OK, "{uri}");
        assert_eq!(page.headers()[header::X_FRAME_OPTIONS], "SAMEORIGIN");
        assert_eq!(text(page).await, "<html>control</html>");
    }
    assert_eq!(get(&staged, Method::GET, "/control/assets/x.js").await.status(), StatusCode::OK);
    assert_eq!(get(&staged, Method::GET, "/control/assets/none.js").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(get(&staged, Method::GET, "/control/..%2f..%2fetc/passwd").await.status(), StatusCode::NOT_FOUND);
    let bare = fixture("control-unstaged", |_| {});
    assert_eq!(get(&bare, Method::GET, "/control/").await.status(), StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(&dir);
}
