//! Deterministic stock and camera fixtures shared by the golden image commands.
use bench_config::definition::{
    CameraDefinition, CameraMount, ImageSettings, Lens, LightingOverride, SensorEffect, Shape,
};
use bench_render::camera::Camera;
use bench_render::encode::Images;
use bench_render::gpu::{RenderPasses, Renderer, WorkpieceDraw};
use bench_render::scene::{Node, Scene};
use bench_render::tiles::{copy_mesh, MeshCache, TileCache};
use bench_types::resolution::ViewportPx;
use bench_types::workpiece::WorkpieceSummary;
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{EditOp, InitialShape, StampSweep, SweepPath, WorkpieceConfig};
use bench_workpiece::resolution::view::ViewState;
use bench_workpiece::shm::record::{encode_record, RecordGeometry};
use bench_workpiece::shm::store_reader::StoreReader;
use bench_workpiece::shm::store_writer::{StoreWriter, TileUpdate};
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::Pose;
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::{MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DAffine3, DVec3};

pub const NAMES: [&str; 8] = [
    "empty_bed",
    "block_100x80x25",
    "pocket_circular",
    "ball_cut_surface",
    "overhang_print",
    "milled_then_printed",
    "tool_cam_ring_light",
    "ortho_top",
];
const PITCH_MM: f64 = 1.0;
const SIZE: DVec3 = DVec3::new(100.0, 80.0, 25.0);
const IMAGE_SIZE: [u32; 2] = [320, 256];
const CENTER: DVec3 = DVec3::new(50.0, 40.0, 0.0);

pub fn render(renderer: &Renderer, name: &str) -> Result<Images, String> {
    if !NAMES.contains(&name) {
        return Err(format!("unknown scene {name:?}"));
    }
    let materials = MaterialTable::builtin();
    let material = |id: &str| {
        materials
            .by_name(id)
            .map(|material| material.id)
            .ok_or_else(|| format!("missing built-in material {id:?}"))
    };
    let aluminum = material("aluminum_6061")?;
    let pla = material("pla")?;
    let stock = make_stock(name, aluminum, pla)?;
    let (definition, mount) = camera(name);
    let camera = Camera::from_mount(&definition, mount, None)?;
    let scene = Scene {
        nodes: vec![Node {
            id: "bed".into(),
            label: 0x07_0001,
            shape: Shape::Box { size: [200.0, 180.0, 2.0] },
            color: [0.19, 0.22, 0.25, 1.0],
            transform: DAffine3::from_translation(CENTER - DVec3::Z * 1.5).to_cols_array(),
        }],
        light_direction: [0.4, -0.5, -0.85],
        part_transform: DAffine3::IDENTITY.to_cols_array(),
        meshes: std::collections::BTreeMap::default(),
    };
    let _writer;
    let contour;
    let material_colors = std::collections::BTreeMap::default();
    let workpiece = if let Some(stock) = stock {
        let (writer, reader) = publish(&stock)?;
        _writer = writer;
        let [width, height] = camera.size;
        let view = ViewState::new(&camera.view_in_part(DAffine3::IDENTITY), ViewportPx { width, height })
            .ok_or("invalid fixture camera frustum")?;
        let stats = stock.stats();
        let summary = WorkpieceSummary {
            id: name.into(),
            name: name.into(),
            full_pitch_mm: PITCH_MM,
            mode: "full".into(),
            bounds_min_mm: [0.0; 3],
            bounds_max_mm: SIZE.to_array(),
            origin_in_machine_mm: [0.0; 3],
            cell_edge_mm: stock.dims().cell_side(),
            tile_edge_nominal: 32,
            tile_count_allocated: stats.tiles,
            memory_bytes: stats.memory_bytes,
            materials_present: vec![],
            epoch: stats.epoch,
            version: stats.version,
            volume_mm3: 0.0,
            removed_mm3: 0.0,
            added_mm3: None,
            milling_removed_mm3: None,
            milling_tip_part_mm: None,
            checksum: format!("{:016x}", stock.checksum()),
            frame: "part".into(),
            notes: vec![],
        };
        let mut tiles = TileCache::default();
        let mut meshes = MeshCache::default();
        contour = copy_mesh((&mut tiles, &mut meshes), &reader, &summary, &view, true, 1.25)?;
        let cached = copy_mesh((&mut tiles, &mut meshes), &reader, &summary, &view, true, 1.25)?;
        if !cached.mesh_cache_hit || cached.tile_cache_hits == 0 || cached.tile_bytes_copied != 0 {
            return Err(format!(
                "{name}: stable second capture failed to reuse the published mesh and tiles"
            ));
        }
        Some(WorkpieceDraw {
            meshes: &contour.meshes,
            materials: &materials,
            material_colors: &material_colors,
            machine_from_stock: DAffine3::IDENTITY,
        })
    } else {
        None
    };
    let images = renderer.render(
        &scene,
        &camera,
        workpiece,
        1000,
        RenderPasses { color: true, depth: true, segmentation: true, normals: false },
    )?;
    verify_geometry(name, &images)?;
    Ok(images)
}

