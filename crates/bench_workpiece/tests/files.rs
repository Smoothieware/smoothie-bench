//! Export and import tests (plan 04 WP-30): `.sbwp` round trip and corruption, STL and heightmap PNG.
mod common;

use bench_workpiece::export::{decode_sbwp, encode_heightmap_png, encode_sbwp, encode_slice_png, encode_stl};
use bench_workpiece::sbwp::inspect_sbwp;
use bench_workpiece::Axis;
use common::{apply, block, face_and_pocket};
use glam::DVec3;

fn milled() -> bench_workpiece::TriDexelWorkpiece {
    let mut wp = block("files", DVec3::new(40.0, 40.0, 20.0), 0.25);
    for op in &face_and_pocket(0.25).0 {
        apply(&mut wp, op);
    }
    wp
}

#[test]
fn sbwp_round_trips_tiles_and_op_log() {
    let wp = milled();
    let bytes = encode_sbwp(&wp);
    assert_eq!(inspect_sbwp(&bytes).expect("inspect"), *wp.dims());
    let back = decode_sbwp(&bytes, 7).expect("decode");
    assert_eq!(back.checksum(), wp.checksum());
    assert_eq!(back.op_log().to_vec(), wp.op_log().to_vec());
    assert_eq!(encode_sbwp(&back), bytes, "re-encoding is byte-identical");
}

#[test]
fn corrupt_or_foreign_sbwp_files_are_refused_with_stable_codes() {
    let bytes = encode_sbwp(&milled());
    for at in [8, 17, bytes.len() / 3, bytes.len() / 2, bytes.len() - 1] {
        let mut corrupt = bytes.clone();
        corrupt[at] ^= 0x40;
        assert_eq!(decode_sbwp(&corrupt, 1).err().map(|e| e.code()), Some("WP_FILE_CORRUPT"));
        assert_eq!(inspect_sbwp(&corrupt).err().map(|e| e.code()), Some("WP_FILE_CORRUPT"));
    }
    let mut future = encode_sbwp(&milled());
    future[7] = b'9';
    assert_eq!(decode_sbwp(&future, 1).err().map(|e| e.code()), Some("WP_VERSION_UNSUPPORTED"));
    assert_eq!(inspect_sbwp(&future).err().map(|e| e.code()), Some("WP_VERSION_UNSUPPORTED"));
    assert_eq!(decode_sbwp(b"hello", 1).err().map(|e| e.code()), Some("WP_FILE_CORRUPT"));
}

#[test]
fn stl_is_a_closed_mesh_of_the_part() {
    let wp = milled();
    let stl = encode_stl(&wp).expect("STL");
    let triangles = u32::from_le_bytes(stl[80..84].try_into().expect("count")) as usize;
    assert!(triangles > 0);
    assert_eq!(stl.len(), 84 + triangles * 50);
    // Volume by the divergence theorem matches the part volume to within the mesh discretisation.
    let mut volume = 0.0;
    for t in 0..triangles {
        let at = 84 + t * 50 + 12;
        let v = |k: usize| {
            let f = |c: usize| {
                f64::from(f32::from_le_bytes(
                    stl[at + k * 12 + c * 4..at + k * 12 + c * 4 + 4].try_into().expect("f32"),
                ))
            };
            DVec3::new(f(0), f(1), f(2))
        };
        volume += v(0).dot(v(1).cross(v(2))) / 6.0;
    }
    let part = wp.volume().total_mm3;
    assert!((volume - part).abs() / part < 0.01, "stl {volume} vs part {part}");
}

#[test]
fn heightmap_png_is_sixteen_bit_with_the_part_range() {
    let wp = milled();
    let (png_bytes, z_min, z_max) = encode_heightmap_png(&wp).expect("png");
    assert_eq!((z_min, z_max), (0.0, 20.0));
    let decoder = png::Decoder::new(png_bytes.as_slice());
    let mut reader = decoder.read_info().expect("header");
    let info = reader.info().clone();
    assert_eq!(info.bit_depth, png::BitDepth::Sixteen);
    let mut buf = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut buf).expect("frame");
    // The centre of the slot (x 20, y 20) is at z 16: 0.8 of the range.
    let (w, h) = (info.width as usize, info.height as usize);
    let (i, j) = ((20.0 / 0.25) as usize, h - 1 - (20.0 / 0.25) as usize);
    let at = (j * w + i) * 2;
    let value = f64::from(u16::from_be_bytes([buf[at], buf[at + 1]])) / 65535.0 * 20.0;
    assert!((value - 16.0).abs() < 0.01, "height {value}");
}

#[test]
fn slice_png_preserves_material_indices_and_palette() {
    let wp = block("slice", DVec3::splat(8.0), 1.0);
    let bytes = encode_slice_png(&wp, Axis::Z, 3.0, true, true).unwrap();
    let mut reader = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
    let info = reader.info();
    assert_eq!(info.color_type, png::ColorType::Indexed);
    assert_eq!(info.trns.as_deref(), Some(&[0][..]));
    assert_eq!(&info.palette.as_deref().unwrap()[3..6], &wp.config().materials.entries[1].color_srgb,);
    let mut data = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut data).unwrap();
    assert_eq!((frame.width, frame.height), (5, 5));
    assert_eq!(data, wp.slice(Axis::Z, 3.0, true, true).unwrap().material_ids);
}

