//! Golden binary fixtures of the tile and surface formats in `fixtures/formats/` (spec 04 4.23.5, spec 09 9.8):
//! the encoders write them byte for byte and the decoders read them back; an unknown format version is refused
//! with `WP_VERSION_UNSUPPORTED`. The UI decoder test reads byte-identical copies of the `SBHF` files in
//! `ui/src/test/golden/`, which this test checks.
//!
//! To regenerate after an intended format change: `UPDATE_GOLDEN=1` rewrites the files when the test runs in the
//! source tree. A remote build cannot write into the tree, so run the ignored test `print_goldens` there
//! (`-- --ignored --nocapture print_goldens`): it prints one `golden <dir> <name> <hex>` line per file, and
//! `scripts/write-goldens.py <log>` writes them.
mod common;

use bench_workpiece::error::WorkpieceError;
use bench_workpiece::layers::dose::{DoseLayer, Falloff};
use bench_workpiece::layers::{LayerKind, LayerTileId};
use bench_workpiece::ops::{InitialShape, ResolutionMode, WorkpieceConfig};
use bench_workpiece::shm::contour::contour_surface;
use bench_workpiece::shm::dose_record::{decode_dose_record, encode_dose_record};
use bench_workpiece::shm::record::{decode_header, decode_record, encode_record, RecordGeometry};
use bench_workpiece::shm::surface::{build_heightfield, heightfield_mesh, Heightfield, HeightfieldRegion};
use bench_workpiece::tile::{Tile, TileState, TileView};
use bench_workpiece::types::{Axis, MaterialId, TileId};
use bench_workpiece::TriDexelWorkpiece;
use common::{apply, block, cut, flat};
use glam::{DVec2, DVec3};
use std::fmt::Write as _;
use std::path::PathBuf;

const PITCH: f64 = 0.25;

/// Where a golden file lives: `fixtures/formats/` only, or also the UI test folder (`SBHF` files).
#[derive(Clone, Copy)]
enum Place {
    Fixtures,
    FixturesAndUi,
}

/// One golden file.
struct Golden {
    place: Place,
    name: &'static str,
    bytes: Vec<u8>,
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formats")
}

fn ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/test/golden")
}

/// Compares every file with its golden copies, or writes them with `UPDATE_GOLDEN=1`.
fn check(goldens: &[Golden]) {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    for golden in goldens {
        let dirs = match golden.place {
            Place::Fixtures => vec![fixtures_dir()],
            Place::FixturesAndUi => vec![fixtures_dir(), ui_dir()],
        };
        for dir in dirs {
            let path = dir.join(golden.name);
            if update {
                std::fs::create_dir_all(&dir).expect("golden dir");
                std::fs::write(&path, &golden.bytes).expect("golden write");
                continue;
            }
            let expected = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("{}: {e} (UPDATE_GOLDEN=1 writes it)", path.display()));
            assert!(
                expected == golden.bytes,
                "{}: the encoder no longer writes the golden bytes",
                path.display()
            );
        }
    }
}

fn z_id(u: i32, v: i32) -> TileId {
    TileId { axis: Axis::Z, level: 0, u, v, w: 0 }
}

fn record(wp: &TriDexelWorkpiece, id: TileId) -> Vec<u8> {
    let mut out = Vec::new();
    encode_record(
        wp.tile(&id).expect("tile") as &dyn TileView,
        &RecordGeometry::of(wp.dims(), id),
        1,
        &mut out,
    );
    out
}

/// The record decodes to the same rays, id and version as the source tile.
fn assert_round_trip(tile: &Tile, bytes: &[u8]) {
    let decoded = decode_record(bytes).expect("decodes");
    assert_eq!(decoded.id(), tile.id);
    assert_eq!(decoded.version(), tile.version);
    let count = usize::from(tile.edge()).pow(2);
    for index in 0..count {
        assert_eq!(TileView::ray(&decoded, index), TileView::ray(tile, index), "ray {index}");
    }
}

/// A 16 x 16 x 4 block with a 3 mm flat end mill plunged 2 mm at (4, 4).
fn milled() -> TriDexelWorkpiece {
    let mut wp = block("golden", DVec3::new(16.0, 16.0, 4.0), PITCH);
    apply(&mut wp, &cut(&flat(3.0), DVec3::new(4.0, 4.0, 6.0), DVec3::new(4.0, 4.0, 2.0), PITCH));
    wp
}

