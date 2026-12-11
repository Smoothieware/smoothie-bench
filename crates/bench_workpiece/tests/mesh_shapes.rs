//! Generated stock meshes: sizes and volumes against the analytic values.
use bench_workpiece::mesh::StockMesh;
use bench_workpiece::mesh_shapes::{extrusion, rotated, tube};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;

fn volume(mesh: StockMesh, pitch: f64) -> f64 {
    let size = DVec3::from_array(mesh.size_mm());
    let mut config = WorkpieceConfig::new("m", DVec3::ZERO, size, pitch, InitialShape::Empty);
    config.initial = InitialShape::Mesh { mesh, material: MaterialId(1) };
    TriDexelWorkpiece::create(config, 1).unwrap().volume().total_mm3
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() / expected < 0.01
}

#[test]
fn a_tube_has_the_ring_volume_along_every_axis() {
    let ring = std::f64::consts::PI * (25.0 - 9.0) * 8.0;
    for axis in 0..3 {
        let mesh = tube(5.0, 3.0, 8.0, axis).unwrap();
        let mut size = [10.0; 3];
        size[axis] = 8.0;
        assert!(mesh.size_mm().iter().zip(size).all(|(a, b)| (a - b).abs() < 1e-9), "{:?}", mesh.size_mm());
        let measured = volume(mesh, 0.05);
        assert!(close(measured, ring), "axis {axis}: {measured} against {ring}");
    }
}

#[test]
fn an_l_shaped_outline_extrudes_in_either_winding() {
    let mut outline = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]];
    for _ in 0..2 {
        let measured = volume(extrusion(&outline, 5.0).unwrap(), 0.1);
        assert!(close(measured, 64.0 * 5.0), "{measured}");
        outline.reverse();
    }
}

#[test]
fn a_crossing_or_degenerate_outline_is_refused() {
    assert!(extrusion(&[[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]], 1.0).is_err());
    assert!(extrusion(&[[0.0, 0.0], [4.0, 0.0]], 1.0).is_err());
    assert!(extrusion(&[[0.0, 0.0], [2.0, 0.0], [4.0, 0.0]], 1.0).is_err());
}

#[test]
fn a_quarter_turn_swaps_the_sides() {
    let slab = extrusion(&[[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [0.0, 4.0]], 2.0).unwrap();
    let turned = rotated(&slab, [0.0, 0.0, 90.0]).unwrap();
    assert_eq!(turned.size_mm().map(f64::to_bits), [4.0_f64, 10.0, 2.0].map(f64::to_bits));
    assert!((volume(turned, 0.25) - 80.0).abs() < 1e-3);
}
