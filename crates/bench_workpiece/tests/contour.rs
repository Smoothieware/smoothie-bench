//! Hermite surface extraction from both engine tiles and shared records.
mod common;

use bench_workpiece::shm::contour::contour_surface;
use bench_workpiece::shm::record::{decode_record, encode_record, RecordGeometry};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::Aabb;
use glam::DVec3;
use std::collections::BTreeMap;

#[test]
fn contour_is_closed_across_tile_boundaries_and_preserves_undercuts() {
    let mut workpiece = common::block("contour", DVec3::new(12.0, 12.0, 8.0), 0.25);
    common::apply(
        &mut workpiece,
        &bench_workpiece::ops::EditOp::SubtractBox {
            min: DVec3::new(4.25, 3.5, 2.5),
            max: DVec3::new(14.0, 8.5, 4.0),
        },
    );
    let dims = workpiece.dims();
    let views: Vec<&dyn TileView> =
        workpiece.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    let mesh = contour_surface(&views, dims, 0, 1);
    let mut edges = BTreeMap::new();
    for triangle in mesh.indices.chunks_exact(3) {
        for (a, b) in [(triangle[0], triangle[1]), (triangle[1], triangle[2]), (triangle[2], triangle[0])] {
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    assert!(!edges.is_empty() && edges.values().all(|&count| count == 2));
    let roof = Aabb { min: DVec3::new(6.0, 4.0, 3.95), max: DVec3::new(11.5, 8.0, 4.05) };
    assert!(mesh.positions.iter().zip(&mesh.normals).any(|(&position, normal)| {
        let p = DVec3::from_array(position.map(f64::from));
        p.cmpge(roof.min).all() && p.cmple(roof.max).all() && normal[2] < -0.95
    }));
    let baseline_volume = workpiece.volume().total_mm3;
    assert!((mesh.volume() - baseline_volume).abs() / baseline_volume < 0.02);

    let records: Vec<_> = views
        .iter()
        .map(|&tile| {
            let mut bytes = Vec::new();
            encode_record(tile, &RecordGeometry::of(dims, tile.id()), 1, &mut bytes);
            decode_record(&bytes).unwrap()
        })
        .collect();
    let record_views: Vec<&dyn TileView> = records.iter().map(|tile| tile as &dyn TileView).collect();
    assert_eq!(contour_surface(&record_views, dims, 0, 1).encode(), mesh.encode());
}

#[test]
fn contour_preserves_off_grid_box_corners_and_a_two_pitch_wall() {
    use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
    use bench_workpiece::types::MaterialId;
    use bench_workpiece::TriDexelWorkpiece;
    let pitch = 0.25;
    let mut workpiece = TriDexelWorkpiece::create(
        WorkpieceConfig::new("two-pitch-wall", DVec3::ZERO, DVec3::splat(6.0), pitch, InitialShape::Empty),
        1,
    )
    .unwrap();
    let min = DVec3::new(1.1, 1.1, 1.1);
    let max = DVec3::new(1.6, 5.1, 5.1);
    common::apply(
        &mut workpiece,
        &EditOp::AddBox { min, max, material: MaterialId(1), tag: bench_workpiece::types::TagId(7) },
    );
    let views: Vec<&dyn TileView> =
        workpiece.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    let mesh = contour_surface(&views, workpiece.dims(), 0, 1);
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let corner = DVec3::new(x, y, z);
                let nearest = mesh
                    .positions
                    .iter()
                    .map(|&position| DVec3::from_array(position.map(f64::from)).distance(corner))
                    .fold(f64::INFINITY, f64::min);
                assert!(nearest < pitch * 0.01, "{corner}: {nearest}");
            }
        }
    }
    assert!(mesh.tags.iter().all(|tag| *tag == 7));
    assert_eq!(mesh.encode()[5] & 0b1000, 0b1000);
}