/// The `SBTL` records: a uniform tile, a dense tile and an edge tile with absent rays.
fn sbtl_goldens() -> Vec<Golden> {
    let uniform = block("golden", DVec3::new(16.0, 16.0, 4.0), PITCH);
    let id = z_id(1, 1);
    assert!(matches!(uniform.tile(&id).expect("tile").state, TileState::Uniform(Some(_))));
    let uniform_bytes = record(&uniform, id);
    assert_round_trip(uniform.tile(&id).expect("tile"), &uniform_bytes);

    let dense = milled();
    let id = z_id(0, 0);
    assert!(matches!(dense.tile(&id).expect("tile").state, TileState::Dense(_)));
    let dense_bytes = record(&dense, id);
    assert_round_trip(dense.tile(&id).expect("tile"), &dense_bytes);

    // A tile at the lattice edge: rays past the stock are absent (presence bitmap).
    let edge = block("golden", DVec3::new(5.0, 5.0, 4.0), PITCH);
    let id = z_id(0, 0);
    let tile = edge.tile(&id).expect("tile");
    assert!((0..1024).any(|i| TileView::ray(tile, i).is_none()), "absent rays");
    let edge_bytes = record(&edge, id);
    assert_round_trip(tile, &edge_bytes);

    let mut future = edge_bytes.clone();
    future[4] = 3;
    assert!(matches!(decode_header(&future), Err(WorkpieceError::VersionUnsupported(_))));

    vec![
        Golden { place: Place::Fixtures, name: "sbtl_v2_uniform.bin", bytes: uniform_bytes },
        Golden { place: Place::Fixtures, name: "sbtl_v2_dense.bin", bytes: dense_bytes },
        Golden { place: Place::Fixtures, name: "sbtl_v2_edge.bin", bytes: edge_bytes },
    ]
}

fn region(width: u32, height: u32) -> HeightfieldRegion {
    HeightfieldRegion { a0: 0, b0: 0, width, height, level: 0, pitch_mm: PITCH, origin: [0.0; 3] }
}

