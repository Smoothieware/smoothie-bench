//! Attachment and readback allocations reused at the same raster dimensions.
use super::{extent, FORMATS};
use crate::encode::Images;
use bench_config::definition::ColorSpace;

const COLOR_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::TEXTURE_BINDING);

pub(super) fn texture(
    device: &wgpu::Device,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
    sample_count: u32,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("camera attachment"),
        size: extent(size),
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) struct ColorTargets {
    key: ([u32; 2], ColorSpace),
    pub textures: [wgpu::Texture; 4],
    pub views: [wgpu::TextureView; 4],
}

impl ColorTargets {
    fn new(device: &wgpu::Device, size: [u32; 2], color: ColorSpace) -> Self {
        let mut formats = FORMATS;
        if color == ColorSpace::Linear {
            formats[0] = wgpu::TextureFormat::Rgba8Unorm;
        }
        let textures = formats.map(|format| texture(device, size, format, COLOR_USAGE, 1));
        let views =
            textures.each_ref().map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default()));
        Self { key: (size, color), textures, views }
    }
}

pub(super) struct RasterTargets {
    pub color: ColorTargets,
    pub depth: wgpu::TextureView,
}

pub(super) struct MultiSampleTargets {
    key: ([u32; 2], u32),
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
}

/// One allocation per stage is retained. A size change replaces the stage's old buffers.
#[derive(Default)]
pub(super) struct Targets {
    pub raster: Option<RasterTargets>,
    pub optical: Option<ColorTargets>,
    pub msaa: Option<MultiSampleTargets>,
    pub readback: Option<Readback>,
}

pub(super) fn get_raster<'a>(
    slot: &'a mut Option<RasterTargets>,
    device: &wgpu::Device,
    size: [u32; 2],
) -> &'a RasterTargets {
    if slot.as_ref().is_none_or(|targets| targets.color.key.0 != size) {
        let color = ColorTargets::new(device, size, ColorSpace::Srgb);
        let depth = texture(
            device,
            size,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
            1,
        )
        .create_view(&wgpu::TextureViewDescriptor::default());
        *slot = Some(RasterTargets { color, depth });
    }
    slot.as_ref().expect("raster initialized")
}

pub(super) fn get_optics<'a>(
    slot: &'a mut Option<ColorTargets>,
    device: &wgpu::Device,
    size: [u32; 2],
    color: ColorSpace,
) -> &'a ColorTargets {
    if slot.as_ref().is_none_or(|targets| targets.key != (size, color)) {
        *slot = Some(ColorTargets::new(device, size, color));
    }
    slot.as_ref().expect("optical outputs initialized")
}

pub(super) fn get_msaa<'a>(
    slot: &'a mut Option<MultiSampleTargets>,
    device: &wgpu::Device,
    size: [u32; 2],
    samples: u32,
) -> &'a MultiSampleTargets {
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if slot.as_ref().is_none_or(|targets| targets.key != (size, samples)) {
        let color = texture(device, size, FORMATS[0], usage, samples)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let depth = texture(device, size, wgpu::TextureFormat::Depth32Float, usage, samples)
            .create_view(&wgpu::TextureViewDescriptor::default());
        *slot = Some(MultiSampleTargets { key: (size, samples), color, depth });
    }
    slot.as_ref().expect("multisample targets initialized")
}

pub(super) struct Readback {
    key: [u32; 2],
    rows: [(u32, u32); 4],
    buffers: [Option<wgpu::Buffer>; 4],
}

pub(super) fn get_readback<'a>(
    slot: &'a mut Option<Readback>,
    device: &wgpu::Device,
    size: [u32; 2],
    wanted: [bool; 4],
) -> &'a Readback {
    if slot.as_ref().is_none_or(|targets| targets.key != size) {
        let rows = [4, 4, 4, 8].map(|pixel_bytes| {
            let bytes = size[0] * pixel_bytes;
            (bytes, bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT))
        });
        *slot = Some(Readback { key: size, rows, buffers: Default::default() });
    }
    let readback = slot.as_mut().expect("readback initialized");
    for ((buffer, (_, padded_row)), wanted) in readback.buffers.iter_mut().zip(readback.rows).zip(wanted) {
        if wanted && buffer.is_none() {
            *buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("camera readback"),
                size: u64::from(padded_row) * u64::from(size[1]),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
    }
    readback
}

