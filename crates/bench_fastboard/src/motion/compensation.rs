//! `Robot::compensationTransform` as data: the bed leveling transforms the Z-probe strategies install
//! (`ThreePointStrategy::setAdjustFunction`, `CartGridStrategy::doCompensation`, `DeltaGridStrategy::doCompensation`),
//! `f32` in the firmware's operation order. The firmware keeps a closure over live strategy data; here the strategy
//! hands motion a snapshot and refreshes it whenever the data the closure reads changes.

/// The active bed compensation transform.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Compensation {
    /// No transform (`compensationTransform == nullptr`).
    #[default]
    None,
    /// Three-point plane: Z is offset by `Plane3D::getz(x, y)`.
    Plane {
        /// Unit normal (a, b, c).
        normal: [f32; 3],
        /// Plane constant (`ax + by + cz + d = 0`).
        d: f32,
    },
    /// Cartesian grid: bilinear interpolation over a `nx` x `ny` grid with Z dampening.
    CartGrid(CartGrid),
    /// Delta grid: bilinear interpolation over a square grid centred on 0,0.
    DeltaGrid {
        /// Row-major heights (`size * size`).
        grid: Vec<f32>,
        /// `grid_size`.
        size: u8,
        /// `grid_radius`.
        radius: f32,
    },
}

/// The data `CartGridStrategy::doCompensation` reads.
#[derive(Debug, Clone, PartialEq)]
pub struct CartGrid {
    /// Row-major heights, Y rows of `nx` values.
    pub grid: Vec<f32>,
    /// `current_grid_x_size`.
    pub nx: u8,
    /// `current_grid_y_size`.
    pub ny: u8,
    /// `x_start`.
    pub x_start: f32,
    /// `y_start`.
    pub y_start: f32,
    /// `x_size`.
    pub x_size: f32,
    /// `y_size`.
    pub y_size: f32,
    /// `height_limit`.
    pub height_limit: f32,
    /// `dampening_start`.
    pub dampening_start: f32,
    /// `damping_interval`.
    pub damping_interval: f32,
}

/// Bilinear blend of the four corner heights as both grid strategies compute it.
fn blend(z1: f32, z2: f32, z3: f32, z4: f32, ratio_x: f32, ratio_y: f32) -> f32 {
    let left = (1.0 - ratio_y) * z1 + ratio_y * z2;
    let right = (1.0 - ratio_y) * z3 + ratio_y * z4;
    (1.0 - ratio_x) * left + ratio_x * right
}

/// `(int)floorf(v)` for the clamped grid coordinates (always small and finite).
fn floor_i(v: f32) -> i32 {
    v.floor() as i32
}

/// Grid height at `index`, NaN outside the grid (the firmware would read out of bounds).
fn at(grid: &[f32], index: i32) -> f32 {
    usize::try_from(index).ok().and_then(|i| grid.get(i)).copied().unwrap_or(f32::NAN)
}

impl Compensation {
    /// Whether a transform is set.
    pub fn is_set(&self) -> bool {
        !matches!(self, Self::None)
    }

    /// Applies the transform to X Y Z of `target` (forward, or the inverse when `inverse`).
    pub fn apply(&self, target: &mut [f32], inverse: bool) {
        if target.len() < 3 {
            return;
        }
        let offset = match self {
            Self::None => return,
            Self::Plane { normal, d } => ((-normal[0] * target[0]) - (normal[1] * target[1]) - d) / normal[2],
            Self::CartGrid(g) => match g.offset(target) {
                Some(o) => o,
                None => return,
            },
            Self::DeltaGrid { grid, size, radius } => delta_offset(grid, *size, *radius, target),
        };
        if inverse {
            target[2] -= offset;
        } else {
            target[2] += offset;
        }
    }
}

