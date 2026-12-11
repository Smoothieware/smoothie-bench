//! The one error shape of the API (spec 06 section 6.20): `{ code, message, details, request_id, docs }`.
//!
//! Handlers return [`ApiError`]; its response carries the body as an extension and the request-id middleware
//! ([`finish`]) serializes it with the request id. Errors made outside handlers (unknown route, wrong method,
//! extractor rejections) are converted to the same shape by [`finish`].
use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bench_types::api::ApiErrorBody;
use serde_json::{json, Value};

/// A failed request.
#[derive(Debug, Clone)]
pub struct ApiError {
    /// HTTP status.
    pub status: StatusCode,
    /// Stable code from spec 06 section 6.20.
    pub code: &'static str,
    /// For humans.
    pub message: String,
    /// Structured details (`null` when none).
    pub details: Value,
}

impl ApiError {
    /// An error without details.
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into(), details: Value::Null }
    }

    /// Adds details.
    #[must_use]
    pub fn with_details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    /// `404` with `code`.
    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, code, message)
    }

    /// `400 invalid_id`.
    pub fn invalid_id(id: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_id", format!("{id:?} is not a valid identifier"))
    }

    /// `422 validation_failed` with one violation.
    pub fn validation(pointer: &str, code: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed", message.clone())
            .with_details(json!({ "violations": [{ "pointer": pointer, "code": code, "message": message }] }))
    }

    /// `503 simulator_unavailable`.
    pub fn simulator_unavailable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "simulator_unavailable", message)
    }

    /// `500 internal_error`.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", message)
    }

    /// The body with `request_id`.
    #[must_use]
    pub fn body(&self, request_id: &str) -> ApiErrorBody {
        ApiErrorBody {
            code: self.code.to_owned(),
            message: self.message.clone(),
            details: self.details.clone(),
            request_id: request_id.to_owned(),
            docs: format!("/documentation/api/errors.md#{}", self.code),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = self.status.into_response();
        if matches!(
            self.code,
            "render_restarting" | "device_lost" | "workpiece_unavailable" | "too_many_requests"
        ) {
            response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        }
        if self.code == "tile_busy" {
            response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("0"));
        }
        response.extensions_mut().insert(self);
        response
    }
}

/// The code for an error response that no handler produced (router fallbacks and extractor rejections).
fn code_for(status: StatusCode) -> &'static str {
    match status.as_u16() {
        400 => "invalid_json",
        404 => "not_found",
        405 => "method_not_allowed",
        406 => "not_acceptable",
        413 => "payload_too_large",
        415 => "unsupported_media_type",
        422 => "invalid_field",
        503 => "simulator_unavailable",
        500..=599 => "internal_error",
        _ => "invalid_query",
    }
}

/// Most bytes of a framework error text kept as the message.
const MAX_MESSAGE_BYTES: usize = 4096;

/// Gives every non-2xx response the spec 06 error body carrying `request_id`.
pub async fn finish(response: Response, request_id: &str) -> Response {
    let status = response.status();
    if let Some(error) = response.extensions().get::<ApiError>().cloned() {
        return json_error(response, &error, request_id);
    }
    if !(status.is_client_error() || status.is_server_error()) {
        return response;
    }
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if is_json {
        return response;
    }
    let (parts, body) = response.into_parts();
    let text = to_bytes(body, MAX_MESSAGE_BYTES).await.map(|b| String::from_utf8_lossy(&b).into_owned());
    let message = match text {
        Ok(text) if !text.trim().is_empty() => text.trim().to_owned(),
        _ => status.canonical_reason().unwrap_or("request failed").to_owned(),
    };
    let error = ApiError::new(status, code_for(status), message);
    json_error(Response::from_parts(parts, Body::empty()), &error, request_id)
}

fn json_error(response: Response, error: &ApiError, request_id: &str) -> Response {
    let (mut parts, _) = response.into_parts();
    let bytes = serde_json::to_vec(&error.body(request_id)).unwrap_or_default();
    parts.status = error.status;
    parts.extensions.remove::<ApiError>();
    parts.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(bytes))
}
