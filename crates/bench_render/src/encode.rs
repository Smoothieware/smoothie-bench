//! Image codecs for the aligned render attachments.

use bench_config::definition::ColorSpace;
use std::mem::size_of;

/// One set of attachments captured by the same raster pass.
pub struct Images {
    /// Image width and height in pixels.
    pub size: [u32; 2],
    /// Row-major RGBA in the configured colour space.
    pub color: Vec<u8>,
    /// Transfer function of the colour pixels.
    pub color_space: ColorSpace,
    /// Row-major camera-space depth in millimetres.
    pub depth_mm: Vec<f32>,
    /// Row-major packed class and instance identifiers.
    pub labels: Vec<u32>,
    /// Row-major camera-space normals mapped to RGBA.
    pub normals: Vec<u8>,
}

impl Images {
    /// Encode a camera attachment in the requested file format.
    pub fn encode(&self, output: &str, quality: u8, depth_range_mm: [f32; 2]) -> Result<Vec<u8>, String> {
        use png::{BitDepth, ColorType};
        match output {
            "render.png" => self.png(ColorType::Rgba, BitDepth::Eight, &self.color),
            "render.jpg" => {
                let mut composited = Vec::new();
                let (pixels, color_type) = if self.color.chunks_exact(4).any(|pixel| pixel[3] != 255) {
                    composited.reserve(self.color.len() / 4 * 3);
                    for pixel in self.color.chunks_exact(4) {
                        let alpha = u16::from(pixel[3]);
                        composited.extend(
                            pixel[..3]
                                .iter()
                                .map(|channel| ((u16::from(*channel) * alpha + 127) / 255) as u8),
                        );
                    }
                    (composited.as_slice(), jpeg_encoder::ColorType::Rgb)
                } else {
                    (self.color.as_slice(), jpeg_encoder::ColorType::Rgba)
                };
                let mut bytes = Vec::new();
                jpeg_encoder::Encoder::new(&mut bytes, quality)
                    .encode(pixels, self.size[0] as u16, self.size[1] as u16, color_type)
                    .map_err(|error| error.to_string())?;
                Ok(bytes)
            }
            "depth.pfm" => Ok(self.pfm()),
            "depth.png" => {
                let [near, far] = depth_range_mm;
                if !near.is_finite() || !far.is_finite() || near < 0.0 || far <= near {
                    return Err("invalid depth image range".into());
                }
                // flat_map over arrays reports no lower size bound; reserve once instead of regrowing.
                let mut values = Vec::with_capacity(self.depth_mm.len() * 2);
                for depth in &self.depth_mm {
                    let unit = ((*depth - near) / (far - near)).clamp(0.0, 1.0);
                    values.extend_from_slice(&((unit * f32::from(u16::MAX)).round() as u16).to_be_bytes());
                }
                self.png(ColorType::Grayscale, BitDepth::Sixteen, &values)
            }
            "segmentation.u32" => {
                let mut bytes = Vec::with_capacity((self.size.len() + self.labels.len()) * size_of::<u32>());
                #[cfg(target_endian = "little")]
                {
                    bytes.extend_from_slice(bytemuck::cast_slice(&self.size));
                    bytes.extend_from_slice(bytemuck::cast_slice(&self.labels));
                }
                #[cfg(target_endian = "big")]
                for id in self.size.iter().chain(&self.labels) {
                    bytes.extend_from_slice(&id.to_le_bytes());
                }
                Ok(bytes)
            }
            "segmentation.png" => {
                let mut pixels = Vec::with_capacity(self.labels.len() * 3);
                for id in &self.labels {
                    let [low, high, class, _] = id.to_le_bytes();
                    pixels.extend_from_slice(&[class, high, low]);
                }
                self.png(ColorType::Rgb, BitDepth::Eight, &pixels)
            }
            "normals.png" => self.png(ColorType::Rgb, BitDepth::Eight, &rgb(&self.normals)),
            _ => Err(format!("unknown camera output {output}")),
        }
    }