impl CartGrid {
    /// The scaled offset for `target`, `None` when the transform leaves it unchanged (above the height limit or
    /// an incomplete grid).
    fn offset(&self, target: &[f32]) -> Option<f32> {
        let mut scale = 1.0_f32;
        if self.damping_interval > 0.001 {
            if target[2] <= self.height_limit {
                if target[2] >= self.dampening_start {
                    scale = 1.0 - ((target[2] - self.dampening_start) / self.damping_interval);
                }
            } else {
                return None;
            }
        }
        let min_x = self.x_start.min(self.x_start + self.x_size);
        let max_x = self.x_start.max(self.x_start + self.x_size);
        let min_y = self.y_start.min(self.y_start + self.y_size);
        let max_y = self.y_start.max(self.y_start + self.y_size);
        // std::min(std::max(v, lo), hi) (NaN passes through like the firmware's comparisons).
        let clamp = |v: f32, lo: f32, hi: f32| {
            let v = if v < lo { lo } else { v };
            if hi < v {
                hi
            } else {
                v
            }
        };
        let x_target = clamp(target[0], min_x, max_x);
        let y_target = clamp(target[1], min_y, max_y);
        let nx = f32::from(self.nx);
        let ny = f32::from(self.ny);
        let span_x = (x_target - self.x_start) / (self.x_size / f32::from(i16::from(self.nx) - 1));
        let span_y = (y_target - self.y_start) / (self.y_size / f32::from(i16::from(self.ny) - 1));
        let grid_x = max_of(0.001, min_of(nx - 1.001, span_x));
        let grid_y = max_of(0.001, min_of(ny - 1.001, span_y));
        let floor_x = floor_i(grid_x);
        let floor_y = floor_i(grid_y);
        let ratio_x = grid_x - floor_x as f32;
        let ratio_y = grid_y - floor_y as f32;
        let w = i32::from(self.nx);
        let z1 = at(&self.grid, floor_x + floor_y * w);
        let z2 = at(&self.grid, floor_x + (floor_y + 1) * w);
        let z3 = at(&self.grid, floor_x + 1 + floor_y * w);
        let z4 = at(&self.grid, floor_x + 1 + (floor_y + 1) * w);
        let offset = blend(z1, z2, z3, z4, ratio_x, ratio_y);
        if offset.is_nan() {
            return None;
        }
        Some(offset * scale)
    }
}

/// `std::min(a, b)`: `b < a ? b : a`.
fn min_of(a: f32, b: f32) -> f32 {
    if b < a {
        b
    } else {
        a
    }
}

/// `std::max(a, b)`: `a < b ? b : a`.
fn max_of(a: f32, b: f32) -> f32 {
    if a < b {
        b
    } else {
        a
    }
}

/// `DeltaGridStrategy::doCompensation` offset.
fn delta_offset(grid: &[f32], size: u8, radius: f32, target: &[f32]) -> f32 {
    let half = (i32::from(size) - 1) / 2;
    let halff = half as f32;
    // AUTO_BED_LEVELING_GRID_X: (radius - -radius) / (grid_size - 1).
    let step = (radius - -radius) / (i32::from(size) - 1) as f32;
    let grid_x = max_of(0.001 - halff, min_of(halff - 0.001, target[0] / step));
    let grid_y = max_of(0.001 - halff, min_of(halff - 0.001, target[1] / step));
    let floor_x = floor_i(grid_x);
    let floor_y = floor_i(grid_y);
    let ratio_x = grid_x - floor_x as f32;
    let ratio_y = grid_y - floor_y as f32;
    let w = i32::from(size);
    let z1 = at(grid, (floor_x + half) + (floor_y + half) * w);
    let z2 = at(grid, (floor_x + half) + (floor_y + half + 1) * w);
    let z3 = at(grid, (floor_x + half + 1) + (floor_y + half) * w);
    let z4 = at(grid, (floor_x + half + 1) + (floor_y + half + 1) * w);
    blend(z1, z2, z3, z4, ratio_x, ratio_y)
}
