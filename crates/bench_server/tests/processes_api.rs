//! `GET /processes`, restart refusals and `GET /setup_status` (spec 06 sections 6.4 and 6.7).
mod common;

use axum::http::{Method, StatusCode};
use common::api::{bytes, call, error};
use common::fixture;
use serde_json::{json, Value};

async fn body(response: axum::response::Response) -> Value {
    serde_json::from_slice(&bytes(response).await).unwrap()
}

#[tokio::test]
async fn processes_and_setup_status_describe_the_bench() {
    let fx = fixture("processes", |_| {});
    let addresses = body(call(&fx, Method::GET, "/bind_addresses", None, None).await).await;
    assert_eq!(addresses["items"][0], "127.0.0.1");
    assert_eq!(addresses["items"][1], "0.0.0.0");
    let status = body(call(&fx, Method::GET, "/setup_status", None, None).await).await;
    assert_eq!(status["is_first_run"], true);
    assert_eq!(status["next_step"], "build_firmware", "{status}");

    let machine =
        json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "Mill", "id": "mill" });
    call(&fx, Method::POST, "/machines/from_template", Some(machine), None).await;
    let create = json!({ "machine_id": "mill", "name": "Controller" });
    let response = call(&fx, Method::POST, "/boards", Some(create), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let status = body(call(&fx, Method::GET, "/setup_status", None, None).await).await;
    assert_eq!((&status["machine_count"], &status["board_count"]), (&json!(1), &json!(1)));
    assert_eq!(status["is_first_run"], false);

    let list = body(call(&fx, Method::GET, "/processes", None, None).await).await;
    let ids: Vec<_> = list["items"].as_array().unwrap().iter().map(|p| p["process_id"].clone()).collect();
    assert_eq!(ids, [json!("main"), json!("fw_board0"), json!("sim_mill")]);
    let main = body(call(&fx, Method::GET, "/processes/main", None, None).await).await;
    assert!(main["rss_bytes"].as_u64().unwrap() > 0, "{main}");

    for id in ["main", "fw_board0"] {
        let response = call(&fx, Method::POST, &format!("/processes/{id}/restart"), None, None).await;
        error(response, StatusCode::CONFLICT, "not_restartable").await;
    }
    let response = call(&fx, Method::POST, "/processes/sim_mill/restart", None, None).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let response = call(&fx, Method::GET, "/processes/nope", None, None).await;
    error(response, StatusCode::NOT_FOUND, "process_not_found").await;
}

#[tokio::test]
async fn version_and_metrics_report_the_server() {
    let fx = fixture("about", |_| {});
    let version = body(call(&fx, Method::GET, "/version", None, None).await).await;
    assert_eq!((&version["product"], &version["api_version"]), (&json!("smoothie-bench"), &json!(1)));
    assert_eq!(version["firmware"]["revision"].as_str().map(str::len), Some(40), "{version}");
    assert_eq!(version["gpu"]["available"], false);

    let metrics = body(call(&fx, Method::GET, "/metrics", None, None).await).await;
    let asked = "bench_http_requests_total{route=\"/api/v1/version\",status=\"200\"}";
    assert_eq!(metrics[asked], json!(1.0), "{metrics}");
    assert_eq!(metrics["bench_process_restarts_total{kind=\"main\"}"], json!(0.0));
    assert_eq!(metrics["bench_render_jobs_total"], json!(0.0));

    let response = call(&fx, Method::GET, "/metrics?format=prometheus", None, None).await;
    assert_eq!(response.headers()["content-type"], "text/plain; version=0.0.4");
    let text = String::from_utf8(bytes(response).await).unwrap();
    assert_eq!(
        text,
        concat!(
            "bench_http_requests_total{route=\"/api/v1/metrics\",status=\"200\"} 1\n",
            "bench_http_requests_total{route=\"/api/v1/version\",status=\"200\"} 1\n",
            "bench_process_restarts_total{kind=\"main\"} 0\n",
            "bench_process_restarts_total{kind=\"simulator\"} 0\n",
            "bench_render_jobs_total 0\n",
            "bench_ws_connections 0\n",
            "render_mesh_cache_hits_total 0\n",
            "render_ms_p50 0\n",
            "render_ms_p95 0\n",
            "render_queue_depth 0\n",
            "tile_bytes_copied_total 0\n",
        )
    );
    let response = call(&fx, Method::GET, "/metrics?format=xml", None, None).await;
    error(response, StatusCode::BAD_REQUEST, "invalid_request").await;
}
