//! Dense occupancy model for small differential-test parts. It uses direct point tests and no ray kernels.
use crate::stamp::StampBody;
use crate::sweep::Pose;
use crate::types::MIN_INTERVAL_MM;
use glam::DVec3;

/// A regular grid of material samples and their uncertainty at a tool boundary.
pub struct ReferenceWorkpiece {
    pitch: f64,
    counts: [usize; 3],
    material: Vec<u8>,
    boundary: Vec<bool>,
}

impl ReferenceWorkpiece {
    /// A block from the origin to `extent`, with half-open upper faces.
    #[must_use]
    pub fn block(extent: DVec3, pitch: f64, material: u8) -> Self {
        let counts = extent.to_array().map(|length| (length / pitch).round() as usize + 1);
        let size = counts.iter().product();
        let mut stock = Self { pitch, counts, material: vec![0; size], boundary: vec![false; size] };
        let [width, depth, height] = counts;
        for z in 0..height - 1 {
            for y in 0..depth - 1 {
                let first = stock.index([0, y, z]);
                stock.material[first..first + width - 1].fill(material);
            }
        }
        stock
    }

    /// Lattice node counts along X, Y and Z.
    #[must_use]
    pub fn counts(&self) -> [usize; 3] {
        self.counts
    }

    /// Material (zero for air) and whether a tool surface is close enough for snapping or short-interval
    /// filtering to change the sample.
    #[must_use]
    pub fn sample(&self, node: [usize; 3]) -> (u8, bool) {
        let index = self.index(node);
        (self.material[index], self.boundary[index])
    }

    /// Apply one stamp. Zero material subtracts and positive material overwrites.
    pub fn stamp(&mut self, body: &StampBody, pose: Pose, material: u8) {
        let StampBody::Revolved { profile, scale } = body else {
            panic!("reference stamp requires an axisymmetric profile");
        };
        let limit = if material == 0 { profile.cutting_length_mm } else { profile.total_length_mm };
        let scale = f64::from(*scale);
        let radius = profile.max_radius_mm * scale;
        let quantum = self.pitch / 4096.0;
        // A cut can snap its endpoint by half a quantum and remove the entire residual when it is shorter
        // than the engine's minimum interval. For example, a flat cut can erase the first occupied node
        // even if the exact tool tip stops slightly above that node.
        let q = f64::from(MIN_INTERVAL_MM) + quantum * 0.5;
        let tip = pose.position;
        let end = tip + pose.axis * limit;
        let padding = DVec3::splat(radius + q);
        let min = ((tip.min(end) - padding) / self.pitch).floor().max(DVec3::ZERO);
        let max = ((tip.max(end) + padding) / self.pitch).ceil();
        let [nx, ny, nz] = self.counts;
        for z in min.z as usize..=(max.z as usize).min(nz - 1) {
            for y in min.y as usize..=(max.y as usize).min(ny - 1) {
                for x in min.x as usize..=(max.x as usize).min(nx - 1) {
                    let point = DVec3::new(x as f64, y as f64, z as f64) * self.pitch;
                    let delta = point - tip;
                    let height = delta.dot(pose.axis);
                    if height < -q || height >= limit + q {
                        continue;
                    }
                    let distance = (delta - pose.axis * height).length();
                    let mut solid = false;
                    let mut edge = false;
                    for pair in profile.points.windows(2) {
                        let (low, high) = (f64::from(pair[0].h), f64::from(pair[1].h));
                        if high <= low || height < low - q || height > high.min(limit) + q {
                            continue;
                        }
                        let start = f64::from(pair[0].r) * scale;
                        let finish = f64::from(pair[1].r) * scale;
                        let t = ((height - low) / (high - low)).clamp(0.0, 1.0);
                        let radial = start + (finish - start) * t;
                        solid |= height >= low && height < high.min(limit) && distance < radial;
                        let slope = (finish - start) / (high - low);
                        edge |= (distance - radial).abs() <= q * (1.0 + slope * slope).sqrt()
                            || (distance < radial + q
                                && ((height - low).abs() <= q || (height - high.min(limit)).abs() <= q));
                    }
                    let index = self.index([x, y, z]);
                    if solid {
                        self.material[index] = material;
                        self.boundary[index] = edge;
                    } else if edge && self.material[index] != material {
                        self.boundary[index] = true;
                    }
                }
            }
        }
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        x + self.counts[0] * (y + self.counts[1] * z)
    }
}
