//! Slot layout, meshes, bundles and import over HTTP (spec 06 section 6.12).
mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_config::machine_api::{ImportKind, ImportPreview, MachineImport, MeshUpload, SlotLayout};
use bench_server::http::router;
use common::api::{bytes, call, error};
use common::{fixture, Fixture};
use serde_json::{json, Value};
use tower::ServiceExt as _;

/// An empty but complete binary glTF 2 file.
fn glb() -> Vec<u8> {
    let mut file = b"glTF".to_vec();
    file.extend(2_u32.to_le_bytes());
    file.extend(12_u32.to_le_bytes());
    file
}

async fn send(fx: &Fixture, uri: &str, content_type: &str, body: Vec<u8>) -> Response {
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1{uri}"))
        .header(header::HOST, "127.0.0.1")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    router(std::sync::Arc::clone(&fx.state)).oneshot(request).await.unwrap()
}

async fn upload(fx: &Fixture, content: &[u8]) -> Response {
    upload_to(fx, "/machines/import", content).await
}

async fn upload_to(fx: &Fixture, uri: &str, content: &[u8]) -> Response {
    let mut body = b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"m\"\r\n\r\n".to_vec();
    body.extend_from_slice(content);
    body.extend_from_slice(b"\r\n--x--\r\n");
    send(fx, uri, "multipart/form-data; boundary=x", body).await
}

async fn mill(fx: &Fixture) -> Value {
    let body = json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "mill" });
    let response = call(fx, Method::POST, "/machines/from_template", Some(body), None).await;
    serde_json::from_slice(&bytes(response).await).unwrap()
}

#[tokio::test]
async fn slot_layouts_are_proposed() {
    let fx = fixture("files_slots", |_| {});
    let definition = mill(&fx).await;
    let body = json!({ "definition": definition, "changer_kind": "rack_linear", "slot_count": 6 });
    let response = call(&fx, Method::POST, "/machines/suggest_slot_layout", Some(body), None).await;
    let layout: SlotLayout = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(layout.slots.len(), 6);
}

#[tokio::test]
async fn a_mesh_travels_with_the_bundle_into_another_bench() {
    let fx = fixture("files_export", |_| {});
    mill(&fx).await;
    let refused = send(&fx, "/machines/mill/meshes", "model/gltf-binary", b"nope".to_vec()).await;
    error(refused, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
    let response = send(&fx, "/machines/mill/meshes", "model/gltf-binary", glb()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mesh: MeshUpload = serde_json::from_slice(&bytes(response).await).unwrap();
    let uri = format!("/machines/mill/meshes/{}", mesh.mesh_id);
    assert_eq!(bytes(call(&fx, Method::GET, &uri, None, None).await).await, glb());
    let response = call(&fx, Method::GET, "/machines/mill/bundle", None, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let zip = bytes(response).await;
    // The same bench keeps what it has.
    error(upload(&fx, &zip).await, StatusCode::CONFLICT, "id_taken").await;
    let other = fixture("files_import", |_| {});
    let response = upload(&other, &zip).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let report: MachineImport = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(report.machine_id, "mill");
    assert!(report.collisions.is_empty() && report.created.iter().all(|e| e.kind != ImportKind::Material));
    let response = call(&other, Method::GET, "/machines/mill", None, None).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn toml_and_json_import() {
    let fx = fixture("files_text", |_| {});
    let definition = mill(&fx).await;
    let toml = bytes(call(&fx, Method::GET, "/machines/mill/export", None, None).await).await;
    let other = fixture("files_text_toml", |_| {});
    assert_eq!(upload(&other, &toml).await.status(), StatusCode::CREATED);
    let third = fixture("files_text_json", |_| {});
    let json = serde_json::to_vec(&definition).unwrap();
    assert_eq!(upload(&third, &json).await.status(), StatusCode::CREATED);
    error(upload(&third, b"not = [").await, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
}

#[tokio::test]
async fn an_import_is_previewed_then_renamed_or_replaces() {
    let fx = fixture("files_preview", |_| {});
    mill(&fx).await;
    let toml = bytes(call(&fx, Method::GET, "/machines/mill/export", None, None).await).await;
    let response = upload_to(&fx, "/machines/import/preview", &toml).await;
    let preview: ImportPreview = serde_json::from_slice(&bytes(response).await).unwrap();
    assert!(preview.exists && preview.errors.is_empty());
    let renamed = upload_to(&fx, "/machines/import?machine_id=mill_two", &toml).await;
    assert_eq!(renamed.status(), StatusCode::CREATED);
    let replaced = upload_to(&fx, "/machines/import?replace=true", &toml).await;
    assert_eq!(replaced.status(), StatusCode::CREATED);
    assert_eq!(call(&fx, Method::GET, "/machines/mill_two", None, None).await.status(), StatusCode::OK);
}
