//! Public catalogue retrieval, caching and thumbnails.
mod common;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::response::Response;
use bench_design::CatalogueView;
use bench_server::http::router;
use common::api::{bytes, error};
use common::{fixture, Fixture};
use tower::ServiceExt as _;

async fn get(fixture: &Fixture, path: &str, tag: Option<&str>) -> Response {
    let mut request =
        Request::builder().uri(format!("/api/v1/design/catalogue{path}")).header(header::HOST, "127.0.0.1");
    if let Some(tag) = tag {
        request = request.header(header::IF_NONE_MATCH, tag);
    }
    router(fixture.state.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap()
}

#[tokio::test]
async fn catalogue_revalidates_both_the_json_and_its_thumbnail() {
    let fixture = fixture("catalogue_get", |_| {});
    let response = get(&fixture, "", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    let catalogue: CatalogueView = serde_json::from_slice(&bytes(response).await).unwrap();
    assert!(catalogue.warnings.is_empty());
    assert!(catalogue.entries.iter().any(|entry| entry.id == "spindle_trim_router"));
    let request = format!("\"different\", {}", tag.trim_start_matches("W/"));
    let unchanged = get(&fixture, "", Some(&request)).await;
    assert_eq!(unchanged.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(unchanged.headers()[header::ETAG], tag);
    assert_eq!(unchanged.headers()[header::VARY], "Accept-Encoding");
    assert!(bytes(unchanged).await.is_empty());

    let path = "/assets/spindle_trim_router";
    let image = get(&fixture, path, None).await;
    assert_eq!(image.status(), StatusCode::OK);
    assert_eq!(image.headers()[header::CONTENT_TYPE], "image/png");
    assert!(bytes(image).await.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(get(&fixture, path, Some("*")).await.status(), StatusCode::NOT_MODIFIED);
    error(get(&fixture, "/assets/unknown", None).await, StatusCode::NOT_FOUND, "catalogue_asset_not_found")
        .await;
}
