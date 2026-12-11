//! Plan 04 WP-28: dose and plotter layers. Dose normalization, ablation depth monotonic with dose, through-cut
//! columns empty, stroke simplification bound and point reduction on a circle, deterministic SVG, dose record
//! round trip.
mod common;

use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::layers::plotter::simplify;
use bench_workpiece::layers::{
    CellRef, Falloff, LayerKind, LayerOp, LayerTileId, PenStyle, STROKE_TOLERANCE_MM,
};
use bench_workpiece::ops::EditOp;
use bench_workpiece::shm::dose_record::{decode_dose_record, encode_dose_record};
use bench_workpiece::types::MaterialId;
use common::block;
use glam::{DVec2, DVec3};

const PITCH: f64 = 0.25;

fn layer(wp: &mut bench_workpiece::TriDexelWorkpiece, op: &LayerOp) -> bench_workpiece::ops::EditReport {
    wp.apply_layer(op, SimTime(0), &ChangeSource::Process("laser".into())).expect("layer op")
}

#[test]
fn dose_is_normalized() {
    let mut wp = block("dose", DVec3::new(20.0, 20.0, 4.0), PITCH);
    for (falloff, radius) in [(Falloff::Gaussian, 0.6), (Falloff::Uniform, 1.0), (Falloff::Gaussian, 0.05)] {
        let before = wp.layers().dose.energy_j();
        layer(
            &mut wp,
            &LayerOp::AddDose { center: DVec2::new(10.1, 9.7), radius_mm: radius, joules: 2.5, falloff },
        );
        let stored = wp.layers().dose.energy_j() - before;
        assert!((stored - 2.5).abs() / 2.5 < 1e-3, "{falloff:?} r {radius}: stored {stored} J of 2.5 J");
    }
    // Through the EditOp route too.
    let before = wp.layers().dose.energy_j();
    let op = EditOp::LayerOp {
        layer: LayerOp::AddDose {
            center: DVec2::new(5.0, 5.0),
            radius_mm: 0.4,
            joules: 1.0,
            falloff: Falloff::Gaussian,
        },
    };
    wp.apply(&op, SimTime(0), &ChangeSource::User).expect("edit op route");
    assert!((wp.layers().dose.energy_j() - before - 1.0).abs() < 1e-3);
    layer(&mut wp, &LayerOp::ClearDose);
    assert!(wp.layers().dose.energy_j().abs() < 1e-12);
}

/// Depth `(dose - threshold) / specific_energy` per cell (spec 04 4.14.1), for a row of rising doses.
#[test]
fn ablation_depth_is_monotonic_with_dose() {
    let mut wp = block("ablate", DVec3::new(10.0, 10.0, 4.0), PITCH);
    let (threshold, specific) = (1.0_f32, 4.0_f32);
    let cells: Vec<CellRef> = (4..20).map(|i| CellRef { i, j: 20 }).collect();
    let doses: Vec<f32> = (0..16u8).map(|k| f32::from(k) * 0.5).collect();
    let depth: Vec<f32> = doses.iter().map(|d| ((d - threshold) / specific).max(0.0)).collect();
    layer(
        &mut wp,
        &LayerOp::AblateColumns { cells: cells.clone(), depth_mm: depth.clone(), material_filter: None },
    );
    let mut last = f64::NEG_INFINITY;
    for (cell, expected) in cells.iter().zip(&depth) {
        let c = wp.layers().dose.cell_center(*cell);
        let top = wp.height_at(c.x, c.y).expect("material left");
        let removed = 4.0 - top;
        assert!(
            (removed - f64::from(*expected)).abs() < 1e-5,
            "cell {cell:?}: removed {removed}, expected {expected}"
        );
        assert!(removed >= last - 1e-9, "depth falls with more dose");
        last = removed;
        // The neighbour row is untouched.
        assert!((wp.height_at(c.x, c.y + PITCH).expect("neighbour") - 4.0).abs() < 1e-9);
    }
}

#[test]
fn through_cut_leaves_empty_columns_and_filter_skips() {
    let mut wp = block("through", DVec3::new(10.0, 10.0, 4.0), PITCH);
    let cells = vec![CellRef { i: 10, j: 10 }, CellRef { i: 11, j: 10 }];
    layer(
        &mut wp,
        &LayerOp::AblateColumns {
            cells: cells.clone(),
            depth_mm: vec![50.0, 50.0],
            material_filter: Some(MaterialId(1)),
        },
    );
    for cell in &cells {
        let c = wp.layers().dose.cell_center(*cell);
        assert_eq!(wp.height_at(c.x, c.y), None, "column {cell:?} is empty");
    }
    // A filter on another material leaves the column alone.
    let other = CellRef { i: 12, j: 10 };
    layer(
        &mut wp,
        &LayerOp::AblateColumns {
            cells: vec![other],
            depth_mm: vec![1.0],
            material_filter: Some(MaterialId(2)),
        },
    );
    let c = wp.layers().dose.cell_center(other);
    assert!((wp.height_at(c.x, c.y).expect("kept") - 4.0).abs() < 1e-9);
    // Mismatched lengths are refused.
    let bad = LayerOp::AblateColumns { cells: vec![other], depth_mm: vec![], material_filter: None };
    let err = wp.apply_layer(&bad, SimTime(0), &ChangeSource::User).expect_err("refused");
    assert_eq!(err.code(), "WP_LAYER_OP_INVALID");
}

