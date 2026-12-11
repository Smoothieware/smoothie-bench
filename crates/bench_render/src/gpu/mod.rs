//! Headless Vulkan renderer. A depth test aligns colour, depth, normals and instance IDs.

mod draw_cache;
mod effects;
mod geometry;
mod lighting;
mod optics;
mod targets;

use crate::camera::Camera;
use crate::encode::Images;
use crate::optics::RasterBounds;
use crate::scene::Scene;
use bench_config::definition::{BackgroundKind, ColorSpace};
use bench_workpiece::{materials::MaterialTable, shm::surface::SurfaceMesh};
use bytemuck::{Pod, Zeroable};
use glam::DAffine3;
use std::cell::RefCell;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const FORMATS: [wgpu::TextureFormat; 4] = [
    wgpu::TextureFormat::Rgba8UnormSrgb,
    wgpu::TextureFormat::R32Float,
    wgpu::TextureFormat::R32Uint,
    wgpu::TextureFormat::Rgba16Float,
];

/// A workpiece surface positioned in machine coordinates.
pub struct WorkpieceDraw<'a> {
    /// Tri-dexel contours, with positions relative to each chunk's stored origin.
    pub meshes: &'a [Arc<SurfaceMesh>],
    /// Material colours used by the source publication.
    pub materials: &'a MaterialTable,
    /// Per-capture sRGB colours overriding the material table.
    pub material_colors: &'a std::collections::BTreeMap<u8, [u8; 3]>,
    /// Machine from stock lattice, in millimetres.
    pub machine_from_stock: DAffine3,
}

/// Attachments to read back and encode for a capture.
#[derive(Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)] // independent flags
pub struct RenderPasses {
    /// Colour PNG and JPEG.
    pub color: bool,
    /// Metric depth, in PFM or PNG.
    pub depth: bool,
    /// Segmentation labels.
    pub segmentation: bool,
    /// Camera-space surface normals.
    pub normals: bool,
}

impl RenderPasses {
    fn readback(self) -> [bool; 4] {
        // Depth background is identified by the same label attachment used by segmentation.
        [self.color, self.depth, self.segmentation || self.depth, self.normals]
    }
}

#[derive(Clone, Copy)]
enum RasterPass {
    Color,
    ColorDepthLabels,
    All,
}

impl RasterPass {
    fn attachments(self) -> usize {
        match self {
            Self::Color => 1,
            Self::ColorDepthLabels => 3,
            Self::All => FORMATS.len(),
        }
    }

