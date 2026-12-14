//! Camera-relative light uniforms and a reusable directional shadow map.
use super::{draw_cache::Draw, vertex_layout, Vertex};
use crate::{camera::Camera, scene::Scene};
use bench_config::definition::{CameraLight, CameraProjection, LightingOverride};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3, Vec4};
use std::cell::Cell;
use wgpu::util::DeviceExt;

const SHADOW_SIZE: u32 = 2048;
const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LocalLight {
    position_intensity: [f32; 4],
    direction_outer_cos: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    shadow_clip_from_camera: [[f32; 4]; 4],
    // Ambient, number of local lights, whether to use the shadow map, orthographic projection.
    mode: [f32; 4],
    key_intensity: [f32; 4],
    fill_intensity: [f32; 4],
    lights: [LocalLight; 16],
}

pub(super) struct Lighting {
    pub pipeline_layout: wgpu::PipelineLayout,
    layout: wgpu::BindGroupLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_layout: wgpu::BindGroupLayout,
    depth: wgpu::TextureView,
    shadow_serial: Cell<Option<u64>>,
    comparison_sampler: wgpu::Sampler,
}

impl Lighting {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera lighting"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("camera lighting pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow map transform"),
            entries: &[uniform_entry(wgpu::ShaderStages::VERTEX)],
        });
        let shadow_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("camera shadow pipeline layout"),
            bind_group_layouts: &[&shadow_layout],
            push_constant_ranges: &[],
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("camera shadow map"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shadow.wgsl").into()),
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("camera shadow map"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[vertex_layout()],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: SHADOW_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview: None,
            cache: None,
        });
        let depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("camera shadow depth"),
                size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SHADOW_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let comparison_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("camera shadow compare"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Self {
            pipeline_layout,
            layout,
            shadow_pipeline,
            shadow_layout,
            depth,
            shadow_serial: Cell::new(None),
            comparison_sampler,
        }
    }

    pub(super) fn record(
        &self,
        context: (&wgpu::Device, &mut wgpu::CommandEncoder),
        camera: &Camera,
        scene: &Scene,
        draw: &Draw,
    ) -> wgpu::BindGroup {
        let (device, encoder) = context;
        let mut data = Uniforms::zeroed();
        data.mode[3] =
            f32::from(u8::from(matches!(camera.projection, CameraProjection::Orthographic { .. })));
        match &camera.definition.lighting {
            LightingOverride::Scene => {
                let key =
                    -camera.direction(DVec3::from_array(scene.light_direction)).as_vec3().normalize_or_zero();
                let fill = camera.direction(DVec3::new(0.7, 0.4, 0.6)).as_vec3().normalize_or_zero();
                data.mode[0] = 0.35;
                data.key_intensity = key.extend(2.5).to_array();
                data.fill_intensity = fill.extend(0.6).to_array();
                if let Some((shadow, buffer)) = draw.shadow.zip(draw.buffer.as_ref()) {
                    data.mode[2] = 1.0;
                    data.shadow_clip_from_camera = shadow;
                    if self.shadow_serial.get() != Some(draw.serial) {
                        self.record_shadow(device, encoder, &shadow, buffer, draw.count);
                        self.shadow_serial.set(Some(draw.serial));
                    }
                }
            }
            LightingOverride::Camera { lights, ambient } => {
                data.mode[0] = *ambient;
                data.mode[1] = lights.len().min(data.lights.len()) as f32;
                for (target, light) in data.lights.iter_mut().zip(lights) {
                    *target = local_light(camera, light);
                }
            }
            LightingOverride::Ring { radius_mm, intensity } => {
                const EMITTERS: usize = 8;
                data.mode[0] = 0.05;
                data.mode[1] = EMITTERS as f32;
                let radius = *radius_mm as f32;
                for (index, target) in data.lights.iter_mut().take(EMITTERS).enumerate() {
                    let (y, x) = (index as f32 * std::f32::consts::TAU / EMITTERS as f32).sin_cos();
                    *target = LocalLight {
                        position_intensity: [x * radius, y * radius, 0.0, *intensity / EMITTERS as f32],
                        direction_outer_cos: [0.0, 0.0, 1.0, 0.5],
                    };
                }
            }
        }
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera light parameters"),
            contents: bytemuck::bytes_of(&data),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera lighting"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.comparison_sampler),
                },
            ],
        })
    }

    fn record_shadow(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        matrix: &[[f32; 4]; 4],
        geometry: &wgpu::Buffer,
        count: u32,
    ) {
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera shadow transform"),
            contents: bytemuck::bytes_of(matrix),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera shadow transform"),
            layout: &self.shadow_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("camera shadow map"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, &inputs, &[]);
        pass.set_vertex_buffer(0, geometry.slice(..));
        pass.draw(0..count, 0..1);
    }
}

fn uniform_entry(visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn local_light(camera: &Camera, light: &CameraLight) -> LocalLight {
    let (position, intensity, direction, outer_cos) = match *light {
        CameraLight::Point { position_mm, intensity } => (position_mm, intensity, DVec3::ZERO, -1.0),
        CameraLight::Spot { position_mm, direction, angle_deg, intensity } => {
            (position_mm, intensity, DVec3::from_array(direction), angle_deg.to_radians().cos())
        }
    };
    let position = camera.world_from_mount.transform_point3(DVec3::from_array(position));
    let direction = camera.world_from_mount.transform_vector3(direction).normalize_or_zero();
    LocalLight {
        position_intensity: camera.point(position).as_vec3().extend(intensity).to_array(),
        direction_outer_cos: camera.direction(direction).as_vec3().extend(outer_cos).to_array(),
    }
}

pub(super) fn shadow_projection(vertices: &[Vertex], to_key: Vec3) -> Option<Mat4> {
    if vertices.is_empty() || to_key == Vec3::ZERO {
        return None;
    }
    let forward = -to_key;
    let reference = if forward.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let right = forward.cross(reference).normalize();
    let up = right.cross(forward);
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = -min;
    for vertex in vertices {
        let position = Vec3::from_array(vertex.position_camera);
        let point = Vec3::new(right.dot(position), up.dot(position), forward.dot(position));
        // The floor (label class 5) only receives shadows. A directional shadow has its caster's
        // light-plane position, so only casters set the map's width and height: including the
        // ten-metre floor there would leave a few texels for the whole machine.
        let is_floor = vertex.label >> 16 == 5;
        if !is_floor {
            min = min.min(point);
            max = max.max(point);
        }
        min.z = min.z.min(point.z);
        max.z = max.z.max(point.z);
    }
    if !(min.x.is_finite() && min.y.is_finite()) {
        return None;
    }
    // Leave one millimetre around the state-dependent bounds for PCF and the outermost geometry.
    min -= Vec3::ONE;
    max += Vec3::ONE;
    let span = max - min;
    let scale = Vec3::new(2.0, 2.0, 1.0) / span;
    let offset = Vec3::new(-1.0, -1.0, 0.0) - min * scale;
    let rows = Mat4::from_cols(
        (right * scale.x).extend(offset.x),
        (up * scale.y).extend(offset.y),
        (forward * scale.z).extend(offset.z),
        Vec4::W,
    );
    Some(rows.transpose())
}
