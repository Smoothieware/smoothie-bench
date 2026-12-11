//! GPU sampling of the calibrated lens, including typed nearest-neighbour data attachments.
use crate::camera::Camera;
use crate::optics::RasterBounds;
use bench_config::definition::{BackgroundKind, ColorSpace};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Parameters {
    calibration: [f32; 4],
    mapping: [f32; 4],
    coefficients: [f32; 4],
    settings: [f32; 4],
    background: [f32; 4],
}

impl Parameters {
    fn new(camera: &Camera, raster: &RasterBounds) -> Self {
        let [[fx, skew, cx], [_, fy, cy], _] = camera.k;
        let distortion = raster.distortion.unwrap_or_default();
        let gradient = matches!(camera.definition.image.background, BackgroundKind::Gradient);
        Self {
            calibration: [fx, fy, cx, cy].map(|value| value as f32),
            mapping: [
                skew as f32,
                raster.offset[0] as f32,
                raster.offset[1] as f32,
                f32::from(raster.supersample),
            ],
            coefficients: [distortion.k1, distortion.k2, distortion.k3, distortion.p1]
                .map(|value| value as f32),
            settings: [
                distortion.p2 as f32,
                camera.size[1] as f32,
                f32::from(u8::from(gradient)),
                f32::from(u8::from(raster.distortion.is_some())),
            ],
            background: background(camera).map(|value| value as f32),
        }
    }
}

pub(super) fn background(camera: &Camera) -> [f64; 4] {
    match camera.definition.image.background {
        BackgroundKind::Solid { rgb } => [f64::from(rgb[0]), f64::from(rgb[1]), f64::from(rgb[2]), 1.0],
        BackgroundKind::Gradient => [0.024, 0.031, 0.045, 1.0],
        BackgroundKind::Transparent => [0.0, 0.0, 0.0, 0.0],
    }
}

pub(super) struct OpticsPass {
    layout: wgpu::BindGroupLayout,
    color_layout: wgpu::BindGroupLayout,
    srgb: [wgpu::RenderPipeline; 2],
    linear: [wgpu::RenderPipeline; 2],
}

impl OpticsPass {
    pub(super) fn new(device: &wgpu::Device, formats: [wgpu::TextureFormat; 4]) -> Self {
        let uniform = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let float = wgpu::TextureSampleType::Float { filterable: false };
        let entries = [
            uniform,
            texture(1, float),
            texture(2, float),
            texture(3, wgpu::TextureSampleType::Uint),
            texture(4, float),
        ];
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera optical input"),
            entries: &entries,
        });
        let color_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera optical colour input"),
            entries: &entries[..2],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("camera optical resampling"),
            source: wgpu::ShaderSource::Wgsl(include_str!("optics.wgsl").into()),
        });
        let pipeline = |formats: [wgpu::TextureFormat; 4], color_only| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("camera optical pipeline layout"),
                bind_group_layouts: &[if color_only { &color_layout } else { &layout }],
                push_constant_ranges: &[],
            });
            let targets = formats.map(|format| {
                Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("camera optical resampling"),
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
                    entry_point: Some(if color_only { "fragment_color" } else { "fragment_main" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: if color_only { &targets[..1] } else { &targets },
                }),
                multiview: None,
                cache: None,
            })
        };
        let srgb = [pipeline(formats, false), pipeline(formats, true)];
        let mut linear_formats = formats;
        linear_formats[0] = wgpu::TextureFormat::Rgba8Unorm;
        let linear = [pipeline(linear_formats, false), pipeline(linear_formats, true)];
        Self { layout, color_layout, srgb, linear }
    }

    pub(super) fn record(
        &self,
        context: (&wgpu::Device, &mut wgpu::CommandEncoder),
        camera: &Camera,
        raster: &RasterBounds,
        input: &[wgpu::TextureView; 4],
        output: &[wgpu::TextureView; 4],
        color_only: bool,
    ) {
        let (device, encoder) = context;
        let parameters = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera optical parameters"),
            contents: bytemuck::bytes_of(&Parameters::new(camera, raster)),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let mut entries = Vec::with_capacity(5);
        entries.push(wgpu::BindGroupEntry { binding: 0, resource: parameters.as_entire_binding() });
        let attachment_count = if color_only { 1 } else { 4 };
        entries.extend(input[..attachment_count].iter().enumerate().map(|(index, view)| {
            wgpu::BindGroupEntry {
                binding: index as u32 + 1,
                resource: wgpu::BindingResource::TextureView(view),
            }
        }));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera optical inputs"),
            layout: if color_only { &self.color_layout } else { &self.layout },
            entries: &entries,
        });
        let attachments = output.each_ref().map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("camera optical resampling"),
            color_attachments: &attachments[..attachment_count],
            ..Default::default()
        });
        let pipeline = match camera.definition.image.color_space {
            ColorSpace::Srgb => &self.srgb,
            ColorSpace::Linear => &self.linear,
        };
        pass.set_pipeline(&pipeline[usize::from(color_only)]);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
    }
}