/// The `SBHF` heightfields (plain and two-material) and one closed `SBMS` mesh.
fn surface_goldens() -> Vec<Golden> {
    let wp = milled();
    let tile = wp.tile(&z_id(0, 0)).expect("tile");
    let plain = build_heightfield(&[tile as &dyn TileView], &region(32, 32), 1);
    let plain_bytes = plain.encode();
    assert_eq!(Heightfield::decode(&plain_bytes).expect("decodes"), plain);

    // Two materials, an empty sample (NaN top) and a step: the layers the UI decoder reads.
    let material = Heightfield {
        width: 3,
        height: 2,
        level: 0,
        epoch: 7,
        version: 42,
        pitch_mm: 0.5,
        origin_x_mm: 10.0,
        origin_y_mm: -2.5,
        top: vec![4.0, 4.0, 2.5, f32::NAN, 3.0, 3.0],
        bottom: vec![0.0, 0.0, 0.0, f32::NAN, 1.0, 0.5],
        material: vec![1, 1, 2, 0, 2, 1],
        upsampled: false,
    };
    let material_bytes = material.encode();
    let back = Heightfield::decode(&material_bytes).expect("decodes");
    assert_eq!(back.material, material.material);
    assert!(back.top[3].is_nan() && back.top[2].to_bits() == 2.5f32.to_bits());

    let mut future = material_bytes.clone();
    future[4] = 3;
    assert!(matches!(Heightfield::decode(&future), Err(WorkpieceError::VersionUnsupported(_))));

    // A level-1 tile (0.5 mm rays) drawn at level 0 (0.25 mm samples): each ray fills 2 x 2 samples.
    let mut cfg = WorkpieceConfig::new(
        "golden",
        DVec3::ZERO,
        DVec3::new(16.0, 16.0, 4.0),
        PITCH,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = 1;
    let mut coarse = TriDexelWorkpiece::create(cfg, 1).expect("workpiece");
    apply(&mut coarse, &cut(&flat(3.0), DVec3::new(4.0, 4.0, 6.0), DVec3::new(4.0, 4.0, 2.0), PITCH));
    let coarse_tile =
        coarse.tile(&TileId { axis: Axis::Z, level: 1, u: 0, v: 0, w: 0 }).expect("level-1 tile");
    let upsampled = build_heightfield(&[coarse_tile as &dyn TileView], &region(24, 24), 1);
    assert!(upsampled.upsampled, "a coarser source tile sets has_upsampled");
    assert_eq!(
        upsampled.top[0].to_bits(),
        upsampled.top[1].to_bits(),
        "a level-1 ray fills two level-0 samples"
    );
    let upsampled_bytes = upsampled.encode();
    assert_eq!(upsampled_bytes[5] & 4, 4, "flag bit 2 in the header");
    assert_eq!(Heightfield::decode(&upsampled_bytes).expect("decodes").top.len(), 24 * 24);

    let small =
        build_heightfield(&[tile as &dyn TileView], &HeightfieldRegion { a0: 12, b0: 12, ..region(6, 6) }, 1);
    vec![
        contour_cube_golden(),
        Golden { place: Place::FixturesAndUi, name: "sbhf_v2_plain.bin", bytes: plain_bytes },
        Golden { place: Place::FixturesAndUi, name: "sbhf_v2_material.bin", bytes: material_bytes },
        Golden { place: Place::Fixtures, name: "sbhf_v2_upsampled.bin", bytes: upsampled_bytes },
        Golden {
            place: Place::Fixtures,
            name: "sbms_v2_closed.bin",
            bytes: heightfield_mesh(&small, true).encode(),
        },
    ]
}

fn contour_cube_golden() -> Golden {
    let workpiece = block("cube", DVec3::splat(2.0 * PITCH), PITCH);
    let views: Vec<&dyn TileView> =
        workpiece.tiles().map(|(_, tile)| tile.as_ref() as &dyn TileView).collect();
    Golden {
        place: Place::Fixtures,
        name: "sbms_v2_cube.bin",
        bytes: contour_surface(&views, workpiece.dims(), 0, 1).encode(),
    }
}

#[test]
#[ignore = "regeneration helper, run on demand"]
fn print_contour_cube_golden() {
    let fixture = contour_cube_golden();
    let mut hex = String::new();
    for byte in fixture.bytes {
        write!(hex, "{byte:02x}").unwrap();
    }
    println!("golden fixtures {} {hex}", fixture.name);
}

/// The dose tile (0, 0) of an 8 x 8 mm layer at 0.25 mm after a 0.5 J Gaussian spot of radius 1 mm at (2, 2).
fn dose_goldens() -> Vec<Golden> {
    let mut layer = DoseLayer::new(DVec2::ZERO, DVec2::new(8.0, 8.0), PITCH);
    layer.add(DVec2::new(2.0, 2.0), 1.0, 0.5, Falloff::Gaussian);
    let id = LayerTileId { layer: LayerKind::Dose, u: 0, v: 0 };
    let mut bytes = Vec::new();
    encode_dose_record(&layer, id, 1, &mut bytes);
    let decoded = decode_dose_record(&bytes).expect("dose record decodes");
    assert_eq!(decoded.id, id);
    let total: f64 = decoded.cells.iter().map(|&d| f64::from(d) * PITCH * PITCH).sum();
    assert!((total - 0.5).abs() < 1e-3, "the record holds the spot's energy: {total}");
    vec![Golden { place: Place::Fixtures, name: "sbtl_v2_dose.bin", bytes }]
}

#[test]
fn sbtl_dose_record_matches_the_golden_file() {
    check(&dose_goldens());
}

#[test]
fn sbtl_records_match_the_golden_files() {
    check(&sbtl_goldens());
}

#[test]
fn sbhf_and_sbms_match_the_golden_files() {
    check(&surface_goldens());
}

/// Prints every golden file as hex for `scripts/write-goldens.py` (remote regeneration).
#[test]
#[ignore = "regeneration helper, run on demand"]
fn print_goldens() {
    for golden in sbtl_goldens().into_iter().chain(surface_goldens()).chain(dose_goldens()) {
        let place = match golden.place {
            Place::Fixtures => "fixtures",
            Place::FixturesAndUi => "fixtures+ui",
        };
        let hex = golden.bytes.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
        println!("golden {place} {} {hex}", golden.name);
    }
}
