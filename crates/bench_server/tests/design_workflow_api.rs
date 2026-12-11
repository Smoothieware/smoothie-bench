//! Guided router uses the normal machine library and honors revision preconditions.
mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use bench_server::http::router;
use common::api::{bytes, call, error};
use common::fixture;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt as _;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn router_preset_evaluates_creates_reloads_and_preserves_a_manual_edit() {
    let fixture = Arc::new(fixture("guided_router_workflow", |_| {}));
    let starter = call(&fixture, Method::GET, "/design/presets/router", None, None).await;
    assert_eq!(starter.status(), StatusCode::OK);
    let mut design: Value = serde_json::from_slice(&bytes(starter).await).unwrap();
    let preview = call(&fixture, Method::POST, "/design/evaluate", Some(design.clone()), None).await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: Value = serde_json::from_slice(&bytes(preview).await).unwrap();
    assert_eq!(preview["ready"], true, "{preview}");
    let response = call(
        &fixture,
        Method::POST,
        "/design/solve/heights",
        Some(json!({
            "request": design.clone(),
            "head_id": design["design"]["heads"][0]["head_id"],
            "pinned": []
        })),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let heights: Value = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(heights["feasible"], true, "{heights}");
    assert_eq!(heights["planes"][0]["kind"], "contact", "{heights}");
    let axis_response = call(
        &fixture,
        Method::POST,
        "/design/solve/axis",
        Some(json!({"request": design.clone(), "axis_group": "x"})),
        None,
    )
    .await;
    assert_eq!(axis_response.status(), StatusCode::OK);
    let axis: Value = serde_json::from_slice(&bytes(axis_response).await).unwrap();
    assert_eq!(axis["current"]["steps_per_mm"], 800.0);
    assert!(axis["options"].as_array().is_some_and(|options| !options.is_empty()));
    let target = "/machines/guided_router/from_design";
    let initial = router(fixture.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1{target}"))
                .header(header::HOST, "127.0.0.1")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::IF_NONE_MATCH, "*")
                .body(Body::from(design.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(initial.status(), StatusCode::CREATED, "{}", String::from_utf8_lossy(&bytes(initial).await));
    let existing = call(&fixture, Method::GET, "/machines/guided_router", None, None).await;
    let mut existing: Value = serde_json::from_slice(&bytes(existing).await).unwrap();
    let axes = if existing.get("definition").is_some() {
        &mut existing["definition"]["axes"]
    } else {
        &mut existing["axes"]
    };
    let generated_speed = axes[0]["max_speed"].clone();
    axes[0]["max_speed"] = json!(23.0);
    let edit = call(
        &fixture,
        Method::PATCH,
        "/machines/guided_router",
        Some(json!({"description": "Expert edit", "axes": axes})),
        Some(1),
    )
    .await;
    assert_eq!(edit.status(), StatusCode::OK);
    design["design"]["architecture"]["params"]["travel_x_mm"] = json!(777.0);
    let review_path = "/machines/guided_router/design_merge_preview";
    let merge = call(&fixture, Method::POST, review_path, Some(design.clone()), Some(2)).await;
    assert_eq!(merge.status(), StatusCode::OK);
    let review: Value = serde_json::from_slice(&bytes(merge).await).unwrap();
    assert!(review
        .as_array()
        .unwrap()
        .iter()
        .any(|field| field["path"] == "/description" && field["can_use_wizard"] == false));
    let choice = review
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["path"].as_str().unwrap().ends_with("/max_speed"))
        .unwrap();
    assert_eq!(choice["saved_value"], "23.0");
    assert_eq!(choice["can_use_wizard"], true);
    error(
        call(&fixture, Method::POST, review_path, Some(design.clone()), Some(1)).await,
        StatusCode::PRECONDITION_FAILED,
        "stale_revision",
    )
    .await;
    error(
        call(&fixture, Method::POST, target, Some(design.clone()), Some(1)).await,
        StatusCode::PRECONDITION_FAILED,
        "stale_revision",
    )
    .await;
    let mut invalid = design.clone();
    invalid["use_generated_fields"] = json!(["/description"]);
    let rejection = error(
        call(&fixture, Method::POST, target, Some(invalid), Some(2)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;
    assert_eq!(rejection.details["violations"][0]["code"], "wizard_merge_choice");

    design["use_generated_fields"] = json!([choice["path"]]);
    let mut concurrent = design.clone();
    concurrent["design"]["architecture"]["params"]["travel_x_mm"] = json!(778.0);
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let dispatch = |body| {
        let fixture = Arc::clone(&fixture);
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            call(&fixture, Method::POST, target, Some(body), Some(2)).await
        })
    };
    let (one, two) = tokio::join!(dispatch(design), dispatch(concurrent));
    let (one, two) = (one.unwrap(), two.unwrap());
    let expected_travel = if one.status() == StatusCode::OK {
        error(two, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
        777.0
    } else {
        error(one, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
        assert_eq!(two.status(), StatusCode::OK, "{}", String::from_utf8_lossy(&bytes(two).await));
        778.0
    };
    let read = call(&fixture, Method::GET, "/machines/guided_router", None, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let read: Value = serde_json::from_slice(&bytes(read).await).unwrap();
    let definition = read.get("definition").unwrap_or(&read);
    assert_eq!(definition["description"], "Expert edit");
    assert_eq!(definition["axes"][0]["max"], expected_travel);
    assert_eq!(definition["axes"][0]["max_speed"], generated_speed);
    assert!(definition["design"].is_object());
    let inferred =
        call(&fixture, Method::POST, "/design/infer", Some(json!({"machine_id": "guided_router"})), None)
            .await;
    assert_eq!(inferred.status(), StatusCode::OK);
    let copy: Value = serde_json::from_slice(&bytes(inferred).await).unwrap();
    assert_eq!(copy["request"]["design"]["architecture"]["params"]["travel_x_mm"], expected_travel);
    assert_eq!(copy["request"]["name"], "Copy of Guided router");
    assert!(!copy["unknowns"].as_array().unwrap().is_empty());

    let mut expert: bench_config::MachineDefinition = serde_json::from_value(definition.clone()).unwrap();
    expert.machine_id = bench_types::MachineId::new("expert_mill");
    expert.name = "Expert mill".into();
    expert.design = None;
    fixture.state.library.create(&expert, None).unwrap();
    let source = "/machines/expert_mill";
    let inferred =
        call(&fixture, Method::POST, "/design/infer", Some(json!({"machine_id": "expert_mill"})), None).await;
    assert_eq!(inferred.status(), StatusCode::OK);
    let inferred: Value = serde_json::from_slice(&bytes(inferred).await).unwrap();
    let request = &inferred["request"];
    assert_eq!(request["name"], "Copy of Expert mill");
    assert!(inferred["unknowns"].as_array().is_some_and(|values| !values.is_empty()));
    let preview = error(
        call(
            &fixture,
            Method::POST,
            "/machines/expert_mill/design_merge_preview",
            Some(request.clone()),
            Some(1),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;
    assert_eq!(preview.details["violations"][0]["code"], "wizard_origin_required");
    let applied = router(fixture.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/machines/copy_of_expert_mill/from_design")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::IF_NONE_MATCH, "*")
                .body(Body::from(request.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(applied.status(), StatusCode::CREATED, "{}", String::from_utf8_lossy(&bytes(applied).await));
    let untouched = call(&fixture, Method::GET, source, None, None).await;
    assert_eq!(untouched.headers()[header::ETAG], "\"rev-1\"");
    let untouched: bench_config::MachineDefinition = serde_json::from_slice(&bytes(untouched).await).unwrap();
    assert_eq!(untouched, expert);
}
