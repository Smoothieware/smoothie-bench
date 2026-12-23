//! Inspection routes (plan improve-6 step 1): the server translates part-frame requests into the lattice frame,
//! translates replies back, refuses stale identities before asking the simulator and maps simulator errors.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;
use bench_types::inspection::InspectionSection;
use bench_types::snapshot::CommandError;
use bench_wire::ipc::InspectQuery;

const ORIGIN: [f64; 3] = [100.0, 50.0, 2.0];

/// SYNTHETIC simulator answer in the lattice frame.
fn lattice_section() -> InspectionSection {
    InspectionSection {
        piece_id: "stock".into(),
        generation: 1,
        epoch: 1,
        version: 1,
        axis: "z".into(),
        source: "current".into(),
        quality: "preview".into(),
        exact: true,
        coordinate_mm: 5.0,
        reset_op: "0".into(),
        cutoff_op: "0".into(),
        u_axis: [1.0, 0.0, 0.0],
        v_axis: [0.0, 1.0, 0.0],
        first_center_mm: [0.125, 0.125, 5.0],
        step_u_mm: [0.25, 0.0, 0.0],
        step_v_mm: [0.0, 0.25, 0.0],
        spacing_mm: 0.25,
        stride: 1,
        width: 1,
        height: 1,
        material_ids_b64: "AQ==".into(),
        empty: false,
        bounds_min_mm: [0.0, 0.0, 0.0],
        bounds_max_mm: [20.0, 20.0, 10.0],
    }
}

fn offset_summary(wp: &TriDexelWorkpiece) -> WorkpieceSummary {
    WorkpieceSummary { origin_in_machine_mm: ORIGIN, ..summary(wp, 1) }
}

#[tokio::test]
pub(super) async fn sections_are_asked_in_the_lattice_frame_and_answered_in_the_part_frame() {
    let fx = fixture("wp-inspection-frames", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(offset_summary(&wp)));
    *fx.sink.inspect_answer.lock().unwrap() = Some(Ok(serde_json::to_string(&lattice_section()).unwrap()));
    let route = format!("{BASE}/stock/inspection/section?axis=z&coordinate_mm=7&quality=settled&epoch=1");
    let response = call(&fx, Method::GET, &route, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let section: InspectionSection = json(response).await;
    assert_eq!(section.coordinate_mm, 7.0);
    assert_eq!(section.first_center_mm, [100.125, 50.125, 7.0]);
    assert_eq!(section.bounds_max_mm, [120.0, 70.0, 12.0]);
    let seen = fx.sink.inspect_seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![InspectQuery::Section {
            workpiece: "stock".into(),
            epoch: 1,
            origin_nm: [100_000_000, 50_000_000, 2_000_000],
            axis: 2,
            position_nm: 5_000_000,
            baseline: false,
            settled: true,
        }]
    );
}

#[tokio::test]
pub(super) async fn stale_and_invalid_requests_never_reach_the_simulator() {
    let fx = fixture("wp-inspection-stale", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(offset_summary(&wp)));
    for (query, status, code) in [
        ("axis=z&coordinate_mm=1&epoch=2", StatusCode::CONFLICT, "inspection_stale"),
        ("axis=w&coordinate_mm=1", StatusCode::UNPROCESSABLE_ENTITY, "invalid_field"),
        ("axis=z&coordinate_mm=1&quality=best", StatusCode::UNPROCESSABLE_ENTITY, "invalid_field"),
    ] {
        let response = call(&fx, Method::GET, &format!("{BASE}/stock/inspection/section?{query}"), "", &[]).await;
        assert_eq!(response.status(), status, "{query}");
        let body: serde_json::Value = json(response).await;
        assert!(body.to_string().contains(code), "{query}: {body}");
    }
    let response =
        call(&fx, Method::GET, &format!("{BASE}/other/inspection/section?axis=z&coordinate_mm=1"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(fx.sink.inspect_seen.lock().unwrap().is_empty());
}

#[tokio::test]
pub(super) async fn simulator_inspection_errors_keep_their_meaning() {
    let wp = stock();
    for (simulator, status, code) in [
        ("inspection.busy", StatusCode::SERVICE_UNAVAILABLE, "inspection_busy"),
        ("inspection.baseline_unavailable", StatusCode::CONFLICT, "inspection_baseline_unavailable"),
        ("inspection.stale_identity", StatusCode::CONFLICT, "inspection_stale"),
    ] {
        let fx = fixture(&format!("wp-inspection-{code}"), |_| {});
        publish(&fx, 1, Some(offset_summary(&wp)));
        *fx.sink.inspect_answer.lock().unwrap() = Some(Err(CommandError::new(simulator, "synthetic")));
        let route = format!("{BASE}/stock/inspection/section?axis=x&coordinate_mm=3&source=baseline");
        let response = call(&fx, Method::GET, &route, "", &[]).await;
        assert_eq!(response.status(), status, "{simulator}");
        let body: serde_json::Value = json(response).await;
        assert_eq!(body["code"], code, "{body}");
    }
}
