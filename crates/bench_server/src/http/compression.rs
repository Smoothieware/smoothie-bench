//! Transport policy for the bench API. Encoders stream through tower-http.
use super::error::{self, ApiError};
use axum::body::{Body, HttpBody};
use axum::extract::Request;
use axum::http::{header, Extensions, HeaderMap, HeaderValue, Method, StatusCode, Version};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::convert::Infallible;
use tower::{service_fn, Layer, ServiceExt};
use tower_http::compression::CompressionLayer;

const MIN_BYTES: u64 = 512;

/// Mark a byte-for-byte download that uses a generic media type.
#[derive(Clone, Copy)]
pub(super) struct UnencodedDownload;

/// The handler understands weak revalidation across content codings.
#[derive(Clone, Copy)]
pub(super) struct Revalidatable;

/// Accept a current workpiece validator returned for any content coding.
pub(super) fn cached_tag(headers: &HeaderMap, current: &HeaderValue) -> Option<HeaderValue> {
    for field in headers.get_all(header::IF_NONE_MATCH) {
        let Ok(value) = field.to_str() else { continue };
        // A quoted opaque tag may itself contain a comma.
        let mut quoted = false;
        let tags = value.split(|ch| {
            if ch == '"' {
                quoted = !quoted;
            }
            ch == ',' && !quoted
        });
        for tag in tags.map(str::trim) {
            if tag == "*" {
                return Some(current.clone());
            }
            if tag.strip_prefix("W/").unwrap_or(tag).as_bytes() == current.as_bytes() {
                return HeaderValue::from_str(tag).ok();
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Coding {
    Zstd,
    Gzip,
    Identity,
}

/// Missing/empty headers retain identity. An explicit coding wins over a wildcard
/// for that coding. Give zstd the tie among compressed choices.
fn negotiate(fields: &[HeaderValue]) -> Option<Coding> {
    let (mut zstd, mut gzip, mut identity, mut wildcard) = (None, None, None, None);
    for field in fields {
        let Ok(value) = field.to_str() else { continue };
        for item in value.split(',') {
            let (name, quality) = match item.split_once(';') {
                Some((name, parameter)) => {
                    let Some(quality) = quality(parameter.trim()) else { continue };
                    (name.trim(), quality)
                }
                None => (item.trim(), 1000),
            };
            let known = if name.eq_ignore_ascii_case("zstd") {
                &mut zstd
            } else if name.eq_ignore_ascii_case("gzip") || name.eq_ignore_ascii_case("x-gzip") {
                &mut gzip
            } else if name.eq_ignore_ascii_case("identity") {
                &mut identity
            } else if name == "*" {
                &mut wildcard
            } else {
                continue;
            };
            *known = Some(known.unwrap_or(0).max(quality));
        }
    }
    let zstd = zstd.or(wildcard).unwrap_or(0);
    let gzip = gzip.or(wildcard).unwrap_or(0);
    let identity_quality = identity.unwrap_or(0);
    if zstd > 0 && zstd >= gzip && zstd >= identity_quality {
        Some(Coding::Zstd)
    } else if gzip > 0 && gzip >= identity_quality {
        Some(Coding::Gzip)
    } else if identity.or(wildcard) != Some(0) {
        Some(Coding::Identity)
    } else {
        None
    }
}

fn quality(parameter: &str) -> Option<u16> {
    let (name, value) = parameter.split_once('=')?;
    if !name.eq_ignore_ascii_case("q") {
        return None;
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if fraction.len() > 3 || !fraction.bytes().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    match (whole, fraction.trim_end_matches('0')) {
        ("0", "") => Some(0),
        ("0", _) => Some(fraction.parse::<u16>().ok()? * 10u16.pow(3 - u32::try_from(fraction.len()).ok()?)),
        ("1", "") => Some(1000),
        _ => None,
    }
}

fn eligible(response: &Response, size: u64) -> bool {
    let headers = response.headers();
    if size < MIN_BYTES
        || response.status() == StatusCode::PARTIAL_CONTENT
        || headers.contains_key(header::CONTENT_RANGE)
        || response.extensions().get::<UnencodedDownload>().is_some()
        || (headers.contains_key(header::ETAG) && response.extensions().get::<Revalidatable>().is_none())
    {
        // Strong validators used by conditional writes must keep their original bytes.
        return false;
    }
    let media = headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or_default();
    let media = media.split(';').next().unwrap_or_default().trim();
    !media.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"))
        && !media.get(..10).is_some_and(|prefix| prefix.eq_ignore_ascii_case("multipart/"))
        && !media.eq_ignore_ascii_case("text/event-stream")
}

fn vary(headers: &mut HeaderMap) {
    if !headers.get_all(header::VARY).iter().filter_map(|value| value.to_str().ok()).any(|field| {
        field
            .split(',')
            .map(str::trim)
            .any(|name| name == "*" || name.eq_ignore_ascii_case("accept-encoding"))
    }) {
        headers.append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    }
}

pub(super) async fn apply(request: Request, next: Next) -> Response {
    let is_read = matches!(*request.method(), Method::GET | Method::HEAD);
    let accepted = request.headers().get_all(header::ACCEPT_ENCODING).iter().cloned().collect::<Vec<_>>();
    let mut response = next.run(request).await;
    let status = response.status();
    if status == StatusCode::NOT_MODIFIED {
        if response.extensions().get::<Revalidatable>().is_some() {
            vary(response.headers_mut());
        }
        return response;
    }
    if status.is_informational()
        || matches!(status, StatusCode::NO_CONTENT | StatusCode::RESET_CONTENT)
        || response.headers().contains_key(header::CONTENT_ENCODING)
    {
        return response;
    }
    let size = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| response.body().size_hint().lower());
    if !eligible(&response, size) {
        return response;
    }
    vary(response.headers_mut());
    let coding = match negotiate(&accepted) {
        Some(Coding::Zstd) => "zstd",
        Some(Coding::Gzip) => "gzip",
        None if is_read && status.is_success() => return not_acceptable(response).await,
        Some(Coding::Identity) | None => return response,
    };

    if let Some(tag) = response.headers().get(header::ETAG).and_then(|value| value.to_str().ok()) {
        if !tag.starts_with("W/") {
            if let Ok(weak) = HeaderValue::from_str(&format!("W/{tag}")) {
                response.headers_mut().insert(header::ETAG, weak);
            }
        }
    }
    let mut selected = Request::new(response);
    selected.headers_mut().insert(header::ACCEPT_ENCODING, HeaderValue::from_static(coding));
    let compression = CompressionLayer::new()
        .compress_when(|_: StatusCode, _: Version, _: &HeaderMap, _: &Extensions| true);
    let service = compression.layer(service_fn(|request: Request<Response>| async move {
        Ok::<_, Infallible>(request.into_body())
    }));
    let response = service.oneshot(selected).await.unwrap_or_else(|impossible| match impossible {});
    let (parts, body) = response.into_parts();
    Response::from_parts(parts, Body::new(body))
}

async fn not_acceptable(original: Response) -> Response {
    let error = ApiError::new(StatusCode::NOT_ACCEPTABLE, "not_acceptable", "no acceptable content coding");
    let request_id = original.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or_default();
    let mut response = error::finish(error.into_response(), request_id).await;
    for (name, value) in original.headers() {
        if name == "x-request-id"
            || name == "x-bench-api-version"
            || name == header::VARY
            || name.as_str().starts_with("access-control-")
        {
            response.headers_mut().append(name, value.clone());
        }
    }
    vary(response.headers_mut());
    response
}
