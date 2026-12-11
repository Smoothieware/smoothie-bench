//! Exact probe sphere contact against a workpiece (plan 10).
use bench_processes::probe_exact::{first_sphere_contact, ProbeMotion};
use bench_types::resolution::ResolutionMode;
use bench_types::SimTime;
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;

fn stock(mode: ResolutionMode) -> TriDexelWorkpiece {
    let mut config = WorkpieceConfig::new(
        "stock",
        DVec3::ZERO,
        DVec3::new(10.0, 10.0, 3.0),
        0.1,
        InitialShape::Block { material: MaterialId(1) },
    );
    config.resolution_mode = mode;
    config.background_level = 4;
    TriDexelWorkpiece::create(config, 1).expect("workpiece")
}

#[test]
fn tilted_approach_matches_a_flat_surface_at_both_resolution_modes() {
    let motion = ProbeMotion {
        from: DVec3::new(4.0, 5.0, 4.0),
        to: DVec3::new(5.0, 5.0, 3.0),
        start: SimTime(10_000),
        end: SimTime(110_000),
    };
    let radius = 0.5;
    let tolerance = 0.001;
    let contact = |mode| {
        first_sphere_contact(&stock(mode), motion, radius, tolerance, |_| true)
            .expect("query")
            .expect("contact")
    };
    let full = contact(ResolutionMode::Full);
    assert_eq!(contact(ResolutionMode::Optimized), full);
    assert!((60_000..=60_100).contains(&full.time.0));
    assert!(full.bracket_mm <= tolerance);
    assert!((full.surface.point_mm.z - 3.0).abs() < 1e-9);
    assert!((full.normal - DVec3::Z).length() < tolerance);
    assert!(!full.already_touching);
}

#[test]
fn a_stationary_tip_reports_initial_contact_or_air() {
    let workpiece = stock(ResolutionMode::Optimized);
    let at = |z| ProbeMotion {
        from: DVec3::new(5.0, 5.0, z),
        to: DVec3::new(5.0, 5.0, z),
        start: SimTime(25),
        end: SimTime(25),
    };
    let touch = first_sphere_contact(&workpiece, at(3.5), 0.5, 0.001, |_| true).unwrap().unwrap();
    assert!(touch.already_touching);
    assert_eq!(touch.time, SimTime(25));
    assert!(first_sphere_contact(&workpiece, at(4.0), 0.5, 0.001, |_| true).unwrap().is_none());
    assert!(first_sphere_contact(&workpiece, at(3.5), 0.5, 0.001, |_| false).unwrap().is_none());
}