impl Readback {
    pub(super) fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: [&wgpu::Texture; 4],
        wanted: [bool; 4],
    ) {
        for (((texture, buffer), (_, padded_row)), wanted) in
            source.into_iter().zip(&self.buffers).zip(self.rows).zip(wanted)
        {
            if !wanted {
                continue;
            }
            let buffer = buffer.as_ref().expect("requested buffer allocated");
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_row),
                        rows_per_image: Some(self.key[1]),
                    },
                },
                extent(self.key),
            );
        }
    }

    pub(super) fn finish(
        &self,
        device: &wgpu::Device,
        wanted: [bool; 4],
        color_space: ColorSpace,
    ) -> Result<Images, String> {
        let active: [Option<&wgpu::Buffer>; 4] =
            std::array::from_fn(|index| if wanted[index] { self.buffers[index].as_ref() } else { None });
        let (tx, rx) = std::sync::mpsc::channel();
        for buffer in active.iter().flatten() {
            let tx = tx.clone();
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        }
        let _ = device.poll(wgpu::Maintain::Wait);
        for _ in active.iter().flatten() {
            if let Err(error) = rx
                .recv()
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()))
            {
                for buffer in active.iter().flatten() {
                    buffer.unmap();
                }
                return Err(error);
            }
        }
        let mapped = active.map(|buffer| buffer.map(|buffer| buffer.slice(..).get_mapped_range()));
        let color = self.copy_rows::<u8>(mapped[0].as_deref().unwrap_or(&[]), 0);
        let labels = self.copy_rows::<u32>(mapped[2].as_deref().unwrap_or(&[]), 2);
        let depth_rows = self.rows::<f32>(mapped[1].as_deref().unwrap_or(&[]), 1);
        let mut depth_mm = Vec::with_capacity(depth_rows.len() * self.key[0] as usize);
        depth_mm.extend(depth_rows.flatten().zip(&labels).map(|(&depth, &label)| {
            if label == 0 {
                f32::INFINITY
            } else {
                depth
            }
        }));
        let normal_rows = self.rows::<u8>(mapped[3].as_deref().unwrap_or(&[]), 3);
        let mut normals = Vec::with_capacity(normal_rows.len() * self.key[0] as usize * 4);
        normals.extend(normal_rows.flat_map(|row| row.chunks_exact(8)).flat_map(normal_pixel));
        drop(mapped);
        for buffer in active.into_iter().flatten() {
            buffer.unmap();
        }
        Ok(Images { size: self.key, color, depth_mm, labels, normals, color_space })
    }

    fn rows<'a, T: bytemuck::Pod>(
        &self,
        bytes: &'a [u8],
        attachment: usize,
    ) -> impl ExactSizeIterator<Item = &'a [T]> {
        let (row, padded) = self.rows[attachment];
        bytes.chunks_exact(padded as usize).map(move |data| bytemuck::cast_slice(&data[..row as usize]))
    }

    fn copy_rows<T: bytemuck::Pod>(&self, bytes: &[u8], attachment: usize) -> Vec<T> {
        if bytes.is_empty() {
            return Vec::new();
        }
        let (row, padded) = self.rows[attachment];
        if row == padded {
            return bytemuck::cast_slice::<u8, T>(bytes).to_vec();
        }
        let rows = self.rows::<T>(bytes, attachment);
        let mut pixels = Vec::with_capacity(rows.len() * row as usize / size_of::<T>());
        for row in rows {
            pixels.extend_from_slice(row);
        }
        pixels
    }
}

fn normal_pixel(pixel: &[u8]) -> [u8; 4] {
    if pixel[6..8] == [0, 0] {
        return [0; 4];
    }
    let mut rgb = [255; 4];
    for (dst, bits) in rgb.iter_mut().zip(pixel[..6].chunks_exact(2)) {
        let component = half::f16::from_le_bytes([bits[0], bits[1]]).to_f32();
        *dst = (component.mul_add(0.5, 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    rgb
}
