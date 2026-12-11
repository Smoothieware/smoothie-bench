//! Ordered, deterministic colour-only sensor effects.
use crate::camera::Camera;
use bench_config::definition::{ColorSpace, SensorEffect};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Parameters {
    values: [f32; 4],
    words: [u32; 4],
}

impl Parameters {
    const fn new(kind: u32, x: f32, y: f32) -> Self {
        Self { values: [x, y, 0.0, 0.0], words: [kind, 0, 0, 0] }
    }

    #[allow(clippy::float_cmp)] // exact comparison of stored values is intended
    fn from_camera(camera: &Camera, sim_time_us: u64) -> Vec<Self> {
        // Stable FNV-1a on the authored camera id, independent of Rust's randomized hashers.
        let camera_id = camera
            .definition
            .id
            .as_str()
            .bytes()
            .fold(0x811c_9dc5u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        let mut passes = Vec::new();
        for effect in &camera.definition.effects {
            match *effect {
                SensorEffect::Exposure { stops, gamma } if stops != 0.0 || gamma != 1.0 => {
                    passes.push(Self::new(1, stops, gamma));
                }
                SensorEffect::GaussianBlur { sigma_px } if sigma_px > 0.0 => {
                    passes.extend([Self::new(2, sigma_px, 0.0), Self::new(3, sigma_px, 0.0)]);
                }
                SensorEffect::Noise { shot, read, seed } if shot > 0.0 || read > 0.0 => {
                    passes.push(Self {
                        values: [shot, read, 0.0, 0.0],
                        words: [4, camera_id ^ seed, sim_time_us as u32, (sim_time_us >> 32) as u32],
                    });
                }
                SensorEffect::Vignette { strength } if strength > 0.0 => {
                    passes.push(Self::new(5, strength, 0.0));
                }
                SensorEffect::ChromaticAberration { strength_px } if strength_px > 0.0 => {
                    passes.push(Self::new(6, strength_px, 0.0));
                }
                _ => {}
            }
        }
        passes
    }
}

pub(super) struct EffectPass {
    layout: wgpu::BindGroupLayout,
    srgb: wgpu::RenderPipeline,
    linear: wgpu::RenderPipeline,
}

impl EffectPass {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera sensor inputs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("camera sensor pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("camera sensor effects"),
            source: wgpu::ShaderSource::Wgsl(include_str!("effects.wgsl").into()),
        });
        let pipeline = |format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("camera sensor effects"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        Self {
            layout,
            srgb: pipeline(wgpu::TextureFormat::Rgba8UnormSrgb),
            linear: pipeline(wgpu::TextureFormat::Rgba8Unorm),
        }
    }

    pub(super) fn color_format(camera: &Camera) -> wgpu::TextureFormat {
        match camera.definition.image.color_space {
            ColorSpace::Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
            ColorSpace::Linear => wgpu::TextureFormat::Rgba8Unorm,
        }
    }

    pub(super) fn record(
        &self,
        context: (&wgpu::Device, &mut wgpu::CommandEncoder),
        camera: &Camera,
        sim_time_us: u64,
        source: &wgpu::Texture,
    ) -> Option<wgpu::Texture> {
        let parameters = Parameters::from_camera(camera, sim_time_us);
        if parameters.is_empty() {
            return None;
        }
        let (device, encoder) = context;
        let pingpong = [0, 1].map(|_| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("camera sensor effects"),
                size: source.size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: Self::color_format(camera),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let views =
            pingpong.each_ref().map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default()));
        let mut input = &source.create_view(&wgpu::TextureViewDescriptor::default());
        let pipeline = match camera.definition.image.color_space {
            ColorSpace::Srgb => &self.srgb,
            ColorSpace::Linear => &self.linear,
        };
        let last = (parameters.len() - 1) % 2;
        for (index, parameters) in parameters.into_iter().enumerate() {
            let output = &views[index % 2];
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("camera effect parameters"),
                contents: bytemuck::bytes_of(&parameters),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("camera sensor inputs"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(input) },
                ],
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("camera sensor effect"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: output,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bindings, &[]);
                pass.draw(0..3, 0..1);
            }
            input = output;
        }
        pingpong.into_iter().nth(last)
    }
}
