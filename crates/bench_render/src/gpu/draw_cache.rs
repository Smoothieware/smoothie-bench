//! Reuse an uploaded draw list while its camera, geometry and material inputs agree.
use super::{geometry, lighting, Vertex, WorkpieceDraw};
use crate::{
    camera::Camera,
    scene::{Node, Scene},
};
use bench_config::definition::CameraProjection;
use bench_workpiece::{materials::MaterialTable, shm::surface::SurfaceMesh};
use glam::{DAffine3, DVec3};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Weak},
};
use wgpu::util::DeviceExt;

const MAX_CAMERAS: usize = 2;
const MAX_RETAINED_VERTEX_BYTES: u64 = 128 * 1024 * 1024;

#[derive(PartialEq)]
struct CameraKey {
    world_from_camera_metres: [[f64; 4]; 4],
    intrinsics: [[f64; 3]; 3],
    size: [u32; 2],
    projection: CameraProjection,
    planes_mm: [f64; 2],
}

impl From<&Camera> for CameraKey {
    fn from(camera: &Camera) -> Self {
        Self {
            world_from_camera_metres: camera.world_from_camera_metres,
            intrinsics: camera.k,
            size: camera.size,
            projection: camera.projection,
            planes_mm: [camera.near_mm, camera.far_mm],
        }
    }
}

struct WorkpieceKey {
    meshes: Vec<Weak<SurfaceMesh>>,
    materials: MaterialTable,
    colors: BTreeMap<u8, [u8; 3]>,
    pose: DAffine3,
}

impl WorkpieceKey {
    fn matches(&self, piece: &WorkpieceDraw<'_>) -> bool {
        self.pose == piece.machine_from_stock
            && &self.materials == piece.materials
            && &self.colors == piece.material_colors
            && self.meshes.len() == piece.meshes.len()
            && self
                .meshes
                .iter()
                .zip(piece.meshes)
                .all(|(stored, current)| stored.as_ptr() == Arc::as_ptr(current))
    }
}

struct Key {
    camera: CameraKey,
    nodes: Vec<Node>,
    light: [f64; 3],
    workpiece: Option<WorkpieceKey>,
}

impl Key {
    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    fn matches(&self, scene: &Scene, camera: &Camera, mesh: Option<&WorkpieceDraw<'_>>) -> bool {
        scene.meshes.is_empty()
            && self.camera == CameraKey::from(camera)
            && self.light == scene.light_direction
            && self.nodes == scene.nodes
            && match (&self.workpiece, mesh) {
                (Some(stored), Some(current)) => stored.matches(current),
                (None, None) => true,
                _ => false,
            }
    }
}

pub(super) struct Draw {
    camera_id: String,
    key: Option<Key>,
    pub buffer: Option<wgpu::Buffer>,
    pub count: u32,
    pub shadow: Option<[[f32; 4]; 4]>,
    pub serial: u64,
}

#[derive(Default)]
pub(super) struct Cache {
    draws: VecDeque<Draw>,
    serial: u64,
}

impl Cache {
    pub(super) fn clear(&mut self) {
        self.draws.clear();
    }

    pub(super) fn get(
        &mut self,
        device: &wgpu::Device,
        scene: &Scene,
        camera: &Camera,
        mesh: Option<WorkpieceDraw<'_>>,
    ) -> Result<&Draw, String> {
        let camera_id = camera.definition.id.as_str();
        if let Some(index) = self.draws.iter().position(|draw| draw.camera_id == camera_id) {
            let draw = self.draws.remove(index).expect("camera draw present");
            if draw.key.as_ref().is_some_and(|key| key.matches(scene, camera, mesh.as_ref())) {
                self.draws.push_back(draw);
                return Ok(self.draws.back().expect("camera draw reused"));
            }
        }
        // Mesh assets on disk are mutable independently of the live machine definition.
        let key = scene.meshes.is_empty().then(|| Key {
            camera: CameraKey::from(camera),
            nodes: scene.nodes.clone(),
            light: scene.light_direction,
            workpiece: mesh.as_ref().map(|piece| WorkpieceKey {
                pose: piece.machine_from_stock,
                meshes: piece.meshes.iter().map(Arc::downgrade).collect(),
                materials: piece.materials.clone(),
                colors: piece.material_colors.clone(),
            }),
        });
        let vertices = geometry::vertices(scene, camera, mesh)?;
        let count = u32::try_from(vertices.len()).map_err(|_| "too many camera vertices")?;
        let bytes = u64::from(count) * size_of::<Vertex>() as u64;
        if bytes > device.limits().max_buffer_size {
            return Err("camera vertex buffer exceeds the adapter limit".into());
        }
        let toward_light =
            -camera.direction(DVec3::from_array(scene.light_direction)).as_vec3().normalize_or_zero();
        let shadow =
            lighting::shadow_projection(&vertices, toward_light).map(|matrix| matrix.to_cols_array_2d());
        let mut used =
            self.draws.iter().filter_map(|draw| draw.buffer.as_ref()).map(wgpu::Buffer::size).sum::<u64>();
        while !self.draws.is_empty()
            && (self.draws.len() >= MAX_CAMERAS || used + bytes > MAX_RETAINED_VERTEX_BYTES)
        {
            if let Some(buffer) = self.draws.pop_front().and_then(|draw| draw.buffer) {
                used -= buffer.size();
            }
        }
        let buffer = (!vertices.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("camera geometry"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        self.serial = self.serial.wrapping_add(1);
        self.draws.push_back(Draw {
            camera_id: camera_id.into(),
            key,
            buffer,
            count,
            shadow,
            serial: self.serial,
        });
        Ok(self.draws.back().expect("camera draw populated"))
    }
}