fn circle(n: usize, r: f32) -> Vec<[f32; 3]> {
    (0..=n)
        .map(|k| {
            #[allow(clippy::cast_precision_loss)]
            let t = k as f32 / n as f32 * std::f32::consts::TAU;
            [r * t.cos(), r * t.sin(), 0.0]
        })
        .collect()
}

fn deviation(p: [f32; 3], poly: &[[f32; 3]]) -> f32 {
    poly.windows(2)
        .map(|w| {
            let (a, b) = (glam::Vec3::from(w[0]), glam::Vec3::from(w[1]));
            let ab = b - a;
            let t = if ab.length_squared() > 0.0 {
                ((glam::Vec3::from(p) - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (glam::Vec3::from(p) - (a + ab * t)).length()
        })
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn strokes_are_simplified_within_tolerance() {
    let pen = PenStyle { pen_id: 1, color_srgb: [10, 20, 200], width_mm: 0.3 };
    let points = circle(4000, 10.0);
    let kept = simplify(&points, STROKE_TOLERANCE_MM);
    assert!(kept.len() < points.len() / 4, "a circle loses most points: {} of {}", kept.len(), points.len());
    let mut wp = block("plot", DVec3::new(30.0, 30.0, 1.0), 0.5);
    // Appended in chunks, as a plotter process would.
    for chunk in points.chunks(97) {
        layer(&mut wp, &LayerOp::PlotAppend { sheet: 0, pen, points: chunk.to_vec(), pen_down: true });
    }
    layer(&mut wp, &LayerOp::PlotEndStroke { sheet: 0 });
    let sheet = &wp.layers().plotter.sheets[&0];
    assert_eq!(sheet.strokes.len(), 1);
    let stroke = &sheet.strokes[0].points;
    assert!(stroke.len() < points.len() / 4, "kept {} of {}", stroke.len(), points.len());
    let worst = points.iter().map(|p| deviation(*p, stroke)).fold(0.0_f32, f32::max);
    assert!(worst <= STROKE_TOLERANCE_MM * 1.001, "max deviation {worst} mm");
    // Pen up ends the stroke; a second stroke follows; clear removes the sheet.
    layer(
        &mut wp,
        &LayerOp::PlotAppend {
            sheet: 0,
            pen,
            points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            pen_down: true,
        },
    );
    layer(&mut wp, &LayerOp::PlotAppend { sheet: 0, pen, points: Vec::new(), pen_down: false });
    assert_eq!(wp.layers().plotter.sheets[&0].strokes.len(), 2);
    layer(&mut wp, &LayerOp::PlotClear { sheet: 0 });
    assert!(!wp.layers().plotter.sheets.contains_key(&0));
}

#[test]
fn svg_export_is_deterministic() {
    let pen = PenStyle { pen_id: 2, color_srgb: [255, 0, 16], width_mm: 0.5 };
    let draw = || {
        let mut wp = block("svg", DVec3::new(10.0, 10.0, 1.0), 0.5);
        let square =
            vec![[1.0, 1.0, 0.0], [4.0, 1.0, 0.0], [4.0, 4.0, 0.0], [1.0, 4.0, 0.0], [1.0, 1.0, 0.0]];
        layer(&mut wp, &LayerOp::PlotAppend { sheet: 3, pen, points: square, pen_down: true });
        wp.layers().plotter.to_svg(3)
    };
    let (a, b) = (draw(), draw());
    assert_eq!(a, b);
    assert_eq!(
        a,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"3.000mm\" height=\"3.000mm\" viewBox=\"1.000 -4.000 3.000 3.000\">\n\
         <polyline fill=\"none\" stroke=\"#ff0010\" stroke-width=\"0.500\" stroke-linecap=\"round\" points=\"1.000,-1.000 4.000,-1.000 4.000,-4.000 1.000,-4.000 1.000,-1.000\"/>\n\
         </svg>\n"
    );
}

#[test]
fn dose_record_round_trips() {
    let mut wp = block("rec", DVec3::new(20.0, 20.0, 1.0), PITCH);
    layer(
        &mut wp,
        &LayerOp::AddDose {
            center: DVec2::new(3.0, 3.0),
            radius_mm: 0.8,
            joules: 1.0,
            falloff: Falloff::Gaussian,
        },
    );
    let ids: Vec<LayerTileId> = wp.layers().dose.tile_ids().collect();
    assert!(!ids.is_empty());
    for id in ids {
        assert_eq!(id.layer, LayerKind::Dose);
        let mut bytes = Vec::new();
        encode_dose_record(&wp.layers().dose, id, 7, &mut bytes);
        assert_eq!(bytes[6], 3, "wire axis 3");
        let rec = decode_dose_record(&bytes).expect("decodes");
        assert_eq!(rec.id, id);
        assert_eq!(&rec.cells[..], &wp.layers().dose.tiles[&(id.u, id.v)].cells[..]);
    }
}
