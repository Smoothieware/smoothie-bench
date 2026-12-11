//! Mesh stock (spec 06 6.14.8 `import_mesh`): reading, the closedness check and ray intervals.
use bench_workpiece::mesh::{MeshError, StockMesh};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::fmt::Write as _;

/// An OBJ box from `(1, 2, 3)` to `(11, 22, 8)` with quad faces, outward.
const BOX: &str = "v 1 2 3\nv 11 2 3\nv 11 22 3\nv 1 22 3\nv 1 2 8\nv 11 2 8\nv 11 22 8\nv 1 22 8\n\
f 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";

fn ranges(mesh: &StockMesh, axis: usize, u: f64, v: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    mesh.ray_ranges(axis, u, v, &mut out);
    out
}

#[test]
fn a_box_is_moved_to_the_origin_and_crossed_once() {
    let mesh = StockMesh::parse(BOX.as_bytes()).unwrap();
    assert_eq!(mesh.size_mm().map(f64::to_bits), [10.0_f64, 20.0, 5.0].map(f64::to_bits));
    assert_eq!(ranges(&mesh, 2, 3.3, 4.4), vec![(0.0, 5.0)]);
    assert_eq!(ranges(&mesh, 0, 4.4, 1.0), vec![(0.0, 10.0)]);
    assert!(ranges(&mesh, 2, 10.5, 4.0).is_empty());
}

#[test]
fn a_ray_through_a_shared_diagonal_counts_one_face() {
    let mesh = StockMesh::parse(BOX.as_bytes()).unwrap();
    // The top and bottom quads are split along a diagonal: (5, 10) lies exactly on it.
    for k in 1..10 {
        let t = f64::from(k) / 10.0;
        assert_eq!(ranges(&mesh, 2, 10.0 * t, 20.0 * t), vec![(0.0, 5.0)], "t {t}");
    }
}

#[test]
fn an_inward_mesh_is_turned_outward() {
    let inward: String = BOX
        .lines()
        .map(|line| match line.strip_prefix("f ") {
            Some(face) => format!("f {}\n", face.split(' ').rev().collect::<Vec<_>>().join(" ")),
            None => format!("{line}\n"),
        })
        .collect();
    let mesh = StockMesh::parse(inward.as_bytes()).unwrap();
    assert_eq!(ranges(&mesh, 1, 2.0, 3.0), vec![(0.0, 20.0)]);
}

#[test]
fn an_open_mesh_is_refused() {
    let open = BOX.replace("f 4 1 5 8\n", "");
    assert!(matches!(StockMesh::parse(open.as_bytes()), Err(MeshError::NotClosed(_))));
}

#[test]
fn stl_text_and_binary_read_the_same_tetrahedron() {
    let faces: [[[f32; 3]; 3]; 4] = [
        [[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [4.0, 0.0, 0.0]],
        [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]],
        [[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 4.0, 0.0]],
        [[4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 4.0]],
    ];
    let mut text = String::from("solid t\n");
    let mut binary = vec![0_u8; 80];
    binary.extend_from_slice(&4_u32.to_le_bytes());
    for face in faces {
        text.push_str("facet normal 0 0 0\nouter loop\n");
        binary.extend_from_slice(&[0; 12]);
        for v in face {
            writeln!(text, "vertex {} {} {}", v[0], v[1], v[2]).unwrap();
            for c in v {
                binary.extend_from_slice(&c.to_le_bytes());
            }
        }
        text.push_str("endloop\nendfacet\n");
        binary.extend_from_slice(&[0; 2]);
    }
    let (a, b) = (StockMesh::parse(text.as_bytes()).unwrap(), StockMesh::parse(&binary).unwrap());
    assert_eq!(a, b);
    assert_eq!(ranges(&a, 2, 1.0, 1.0), vec![(0.0, 2.0)]);
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(serde_json::from_str::<StockMesh>(&json).unwrap(), a);
}

#[test]
fn junk_is_unreadable() {
    assert!(matches!(StockMesh::parse(b"hello"), Err(MeshError::Unreadable(_))));
    assert!(matches!(StockMesh::parse(&[0xff; 40]), Err(MeshError::Unreadable(_))));
}

#[test]
fn a_box_mesh_makes_the_same_workpiece_as_block_stock() {
    let size = DVec3::new(10.0, 20.0, 5.0);
    let create = |initial| {
        let mut config = WorkpieceConfig::new("m", DVec3::ZERO, size, 0.25, InitialShape::Empty);
        config.initial = initial;
        TriDexelWorkpiece::create(config, 1).unwrap()
    };
    let mesh = StockMesh::parse(BOX.as_bytes()).unwrap();
    let from_mesh = create(InitialShape::Mesh { mesh, material: MaterialId(1) });
    let block = create(InitialShape::Block { material: MaterialId(1) });
    assert!((from_mesh.volume().total_mm3 - 1000.0).abs() < 1e-3);
    assert_eq!(from_mesh.checksum(), block.checksum());
}