    fn png(&self, color: png::ColorType, depth: png::BitDepth, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.size[0], self.size[1]);
        encoder.set_color(color);
        encoder.set_depth(depth);
        encoder.set_compression(png::Compression::Fast);
        if color == png::ColorType::Rgba {
            match self.color_space {
                ColorSpace::Srgb => encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual),
                ColorSpace::Linear => encoder.set_source_gamma(png::ScaledFloat::new(1.0)),
            }
        }
        let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
        writer.write_image_data(data).map_err(|error| error.to_string())?;
        writer.finish().map_err(|error| error.to_string())?;
        Ok(bytes)
    }

    fn pfm(&self) -> Vec<u8> {
        let [width, height] = self.size;
        let mut bytes = format!("Pf\n{width} {height}\n-1.0\n").into_bytes();
        let head = bytes.len();
        bytes.resize(head + self.depth_mm.len() * size_of::<f32>(), 0);
        let rows = self.depth_mm.chunks_exact(width as usize).rev();
        for (row, out) in rows.zip(bytes[head..].chunks_exact_mut(width as usize * size_of::<f32>())) {
            for (depth, out) in row.iter().zip(out.chunks_exact_mut(size_of::<f32>())) {
                out.copy_from_slice(&(depth / 1000.0).to_le_bytes());
            }
        }
        bytes
    }
}

fn rgb(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() / 4 * 3);
    for pixel in rgba.chunks_exact(4) {
        out.extend_from_slice(&pixel[..3]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::Images;

    #[test]
    fn camera_metric_depth_and_segmentation_keep_format_and_orientation() {
        let image = Images {
            size: [2, 2],
            color: vec![20; 16],
            color_space: bench_config::definition::ColorSpace::Srgb,
            normals: vec![0; 16],
            depth_mm: vec![1000.0, 2000.0, f32::INFINITY, 3000.0],
            labels: vec![0x0001_0001, 0x0003_0011, 0, 0x0001_0008],
        };
        let pfm = image.encode("depth.pfm", 85, [1000.0, 3000.0]).unwrap();
        let mut expected = b"Pf\n2 2\n-1.0\n".to_vec();
        expected.extend([f32::INFINITY, 3.0, 1.0, 2.0].into_iter().flat_map(f32::to_le_bytes));
        assert_eq!(pfm, expected);
        let raw = image.encode("segmentation.u32", 85, [1000.0, 3000.0]).unwrap();
        assert_eq!(
            raw,
            [2u32, 2, 0x0001_0001, 0x0003_0011, 0, 0x0001_0008]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>()
        );
        let encoded = image.encode("depth.png", 85, [1000.0, 3000.0]).unwrap();
        let mut png = png::Decoder::new(encoded.as_slice()).read_info().unwrap();
        let mut pixels = [0; 8];
        let output = png.next_frame(&mut pixels).unwrap();
        assert_eq!(output.bit_depth, png::BitDepth::Sixteen);
        assert_eq!(output.color_type, png::ColorType::Grayscale);
        assert_eq!(pixels, [0, 0, 0x80, 0, 0xff, 0xff, 0xff, 0xff]);
    }

    #[test]
    fn camera_jpeg_composites_alpha_before_encoding() {
        let mut image = Images {
            size: [2, 1],
            color: vec![222, 120, 26, 128, 200, 190, 180, 0],
            color_space: bench_config::definition::ColorSpace::Srgb,
            depth_mm: Vec::new(),
            labels: Vec::new(),
            normals: Vec::new(),
        };
        let jpeg = image.encode("render.jpg", 85, [1.0, 5000.0]).unwrap();
        let mut expected = Vec::new();
        jpeg_encoder::Encoder::new(&mut expected, 85)
            .encode(&[111, 60, 13, 0, 0, 0], 2, 1, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        assert_eq!(jpeg, expected);

        image.color[3] = 255;
        image.color[7] = 255;
        let opaque = image.encode("render.jpg", 85, [1.0, 5000.0]).unwrap();
        assert!(opaque.starts_with(b"\xff\xd8") && opaque.ends_with(b"\xff\xd9"));
    }
}
