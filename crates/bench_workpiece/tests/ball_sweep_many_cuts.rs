//! A touch-probe ball sweep must stay cheap when the stock carries a long history of cuts around it
//! (a program that cut a pocket, then moves with the probe ball back inside the cut region).
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::time::Instant;

fn pocketed(strips: usize) -> TriDexelWorkpiece {
    let mut stock = TriDexelWorkpiece::create(
        WorkpieceConfig::new(
            "many-cuts",
            DVec3::ZERO,
            DVec3::new(60.0, 60.0, 20.0),
            0.1,
            InitialShape::Block { material: MaterialId(1) },
        ),
        1,
    )
    .unwrap();
    // Overlapping strips of a 40 x 40 mm pocket, 5 mm deep, cut in a zigzag of many small boxes.
    let step = 40.0 / strips as f64;
    for index in 0..strips {
        let y = 10.0 + step * index as f64;
        for part in 0..4 {
            let x = 10.0 + 10.0 * f64::from(part);
            stock
                .apply(
                    &EditOp::SubtractBox {
                        min: DVec3::new(x, y, 15.0),
                        max: DVec3::new(x + 10.0, y + step * 1.5, 20.0),
                    },
                    SimTime((index * 4 + part as usize) as u64 + 1),
                    &ChangeSource::User,
                )
                .unwrap();
        }
    }
    stock
}

/// A ball that already touches or lies in the pocket must be answered at once: the replay of a program
/// that cut a pocket asks this every segment, with the spindle-mounted probe ball inside the cut.
#[test]
fn a_ball_already_touching_a_many_cut_pocket_is_answered_quickly() {
    let stock = pocketed(300);
    for (name, start, end) in [
        ("touching the pocket wall", DVec3::new(10.5, 30.0, 17.0), DVec3::new(9.0, 30.0, 17.0)),
        ("sliding on the pocket floor", DVec3::new(25.0, 25.0, 16.0), DVec3::new(35.0, 35.0, 16.0)),
        ("embedded in the floor", DVec3::new(30.0, 30.0, 14.5), DVec3::new(31.0, 30.0, 14.5)),
    ] {
        let began = Instant::now();
        let hit = stock.sweep_ball(start, end, 1.0, 0.001, |_| true).unwrap();
        let took = began.elapsed().as_secs_f64() * 1e3;
        assert_eq!(hit.map(|hit| hit.0), Some(0.0), "{name}");
        assert!(took < 100.0, "{name}: {took:.1} ms");
    }
}

/// Open: approaching a floor made of many coplanar cuts from above is resolved by splitting space until the
/// floor plane aligns, which exhausts the work limit (measured 2 s with 40 cut boxes, 34 s with 1200).
#[test]
#[ignore = "open: contact against a floor shared by many cuts exceeds the geometry work limit"]
fn a_ball_approaching_a_many_cut_floor_finds_it() {
    let stock = pocketed(40);
    let hit = stock
        .sweep_ball(DVec3::new(30.37, 30.61, 17.0), DVec3::new(30.37, 30.61, 14.0), 1.0, 0.001, |_| true)
        .unwrap()
        .unwrap();
    assert!((hit.0 * 3.0 - 1.0).abs() < 0.002, "{}", hit.0);
}