    fn fragment(self) -> &'static str {
        match self {
            Self::Color => "fragment_color",
            Self::ColorDepthLabels => "fragment_color_depth_labels",
            Self::All => "fragment_main",
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    clip: [f32; 4],
    position_camera: [f32; 3],
    normal: [f32; 3],
    color: [f32; 4],
    finish: [f32; 2],
    label: u32,
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x3, 2 => Float32x3, 3 => Float32x4, 4 => Float32x2, 5 => Uint32];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

/// A headless adapter, device and reusable raster pipeline.
pub struct Renderer {
    /// Adapter information from Vulkan.
    pub adapter: wgpu::AdapterInfo,
    device: wgpu::Device,
    device_lost: Arc<AtomicBool>,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    color_pipeline: wgpu::RenderPipeline,
    color_depth_labels_pipeline: wgpu::RenderPipeline,
    msaa: Vec<(u32, wgpu::RenderPipeline)>,
    lighting: lighting::Lighting,
    optics: optics::OpticsPass,
    effects: effects::EffectPass,
    draw: RefCell<draw_cache::Cache>,
    targets: RefCell<targets::Targets>,
}

impl Renderer {
    /// Initialize a Vulkan adapter with the requested device preference.
    pub fn new(backend: &str) -> Result<Self, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let mut adapters = instance.enumerate_adapters(wgpu::Backends::VULKAN);
        adapters.sort_by_key(|adapter| match adapter.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Other => 3,
            wgpu::DeviceType::Cpu => 4,
        });
        let mut device_error = None;
        for adapter in adapters.into_iter().filter(|adapter| {
            let info = adapter.get_info();
            let software = info.device_type == wgpu::DeviceType::Cpu;
            match backend {
                "auto" => !software || info.name.contains("llvmpipe"),
                "gpu" => !software,
                "software" => software && info.name.contains("llvmpipe"),
                _ => false,
            }
        }) {
            let info = adapter.get_info();
            let format_features = adapter.get_texture_format_features(FORMATS[0]).flags
                & adapter.get_texture_format_features(wgpu::TextureFormat::Depth32Float).flags;
            let native_format_features =
                adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
            let request = pollster::block_on(adapter.request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("smoothie-bench camera"),
                    required_features: native_format_features,
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                },
                None,
            ));
            match request {
                Ok((device, queue)) => {
                    let device_lost = Arc::new(AtomicBool::new(false));
                    let device_lost_signal = Arc::clone(&device_lost);
                    device.set_device_lost_callback(move |_, _| {
                        device_lost_signal.store(true, Ordering::Release);
                    });
                    let lighting = lighting::Lighting::new(&device);
                    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("aligned camera passes"),
                        source: wgpu::ShaderSource::Wgsl(include_str!("raster.wgsl").into()),
                    });
                    let raster = |samples, pass| {
                        Self::pipeline(&device, (&lighting.pipeline_layout, &shader), samples, pass)
                    };
                    let pipeline = raster(1, RasterPass::All);
                    let color_pipeline = raster(1, RasterPass::Color);
                    let color_depth_labels_pipeline = raster(1, RasterPass::ColorDepthLabels);
                    let mut msaa = Vec::new();
                    if format_features.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4) {
                        msaa.push((4, raster(4, RasterPass::Color)));
                    }
                    if info.device_type != wgpu::DeviceType::Cpu
                        && !native_format_features.is_empty()
                        && format_features.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X2)
                    {
                        msaa.push((2, raster(2, RasterPass::Color)));
                    }
                    let optics = optics::OpticsPass::new(&device, FORMATS);
                    let effects = effects::EffectPass::new(&device);
                    return Ok(Self {
                        adapter: info,
                        device,
                        device_lost,
                        queue,
                        pipeline,
                        color_pipeline,
                        color_depth_labels_pipeline,
                        msaa,
                        lighting,
                        optics,
                        effects,
                        draw: RefCell::default(),
                        targets: RefCell::default(),
                    });
                }
                Err(error) => device_error = Some(format!("Vulkan adapter {:?}: {error}", info.name)),
            }
        }
        Err(device_error.unwrap_or_else(|| format!(
            "no Vulkan adapter for renderer backend {backend}; software rendering requires mesa-vulkan-drivers"
        )))
    }

    /// Return whether Vulkan reported the device lost.
    pub fn device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    /// Discard reusable state after a job is interrupted inside the renderer.
    pub fn discard_job_caches(&self) {
        self.draw.borrow_mut().clear();
        *self.targets.borrow_mut() = targets::Targets::default();
    }

    /// Whether the active Vulkan adapter is Mesa software rendering.
    pub fn is_software(&self) -> bool {
        self.adapter.device_type == wgpu::DeviceType::Cpu
    }

    fn pipeline(
        device: &wgpu::Device,
        (layout, shader): (&wgpu::PipelineLayout, &wgpu::ShaderModule),
        sample_count: u32,
        pass: RasterPass,
    ) -> wgpu::RenderPipeline {
        let targets = FORMATS.map(|format| {
            Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("camera pipeline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[vertex_layout()],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState { count: sample_count, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(pass.fragment()),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets[..pass.attachments()],
            }),
            multiview: None,
            cache: None,
        })
    }

    /// Rasterize all attachments using one scene, camera pose and sensor seed time.
    pub fn render(
        &self,
        scene: &Scene,
        camera: &Camera,
        mesh: Option<WorkpieceDraw<'_>>,
        sim_time_us: u64,
        outputs: RenderPasses,
    ) -> Result<Images, String> {
        if self.device_lost() {
            return Err("Vulkan camera device lost".into());
        }
        let raster = RasterBounds::for_camera(camera)?;
        let source_camera = raster.source_camera(camera);
        if raster.size.into_iter().any(|side| side > self.device.limits().max_texture_dimension_2d) {
            return Err("camera raster exceeds the Vulkan adapter texture dimensions".into());
        }
        let mut target_cache = self.targets.borrow_mut();
        let cache = &mut *target_cache;
        let render_targets = targets::get_raster(&mut cache.raster, &self.device, raster.size);
        let views = &render_targets.color.views;
        let mut draw_cache = self.draw.borrow_mut();
        let draw = draw_cache.get(&self.device, scene, &source_camera, mesh)?;
        let draw_count = draw.count;
        let vertex_buf = &draw.buffer;
        let color_only = outputs.color && !outputs.depth && !outputs.segmentation && !outputs.normals;
        let resample = !raster.is_output(camera)
            || matches!(camera.definition.image.background, BackgroundKind::Gradient)
            || camera.definition.image.color_space == ColorSpace::Linear;
        let (raster_pass, pipeline) = if color_only {
            (RasterPass::Color, &self.color_pipeline)
        } else if !resample && !outputs.normals {
            (RasterPass::ColorDepthLabels, &self.color_depth_labels_pipeline)
        } else {
            (RasterPass::All, &self.pipeline)
        };
        let background = if resample {
            wgpu::Color::TRANSPARENT
        } else {
            let [r, g, b, a] = optics::background(camera);
            wgpu::Color { r, g, b, a }
        };
        let backgrounds =
            [background, wgpu::Color::TRANSPARENT, wgpu::Color::TRANSPARENT, wgpu::Color::TRANSPARENT];
        let attachments = std::array::from_fn::<_, 4, _>(|index| {
            Some(wgpu::RenderPassColorAttachment {
                view: &views[index],
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(backgrounds[index]),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let light = self.lighting.record((&self.device, &mut encoder), camera, scene, draw);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("camera raster"),
                color_attachments: &attachments[..raster_pass.attachments()],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &render_targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(vertices) = vertex_buf {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &light, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..draw_count, 0..1);
            }
        }
        let requested_samples = u32::from(camera.definition.image.msaa);
        if outputs.color {
            if let Some((samples, pipeline)) =
                self.msaa.iter().find(|(samples, _)| *samples == requested_samples)
            {
                if let Some(vertices) = vertex_buf {
                    let msaa = targets::get_msaa(&mut cache.msaa, &self.device, raster.size, *samples);
                    Self::record_msaa(
                        &mut encoder,
                        (&views[0], msaa),
                        (pipeline, &light),
                        background,
                        (vertices, draw_count),
                    );
                }
            }
        }
        let output = if resample {
            let post = targets::get_optics(
                &mut cache.optical,
                &self.device,
                camera.size,
                camera.definition.image.color_space,
            );
            self.optics.record((&self.device, &mut encoder), camera, &raster, views, &post.views, color_only);
            post
        } else {
            &render_targets.color
        };
        let processed = if outputs.color {
            self.effects.record((&self.device, &mut encoder), camera, sim_time_us, &output.textures[0])
        } else {
            None
        };
        let mut source = output.textures.each_ref();
        if let Some(color) = processed.as_ref() {
            source[0] = color;
        }
        let wanted = outputs.readback();
        let readback = targets::get_readback(&mut cache.readback, &self.device, camera.size, wanted);
        readback.record(&mut encoder, source, wanted);
        self.queue.submit([encoder.finish()]);
        readback.finish(&self.device, wanted, camera.definition.image.color_space)
    }

    fn record_msaa(
        encoder: &mut wgpu::CommandEncoder,
        target: (&wgpu::TextureView, &targets::MultiSampleTargets),
        configuration: (&wgpu::RenderPipeline, &wgpu::BindGroup),
        background: wgpu::Color,
        geometry: (&wgpu::Buffer, u32),
    ) {
        let (output, msaa) = target;
        let (pipeline, light) = configuration;
        let (vertices, count) = geometry;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("multisampled camera colour"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &msaa.color,
                resolve_target: Some(output),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(background),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &msaa.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, light, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.draw(0..count, 0..1);
    }
}

fn extent([width, height]: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d { width, height, depth_or_array_layers: 1 }
}

/// Locate the platform Mesa lavapipe Vulkan manifest without initializing Vulkan.
pub fn software_icd() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut locations = vec![PathBuf::from("/usr/share/vulkan/icd.d"), PathBuf::from("/etc/vulkan/icd.d")];
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        locations.push(PathBuf::from(data_home).join("vulkan/icd.d"));
    }
    locations.into_iter().find_map(|location| {
        std::fs::read_dir(location)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                    name.starts_with("lvp_icd")
                        && std::path::Path::new(name)
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                        && (!name.contains("i686") || cfg!(target_arch = "x86"))
                })
            })
            .min()
    })
}

#[cfg(test)]
mod tests;