#[test]
fn atomic_export_replaces_only_the_destination() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("stock.sbwp");
    let unrelated = directory.path().join("stock.tmp-write");
    std::fs::write(&unrelated, b"independent file").unwrap();
    bench_workpiece::export::write_atomic(&destination, b"first").unwrap();
    bench_workpiece::export::write_atomic(&destination, b"second").unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), b"second");
    assert_eq!(std::fs::read(&unrelated).unwrap(), b"independent file");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn stl_defaults_to_full_resolution_for_optimized_parts() {
    use bench_types::SimTime;
    use bench_workpiece::export::encode_stl_at_level;
    let mut wp = milled();
    let baseline = encode_stl(&wp).unwrap();
    wp.force_uniform_level(2, SimTime::ZERO).unwrap();
    assert_eq!(encode_stl(&wp).unwrap(), baseline);
    let reduced = encode_stl_at_level(&wp, 2).unwrap();
    assert!(reduced.len() < baseline.len());
    assert_eq!(wp.cell_levels().default_level(), 2);
}

#[test]
fn snapshots_retain_tag_definitions_and_edit_times() {
    use bench_types::SimTime;
    use bench_workpiece::journal::ChangeSource;
    use bench_workpiece::materials::TagKind;
    use bench_workpiece::ops::EditOp;
    use bench_workpiece::types::MaterialId;
    let mut wp = block("tagged", DVec3::splat(4.0), 0.25);
    let (tag, _) = wp.tags_mut().allocate(TagKind::Printed, Some(4), "extruder");
    let edit =
        EditOp::AddBox { min: DVec3::splat(1.0), max: DVec3::splat(2.0), material: MaterialId(1), tag };
    wp.apply(&edit, SimTime(912_000), &ChangeSource::User).unwrap();
    let snapshot = encode_sbwp(&wp);
    let rebuilt = decode_sbwp(&snapshot, 4).unwrap();
    assert_eq!(wp.tags(), rebuilt.tags());
    assert_eq!(rebuilt.op_log().get(1).unwrap().sim_time_us, 912_000);
    assert_eq!(encode_sbwp(&rebuilt), snapshot);
}

#[test]
fn snapshots_restore_dose_and_open_plot_strokes() {
    use bench_types::SimTime;
    use bench_workpiece::journal::ChangeSource;
    use bench_workpiece::layers::dose::Falloff;
    use bench_workpiece::layers::plotter::PenStyle;
    use bench_workpiece::layers::LayerOp;
    use glam::DVec2;
    let mut wp = block("layers", DVec3::splat(8.0), 0.25);
    wp.apply_layer(
        &LayerOp::AddDose {
            center: DVec2::new(3.0, 2.0),
            radius_mm: 1.0,
            joules: 2.0,
            falloff: Falloff::Gaussian,
        },
        SimTime::ZERO,
        &ChangeSource::User,
    )
    .unwrap();
    wp.apply_layer(
        &LayerOp::PlotAppend {
            sheet: 2,
            pen: PenStyle { pen_id: 3, color_srgb: [1, 7, 55], width_mm: 0.35 },
            points: vec![[1.0, 2.0, 3.0], [2.0, 2.0, 3.0], [2.0, 1.0, 3.0]],
            pen_down: true,
        },
        SimTime::ZERO,
        &ChangeSource::User,
    )
    .unwrap();

    let bytes = encode_sbwp(&wp);
    let decoded = decode_sbwp(&bytes, 2).unwrap();
    assert_eq!(decoded.layers().plotter.sheets, wp.layers().plotter.sheets);
    assert!(decoded.layers().plotter.sheets[&2].open.is_some());
    for (id, tile) in &wp.layers().dose.tiles {
        assert_eq!(decoded.layers().dose.tiles[id].cells, tile.cells);
    }
    assert_eq!(encode_sbwp(&decoded), bytes);
}

#[test]
fn snapshots_retain_resolution_overrides_for_empty_cells() {
    use bench_types::SimTime;
    use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
    use bench_workpiece::types::CellId;
    use bench_workpiece::TriDexelWorkpiece;
    let config = WorkpieceConfig::new("empty", DVec3::ZERO, DVec3::splat(2.0), 0.25, InitialShape::Empty);
    let mut wp = TriDexelWorkpiece::create(config, 1).unwrap();
    let cell = CellId { x: 0, y: 0, z: 0 };
    wp.set_cell_level_now(cell, 1, SimTime::ZERO).unwrap();
    assert_eq!(wp.tiles().count(), 0);
    let decoded = decode_sbwp(&encode_sbwp(&wp), 3).unwrap();
    assert_eq!(decoded.level_of(cell), 1);
}

#[test]
fn a_saved_file_can_be_used_as_initial_stock() {
    use bench_workpiece::export::write_atomic;
    use bench_workpiece::ops::InitialShape;
    use bench_workpiece::TriDexelWorkpiece;
    let workpiece = milled();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("stock.sbwp");
    write_atomic(&path, &encode_sbwp(&workpiece)).unwrap();
    let mut config = workpiece.config().clone();
    config.id = "imported".into();
    config.initial = InitialShape::FromWorkpieceFile { path };
    let loaded = TriDexelWorkpiece::create(config, 3).unwrap();
    assert_eq!(loaded.config().id, "imported");
    assert_eq!(loaded.checksum(), workpiece.checksum());
    assert_eq!(loaded.journal().epoch(), 3);
}