#[test]
fn a_slanted_mesh_fills_each_ray_to_its_face() {
    // The tetrahedron x/4 + y/6 + z/2 <= 1. The volume measure gives every Z ray one pitch square, with the
    // rays on the lattice nodes below the upper bounds.
    let tetrahedron = b"v 0 0 0\nv 4 0 0\nv 0 6 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
    let pitch = 0.05;
    let initial =
        InitialShape::Mesh { mesh: StockMesh::parse(tetrahedron).unwrap(), material: MaterialId(1) };
    let mut config =
        WorkpieceConfig::new("m", DVec3::ZERO, DVec3::new(4.0, 6.0, 2.0), pitch, InitialShape::Empty);
    config.initial = initial;
    let volume = TriDexelWorkpiece::create(config, 1).unwrap().volume().total_mm3;
    let mut expected = 0.0;
    for i in 0..80_i32 {
        for j in 0..120_i32 {
            let (x, y) = (f64::from(i) * pitch, f64::from(j) * pitch);
            expected += (2.0 * (1.0 - x / 4.0 - y / 6.0)).max(0.0) * pitch * pitch;
        }
    }
    assert!((volume - expected).abs() < 0.01, "volume {volume}, ray sum {expected}");
}

#[test]
fn ball_grazes_a_mesh_corner_exposed_by_two_cuts() {
    use bench_types::SimTime;
    use bench_workpiece::journal::ChangeSource;
    use bench_workpiece::ops::EditOp;

    // The top is subdivided into many coplanar triangles around the cut junction.
    // Its outer four vertices and side faces stay shared with the original box.
    let mut dense = BOX.replace("f 5 6 7 8\n", "");
    let corners = [(1.0, 2.0), (11.0, 2.0), (11.0, 22.0), (1.0, 22.0)];
    let mut outer = [5, 6, 7, 8];
    for ring in 0..6 {
        let ratio = 0.1_f64.powi(ring + 1);
        let inner = std::array::from_fn(|side| 9 + 4 * ring + side as i32);
        for (x, y) in corners {
            writeln!(dense, "v {} {} 8", 6.0 + (x - 6.0) * ratio, 11.0 + (y - 11.0) * ratio).unwrap();
        }
        for side in 0..4 {
            let next = (side + 1) % 4;
            writeln!(dense, "f {} {} {}", outer[side], outer[next], inner[next]).unwrap();
            writeln!(dense, "f {} {} {}", outer[side], inner[next], inner[side]).unwrap();
        }
        outer = inner;
    }
    writeln!(dense, "f {} {} {} {}", outer[0], outer[1], outer[2], outer[3]).unwrap();
    let mesh = StockMesh::parse(dense.as_bytes()).unwrap();
    let material = MaterialId(1);
    let mut stock = TriDexelWorkpiece::create(
        WorkpieceConfig::new(
            "probe-mesh",
            DVec3::ZERO,
            DVec3::new(10.0, 20.0, 6.0),
            0.2,
            InitialShape::Mesh { mesh, material },
        ),
        1,
    )
    .unwrap();
    let corner = DVec3::new(5.0, 9.0, 5.0);
    for (index, max) in
        [DVec3::new(corner.x, 12.0, 6.0), DVec3::new(8.0, corner.y, 6.0)].into_iter().enumerate()
    {
        stock
            .apply(
                &EditOp::SubtractBox { min: DVec3::new(2.0, 6.0, 4.0), max },
                SimTime(index as u64 + 1),
                &ChangeSource::User,
            )
            .unwrap();
    }
    let direction = DVec3::new(1.0, -1.0, 0.0).normalize();
    let outward = DVec3::new(-1.0, -1.0, 1.0).normalize();
    let radius = 0.15;
    let midpoint = corner + outward * radius;
    let probe_start = midpoint - direction * 0.19;
    let probe_end = midpoint + direction * 0.23;
    let (at, hit) = stock.sweep_ball(probe_start, probe_end, radius, 0.001, |_| true).unwrap().unwrap();
    assert!((at * 0.42 - 0.19).abs() < 0.001, "{at}");
    assert!(hit.point_mm.distance(corner) < 1e-5, "{hit:?}");
    assert_eq!(hit.material, material);
    let shift = outward * 0.000_01;
    assert!(stock
        .sweep_ball(probe_start + shift, probe_end + shift, radius, 0.001, |_| true)
        .unwrap()
        .is_none());
}
