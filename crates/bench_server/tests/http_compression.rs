//! Negotiation and byte integrity on the normal versioned API.
mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_server::http::router;
use common::{api::bytes, fixture, snapshot, Fixture};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const STATE: &str = "/api/v1/sessions/live_mill/state";
const ORIGIN: &str = "http://localhost:33333";

async fn request(fx: &Fixture, path: &str, headers: &[(&str, &str)]) -> Response {
    let mut request = Request::builder().uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    router(Arc::clone(&fx.state)).oneshot(request.body(Body::empty()).unwrap()).await.unwrap()
}

fn decode(coding: Option<&str>, body: Vec<u8>) -> Vec<u8> {
    match coding {
        Some("zstd") => zstd::stream::decode_all(body.as_slice()).unwrap(),
        Some("gzip") => {
            let mut plain = Vec::new();
            flate2::read::GzDecoder::new(body.as_slice()).read_to_end(&mut plain).unwrap();
            plain
        }
        None => body,
        _ => panic!("unexpected content coding {coding:?}"),
    }
}

#[tokio::test]
async fn compresses_api_responses_using_quality_weights_and_safe_fallbacks() {
    let fx = fixture("encoding", |config| config.dev_origin = Some(ORIGIN.into()));
    fx.snapshots.send_replace(Some(Arc::new(snapshot(1, 4, 1024))));
    let identity = bytes(request(&fx, STATE, &[]).await).await;
    for (fields, wanted) in [
        (vec![], None),
        (vec![""], None),
        (vec!["gzip"], Some("gzip")),
        (vec!["Gzip, ZsTd"], Some("zstd")),
        (vec!["zstd;q=0.799, gzip;q=0.800"], Some("gzip")),
        (vec!["*;q=0.5", "zstd;q=0"], Some("gzip")),
        (vec!["gzip;q=1.000, zstd;q=0.001"], Some("gzip")),
        (vec!["gzip;q=1.01, zstd;q=0.5"], Some("zstd")),
        (vec!["gzip;q=0.5, identity;q=1"], None),
        (vec!["gzip;q=0, zstd;q=0, br"], None),
    ] {
        let mut headers = vec![("origin", ORIGIN)];
        headers.extend(fields.iter().map(|value| ("accept-encoding", *value)));
        let response = request(&fx, STATE, &headers).await;
        assert_eq!(response.status(), StatusCode::OK, "{fields:?}");
        assert_eq!(
            response.headers().get(header::CONTENT_ENCODING).and_then(|v| v.to_str().ok()),
            wanted,
            "{fields:?}"
        );
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN);
        for expected in ["origin", "accept-encoding"] {
            assert!(response.headers().get_all(header::VARY).iter().any(|v| {
                v.to_str().unwrap().split(',').any(|name| name.trim().eq_ignore_ascii_case(expected))
            }));
        }
        if wanted.is_some() {
            assert!(!response.headers().contains_key(header::CONTENT_LENGTH));
        }
        assert_eq!(decode(wanted, bytes(response).await), identity);
    }
    let rejected = request(&fx, STATE, &[("accept-encoding", "*;q=0"), ("origin", ORIGIN)]).await;
    assert_eq!(rejected.status(), StatusCode::NOT_ACCEPTABLE);
    assert_eq!(rejected.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN);
    let request_id = rejected.headers()["x-request-id"].clone();
    let body: serde_json::Value = serde_json::from_slice(&bytes(rejected).await).unwrap();
    assert_eq!(body["request_id"], request_id.to_str().unwrap());
    assert_eq!(body["code"], "not_acceptable");
}

#[tokio::test]
async fn compresses_exactly_at_512_bytes_and_keeps_stamped_error_bodies() {
    let fx = fixture("encoding-threshold", |_| {});
    fx.snapshots.send_replace(Some(Arc::new(snapshot(1, 0, 0))));
    let empty = format!("{STATE}?fields=x");
    let base = bytes(request(&fx, &empty, &[]).await).await.len() - 1;
    for (length, coding) in [(511, None), (512, Some("gzip"))] {
        let path = format!("{STATE}?fields={}", "x".repeat(length - base));
        let response = request(&fx, &path, &[("accept-encoding", "gzip")]).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response.headers().get(header::CONTENT_ENCODING).and_then(|v| v.to_str().ok()), coding);
        let request_id = response.headers()["x-request-id"].clone();
        let body = decode(coding, bytes(response).await);
        assert_eq!(body.len(), length);
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["request_id"], request_id.to_str().unwrap());
        assert_eq!(json["code"], "invalid_field");
    }
}

#[tokio::test]
async fn strong_revision_tags_remain_usable_after_an_encoding_offer() {
    let fx = fixture("encoding-revision", |_| {});
    let create = serde_json::json!({ "template_id": "mill_3axis_300", "id": "test", "name": "Mill", "create_board": false });
    let added = common::api::call(&fx, Method::POST, "/machines/from_template", Some(create), None).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let read = request(&fx, "/api/v1/machines/test", &[("accept-encoding", "gzip, zstd")]).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(read.headers()[header::ETAG], "\"rev-1\"");
    assert!(!read.headers().contains_key(header::CONTENT_ENCODING));
    assert!(bytes(read).await.len() > 512);
    let update = serde_json::json!({ "name": "Renamed" });
    let revision = common::api::call(&fx, Method::PATCH, "/machines/test", Some(update), Some(1)).await;
    assert_eq!(revision.status(), StatusCode::OK);
    assert_eq!(revision.headers()[header::ETAG], "\"rev-2\"");
}

struct Bench(Child);

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn executable_serves_compressed_get_and_a_bodyless_head_over_tcp() {
    let fx = fixture("encoding-tcp", |_| {});
    let mut bench = Bench(
        Command::new(env!("CARGO_BIN_EXE_smoothie-bench"))
            .args(["--port", "0", "--data-dir"])
            .arg(&fx.data_dir)
            .arg("--config")
            .arg(fx.data_dir.join("settings.toml"))
            .arg("--renderer-binary")
            .arg(fx.data_dir.join("no-renderer"))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let log = BufReader::new(bench.0.stderr.take().unwrap());
    let address = log
        .lines()
        .map_while(Result::ok)
        .find_map(|line| {
            let (_, text) = line.split_once("API listening on http://")?;
            Some(text.split_once(' ')?.0.to_owned())
        })
        .expect("bench listening on its assigned loopback port");
    let read = |method: &str, accept: &str| {
        let mut stream = TcpStream::connect(&address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(stream, "{method} /api/v1/machines/templates HTTP/1.0\r\nAccept-Encoding: {accept}\r\n\r\n")
            .unwrap();
        let mut wire = Vec::new();
        stream.read_to_end(&mut wire).unwrap();
        let split = wire.windows(4).position(|bytes| bytes == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&wire[..split]).to_ascii_lowercase();
        assert!(head.starts_with("http/1.0 200 "), "{head}");
        (head, wire[split + 4..].to_vec())
    };
    let (_, identity) = read("GET", "identity");
    let (headers, encoded) = read("GET", "zstd, gzip");
    assert!(headers.contains("\r\ncontent-encoding: zstd"), "{headers}");
    assert_eq!(decode(Some("zstd"), encoded), identity);
    let (headers, body) = read("HEAD", "zstd, gzip");
    assert!(headers.contains("\r\ncontent-encoding: zstd"), "{headers}");
    assert!(!headers.contains("\r\ncontent-length: 0"), "{headers}");
    assert!(body.is_empty());
}
