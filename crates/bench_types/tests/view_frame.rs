//! View hints in the machine frame move into the part frame by the stock origin (plan 12 AR-16).
use bench_types::resolution::{ViewCamera, ViewHint, ViewportPx};

fn hint(frame: &str) -> ViewHint {
    ViewHint {
        client_id: "ui".into(),
        camera: ViewCamera::Perspective {
            position: [160.0, -150.0, 54.0],
            target: [156.0, -150.0, 9.0],
            up: [0.0, 0.0, 1.0],
            fov_y_deg: 45.0,
        },
        viewport_px: ViewportPx { width: 800, height: 600 },
        frame: frame.into(),
        focus_point: Some([151.0, -155.0, 9.0]),
        seq: 1,
    }
}

#[test]
fn a_machine_hint_is_shifted_by_the_stock_origin() {
    let part = hint("machine").in_part_frame([150.0, -156.0, 4.0]);
    assert_eq!(part.frame, "part");
    let ViewCamera::Perspective { position, target, .. } = part.camera else { panic!("perspective") };
    assert_eq!(position.map(f64::to_bits), [10.0, 6.0, 50.0].map(f64::to_bits));
    assert_eq!(target.map(f64::to_bits), [6.0, 6.0, 5.0].map(f64::to_bits));
    assert_eq!(part.focus_point.map(|p| p.map(f64::to_bits)), Some([1.0, 1.0, 5.0].map(f64::to_bits)));
    assert!(part.check().is_ok());
}

#[test]
fn a_part_hint_is_unchanged() {
    let same = hint("part");
    assert_eq!(same.clone().in_part_frame([150.0, -156.0, 4.0]), same);
}
