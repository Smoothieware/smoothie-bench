//! Calling the router in process.
use super::Fixture;
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_server::http::router;
use bench_types::api::ApiErrorBody;
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

pub async fn call(
    fx: &Fixture,
    method: Method,
    uri: &str,
    body: Option<Value>,
    revision: Option<u64>,
) -> Response {
    let mut request = Request::builder().method(method).uri(format!("/api/v1{uri}"));
    if let Some(revision) = revision {
        request = request.header(header::IF_MATCH, format!("\"rev-{revision}\""));
    }
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let body = body.map_or_else(Body::empty, |v| Body::from(v.to_string()));
    router(Arc::clone(&fx.state)).oneshot(request.body(body).unwrap()).await.unwrap()
}

pub async fn bytes(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), 1 << 24).await.unwrap().to_vec()
}

pub async fn error(response: Response, status: StatusCode, code: &str) -> ApiErrorBody {
    let got = response.status();
    let body: ApiErrorBody = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!((got, body.code.as_str()), (status, code), "{body:?}");
    body
}