fn make_stock(
    name: &str,
    aluminum: MaterialId,
    pla: MaterialId,
) -> Result<Option<TriDexelWorkpiece>, String> {
    let initial = match name {
        "empty_bed" => return Ok(None),
        "overhang_print" => InitialShape::Empty,
        _ => InitialShape::Block { material: aluminum },
    };
    let config = WorkpieceConfig::new(name, DVec3::ZERO, SIZE, PITCH_MM, initial);
    let mut stock = TriDexelWorkpiece::create(config, 1).map_err(|error| error.to_string())?;
    let mut apply = |operation| {
        stock
            .apply(&operation, SimTime(0), &ChangeSource::Process("golden".into()))
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    let print = |min, max| EditOp::AddBox { min, max, material: pla, tag: TagId(0) };
    match name {
        "pocket_circular" | "tool_cam_ring_light" => {
            let tip = CENTER + DVec3::Z * 20.0;
            apply(cut(ToolProfile::flat(40.0, 20.0, 40.0, 50.0), tip, tip))?;
        }
        "ball_cut_surface" => {
            for y in (18..66).step_by(7) {
                let a = DVec3::new(18.0, f64::from(y), 19.0);
                let b = DVec3::new(82.0, f64::from(y), 19.0);
                apply(cut(ToolProfile::ball(10.0, 20.0, 10.0, 50.0, 0.02), a, b))?;
            }
        }
        "overhang_print" => {
            apply(print(DVec3::new(12.0, 28.0, 0.0), DVec3::new(24.0, 52.0, 19.0)))?;
            apply(print(DVec3::new(76.0, 28.0, 0.0), DVec3::new(88.0, 52.0, 19.0)))?;
            apply(print(DVec3::new(12.0, 28.0, 19.0), DVec3::new(88.0, 52.0, 25.0)))?;
        }
        "milled_then_printed" => {
            apply(EditOp::SubtractBox {
                min: DVec3::new(20.0, 25.0, 15.0),
                max: DVec3::new(80.0, 55.0, 30.0),
            })?;
            apply(print(DVec3::new(24.0, 28.0, 15.0), DVec3::new(47.0, 52.0, 24.0)))?;
        }
        _ => {}
    }
    Ok(Some(stock))
}

fn cut(profile: ToolProfile, start: DVec3, end: DVec3) -> EditOp {
    EditOp::Subtract {
        sweep: StampSweep {
            body: StampBody::revolved(profile),
            path: SweepPath {
                start: Pose::new(start, DVec3::Z),
                end: Pose::new(end, DVec3::Z),
                max_substep_mm: PITCH_MM / 2.0,
            },
            tag: TagId(0),
        },
    }
}

fn publish(stock: &TriDexelWorkpiece) -> Result<(StoreWriter, StoreReader), String> {
    let mut writer = StoreWriter::create(1, 1, 1 << 20).map_err(|error| error.to_string())?;
    let records = stock
        .tiles()
        .map(|(id, tile)| {
            let mut bytes = Vec::new();
            encode_record(tile.as_ref(), &RecordGeometry::of(stock.dims(), *id), 1, &mut bytes);
            TileUpdate { id: *id, version: tile.version, record: Some(bytes) }
        })
        .collect::<Vec<_>>();
    writer.publish(&records, stock.version()).map_err(|error| error.to_string())?;
    let announcement = writer.full_announcement();
    let mut reader = StoreReader::open(
        announcement.directory.ok_or("unannounced directory")?,
        announcement.slots.ok_or("unannounced reader slots")?,
    )
    .map_err(|error| error.to_string())?;
    for (index, descriptor) in announcement.segments {
        reader.add_segment(index, descriptor).map_err(|error| error.to_string())?;
    }
    Ok((writer, reader))
}

fn camera(name: &str) -> (CameraDefinition, DAffine3) {
    let ortho = matches!(name, "pocket_circular" | "ortho_top");
    let ring = name == "tool_cam_ring_light";
    let mount = if ring {
        CameraMount::ToolCarrier { offset_mm: [0.0; 3], rotation_deg: [0.0; 3] }
    } else {
        CameraMount::World {
            position_mm: if ortho { [50.0, 40.0, 160.0] } else { [143.0, -135.0, 129.0] },
            look_at_mm: CENTER.to_array(),
            up: if ortho { DVec3::Y } else { DVec3::Z }.to_array(),
        }
    };
    let lens = if ortho {
        Lens::Orthographic { width_mm: 160.0, near_mm: 0.5, far_mm: 800.0 }
    } else {
        Lens::Pinhole {
            fov_vertical_deg: Some(if ring { 66.0 } else { 42.0 }),
            intrinsics: None,
            distortion: None,
            near_mm: 0.5,
            far_mm: 800.0,
        }
    };
    let lighting = if ring {
        LightingOverride::Ring { radius_mm: 22.0, intensity: 1.02 }
    } else {
        LightingOverride::Scene
    };
    let world_from_mount =
        if ring { DAffine3::from_translation(CENTER + DVec3::Z * 90.0) } else { DAffine3::IDENTITY };
    (
        CameraDefinition {
            id: bench_config::definition::CameraId(name.into()),
            name: name.into(),
            mount,
            lens,
            image: ImageSettings { width: IMAGE_SIZE[0], height: IMAGE_SIZE[1], ..ImageSettings::default() },
            effects: if ring {
                vec![SensorEffect::Noise { shot: 0.002, read: 0.006, seed: 35 }]
            } else {
                vec![]
            },
            lighting,
            enabled: true,
        },
        world_from_mount,
    )
}

fn verify_geometry(name: &str, images: &Images) -> Result<(), String> {
    if images.depth_mm.iter().zip(&images.labels).any(|(depth, id)| depth.is_finite() != (*id != 0)) {
        return Err(format!("{name}: depth and segmentation disagree"));
    }
    let width = images.size[0] as usize;
    let center = images.size[1] as usize / 2 * width + width / 2;
    let depth = &images.depth_mm;
    match name {
        "pocket_circular" => {
            let cut_depth = depth[center] - depth[center + 55];
            if !cut_depth.is_finite() || (cut_depth - 5.0).abs() > 0.071 {
                return Err(format!("{name}: pocket depth is {cut_depth} mm, expected 5 mm"));
            }
        }
        "ortho_top" => {
            let label = images.labels[center];
            let start = center - width / 2;
            let pixels = images.labels[start..start + width].iter().filter(|&&id| id == label).count();
            if pixels.abs_diff(200) > 2 || !depth[center].is_finite() || (depth[center] - 135.0).abs() > 0.071
            {
                return Err(format!(
                    "{name}: center depth is {} mm and stock is {pixels} px, expected 135 mm and 200 px",
                    depth[center]
                ));
            }
        }
        _ => {}
    }
    Ok(())
}
