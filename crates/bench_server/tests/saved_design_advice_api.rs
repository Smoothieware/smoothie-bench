//! Saved wizard acknowledgements share the ordinary definition revision and storage.
mod common;

use axum::http::{header, Method, StatusCode};
use axum::response::Response;
use common::api::{bytes, call, error};
use common::fixture;
use serde_json::{json, Value};

async fn at_revision(response: Response, revision: u64) -> Value {
    let status = response.status();
    let etag = response.headers().get(header::ETAG).cloned();
    let body: Value = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(etag.unwrap().to_str().unwrap(), format!("\"rev-{revision}\""));
    body
}

fn resolution(advice: &Value) -> &Value {
    advice["findings"].as_array().unwrap().iter().find(|row| row["code"] == "WIZ_PULSE_RESOLUTION").unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn expert_can_force_and_remove_saved_advice_once_per_revision() {
    let fixture = fixture("saved_design_advice", |_| {});
    let catalogue = bench_design::Catalogue::built_in().unwrap();
    let mut request = bench_design::router_preset(&catalogue);
    request.design.purpose.tolerance_mm = 0.0005;
    let definition =
        bench_design::evaluate_design(&request, bench_types::MachineId::new("advice_router"), &catalogue)
            .definition_preview
            .unwrap();
    fixture.state.library.create(&definition, None).unwrap();
    let machine = "/machines/advice_router";
    let advice_path = "/machines/advice_router/design_advice";
    let mut sections = at_revision(call(&fixture, Method::GET, machine, None, None).await, 1).await;
    let first = at_revision(call(&fixture, Method::GET, advice_path, None, None).await, 1).await;
    assert_eq!(first["unmodelled_tools"], json!([]));
    let row = resolution(&first);
    let id = row["finding_id"].clone();
    let old_hash = row["subject_hash"].clone();
    let change = json!({"action":"force","finding_id":id,"subject_hash":old_hash});
    let remove = json!({"action":"unforce","finding_id":id});
    assert_eq!(row["acknowledged"], false);
    error(
        call(&fixture, Method::PUT, advice_path, Some(change.clone()), None).await,
        StatusCode::PRECONDITION_FAILED,
        "stale_revision",
    )
    .await;
    let wrong = error(
        call(
            &fixture,
            Method::PUT,
            advice_path,
            Some(json!({"action":"force","finding_id":id,"subject_hash":"invalid"})),
            Some(1),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;
    assert_eq!(wrong.details["violations"][0]["code"], "WIZ_ACKNOWLEDGEMENT_EXPIRED");

    let fixture = std::sync::Arc::new(fixture);
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let dispatch = |method, path, body| {
        let fixture = fixture.clone();
        let barrier = barrier.clone();
        tokio::spawn(async move {
            barrier.wait().await;
            call(&fixture, method, path, Some(body), Some(1)).await
        })
    };
    let (left, right) = tokio::join!(
        dispatch(Method::PUT, advice_path, change.clone()),
        dispatch(Method::PATCH, machine, json!({"description": "Expert edit"})),
    );
    let (left, right) = (left.unwrap(), right.unwrap());
    let forced = if left.status() == StatusCode::OK {
        error(right, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
        at_revision(left, 2).await
    } else {
        error(left, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
        at_revision(right, 2).await;
        at_revision(call(&fixture, Method::PUT, advice_path, Some(change.clone()), Some(2)).await, 3).await
    };
    let revision = fixture.state.library.read("advice_router").unwrap().revision;
    let mut forced_machine = forced.clone();
    sections.as_object_mut().unwrap().remove("design");
    forced_machine.as_object_mut().unwrap().remove("design");
    sections["description"] = forced_machine["description"].clone();
    for (field, original) in sections.as_object().unwrap() {
        assert_eq!(*original, forced_machine[field], "{field} changed during an acknowledgement write");
    }
    assert!(forced["design"]["acknowledgements"][0]["forced_at"].as_str().unwrap().ends_with('Z'));
    at_revision(
        call(&fixture, Method::PUT, advice_path, Some(change.clone()), Some(revision)).await,
        revision,
    )
    .await;
    let boundary = at_revision(
        call(
            &fixture,
            Method::PATCH,
            machine,
            Some(json!({"design": {"purpose": {"tolerance_mm":0.000_525}}})),
            Some(revision),
        )
        .await,
        revision + 1,
    )
    .await;
    let boundary_advice =
        at_revision(call(&fixture, Method::GET, advice_path, None, None).await, revision + 1).await;
    let boundary_row = resolution(&boundary_advice);
    assert_eq!(boundary_row["acknowledged"], true);
    assert_ne!(boundary_row["subject_hash"], old_hash);
    let unchanged = at_revision(
        call(
            &fixture,
            Method::PUT,
            advice_path,
            Some(json!({"action":"force","finding_id":id,"subject_hash":boundary_row["subject_hash"]})),
            Some(revision + 1),
        )
        .await,
        revision + 1,
    )
    .await;
    assert_eq!(boundary["design"]["acknowledgements"], unchanged["design"]["acknowledgements"]);
    assert_eq!(unchanged["design"]["acknowledgements"][0]["subject_hash"], old_hash);
    let revision = revision + 1;
    let forced_review =
        at_revision(call(&fixture, Method::GET, advice_path, None, None).await, revision).await;
    assert_eq!(resolution(&forced_review)["acknowledged"], true);
    error(
        call(&fixture, Method::PUT, advice_path, Some(remove.clone()), Some(1)).await,
        StatusCode::PRECONDITION_FAILED,
        "stale_revision",
    )
    .await;

    at_revision(
        call(
            &fixture,
            Method::PATCH,
            machine,
            Some(json!({"design": {"purpose": {"tolerance_mm":0.000_526}}})),
            Some(revision),
        )
        .await,
        revision + 1,
    )
    .await;
    let expired = at_revision(call(&fixture, Method::GET, advice_path, None, None).await, revision + 1).await;
    assert_eq!(resolution(&expired)["acknowledged"], false);
    assert_eq!(resolution(&expired)["acknowledgement_expired"], true);
    assert!(resolution(&expired)["acknowledgement_expiry_reason"].as_str().unwrap().contains("more than 5%"));
    error(
        call(&fixture, Method::PUT, advice_path, Some(change), Some(revision + 1)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;

    let missing_catalogue = json!({"design": {"catalogue_version":"no-longer-available"}});
    at_revision(
        call(&fixture, Method::PATCH, machine, Some(missing_catalogue), Some(revision + 1)).await,
        revision + 2,
    )
    .await;
    let inactive =
        at_revision(call(&fixture, Method::GET, advice_path, None, None).await, revision + 2).await;
    assert!(inactive["unmodelled_tools"].is_null());
    let blocking = &inactive["findings"][0];
    assert_eq!(blocking["code"], "WIZ_CATALOGUE_VERSION");
    assert_eq!(inactive["inactive_acknowledgements"][0]["finding_id"], id);
    let invalid = error(
        call(
            &fixture,
            Method::PUT,
            advice_path,
            Some(json!({"action":"force","finding_id":blocking["finding_id"],"subject_hash":old_hash})),
            Some(revision + 2),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;
    assert_eq!(invalid.details["violations"][0]["code"], "WIZ_NOT_FORCEABLE");
    let cleared = at_revision(
        call(&fixture, Method::PUT, advice_path, Some(remove.clone()), Some(revision + 2)).await,
        revision + 3,
    )
    .await;
    assert_eq!(cleared["design"]["acknowledgements"], json!([]));
    at_revision(
        call(&fixture, Method::PUT, advice_path, Some(remove), Some(revision + 3)).await,
        revision + 3,
    )
    .await;
    let expert = at_revision(
        call(&fixture, Method::PATCH, machine, Some(json!({"design":null})), Some(revision + 3)).await,
        revision + 4,
    )
    .await;
    assert!(expert["design"].is_null());
    let denied = error(
        call(&fixture, Method::GET, advice_path, None, None).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_failed",
    )
    .await;
    assert_eq!(denied.details["violations"][0]["code"], "wizard_origin_required");
}