#[test]
fn analytic_sphere_has_bounded_vertex_radius_error() {
    use bench_workpiece::lattice::LatticeDims;
    use bench_workpiece::tile::{Tile, TileState};
    use bench_workpiece::types::{Axis, Interval, TileId};
    let pitch = 0.25;
    let center = DVec3::splat(3.75);
    let radius = 10.0 * pitch;
    let dims = LatticeDims::new(DVec3::ZERO, DVec3::splat(7.75), pitch).unwrap();
    let tiles = Axis::ALL.map(|axis| {
        let mut tile = Tile::uniform(TileId { axis, level: 0, u: 0, v: 0, w: 0 }, None, 1);
        tile.ensure_dense();
        let TileState::Dense(dense) = &mut tile.state else { unreachable!() };
        let (a, b) = axis.plane_axes();
        for j in 0..32 {
            for i in 0..32 {
                let dx = f64::from(i) * pitch - a.coord(center);
                let dy = f64::from(j) * pitch - b.coord(center);
                let chord = (radius * radius - dx * dx - dy * dy).sqrt();
                if chord > 0.0 {
                    let center = axis.coord(center);
                    let interval = Interval::new((center - chord) as f32, (center + chord) as f32, 1, 0, 0);
                    dense.write_ray((j * 32 + i) as usize, &[interval], 1).unwrap();
                }
            }
        }
        tile.refresh_hull();
        tile
    });
    let views = tiles.each_ref().map(|tile| tile as &dyn TileView);
    let mesh = contour_surface(&views, &dims, 0, 1);
    let (maximum_error, position) = mesh
        .positions
        .iter()
        .map(|&position| {
            ((DVec3::from_array(position.map(f64::from)).distance(center) - radius).abs(), position)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("sphere vertices");
    assert!(maximum_error < 0.25 * pitch, "maximum radius error {maximum_error} mm at {position:?}");
    let expected_vertices = 4.0 * std::f64::consts::PI * (radius / pitch).powi(2);
    assert!((mesh.positions.len() as f64) < expected_vertices * 3.0);
}

#[test]
fn a_mixed_level_region_has_no_open_edges_on_the_output_lattice() {
    use bench_types::SimTime;
    use bench_workpiece::types::CellId;
    let mut workpiece = common::block("mixed", DVec3::new(68.0, 6.0, 6.0), 0.25);
    workpiece.set_cell_level_now(CellId { x: 1, y: 0, z: 0 }, 1, SimTime::ZERO).unwrap();
    let views: Vec<&dyn TileView> =
        workpiece.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    let fine = contour_surface(&views, workpiece.dims(), 0, 1);
    let coarse = contour_surface(&views, workpiece.dims(), 1, 1);
    assert!(fine.upsampled);
    assert!(!coarse.upsampled);
    assert_eq!(fine.encode()[5] & 0b1_0000, 0b1_0000);
    assert!(fine.indices.len() > coarse.indices.len() * 3);
    assert!(fine.indices.len() < coarse.indices.len() * 5);
    for mesh in [&fine, &coarse] {
        let mut edges = BTreeMap::new();
        for triangle in mesh.indices.chunks_exact(3) {
            for (a, b) in [(triangle[0], triangle[1]), (triangle[1], triangle[2]), (triangle[2], triangle[0])]
            {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert!(!edges.is_empty() && edges.values().all(|&count| count == 2));
    }
    let dims = *workpiece.dims();
    workpiece.force_uniform_level(1, SimTime::ZERO).unwrap();
    let views: Vec<&dyn TileView> =
        workpiece.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    let rebuilt = contour_surface(&views, &dims, 1, 1);
    assert_eq!(coarse.positions, rebuilt.positions);
    assert_eq!(coarse.indices, rebuilt.indices);
}

#[test]
fn slanted_slots_across_a_level_seam_leave_no_open_edges() {
    use bench_types::SimTime;
    use bench_workpiece::types::CellId;
    let mut workpiece = common::block("seam-cut", DVec3::new(68.0, 12.0, 6.0), 0.25);
    workpiece.set_cell_level_now(CellId { x: 1, y: 0, z: 0 }, 1, SimTime::ZERO).unwrap();
    // The cell boundary is 256 rays from the origin, at x = 64 mm.
    let slot = common::cut(&common::flat(3.0), DVec3::new(60.0, 3.0, 5.0), DVec3::new(70.0, 7.7, 2.4), 0.25);
    common::apply(&mut workpiece, &slot);
    let views: Vec<&dyn TileView> =
        workpiece.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    for level in [0, 1] {
        let mesh = contour_surface(&views, workpiece.dims(), level, 1);
        let mut edges = BTreeMap::new();
        for triangle in mesh.indices.chunks_exact(3) {
            for (a, b) in [(triangle[0], triangle[1]), (triangle[1], triangle[2]), (triangle[2], triangle[0])]
            {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        let open: Vec<_> = edges
            .iter()
            .filter(|(_, &count)| count % 2 != 0)
            .map(|(&(a, _), _)| mesh.positions[a as usize])
            .take(8)
            .collect();
        assert!(!edges.is_empty() && open.is_empty(), "level {level}: open edges near {open:?}");
        let volume = workpiece.volume().total_mm3;
        assert!((mesh.volume() - volume).abs() / volume < 0.02, "level {level}: {} {volume}", mesh.volume());
    }
}
