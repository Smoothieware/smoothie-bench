//! Laser dose layer (spec 04 4.14.1): accumulated energy density in J/mm² on an XY lattice of square cells,
//! stored in tiles of [`DOSE_TILE_EDGE`] x [`DOSE_TILE_EDGE`] cells created on first use.
//!
//! A deposit spreads `joules` over the cells whose centres fall in the footprint with weights normalized to sum
//! to one, so the energy stored equals the energy given up to `f32` rounding (cells outside the lattice drop
//! their share, which [`DoseDeposit::dropped_j`] reports).
use super::{CellRef, LayerKind, LayerTileId};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Cells per dose tile side.
pub const DOSE_TILE_EDGE: u32 = 32;
/// Smallest layer pitch, mm.
pub const MIN_LAYER_PITCH_MM: f64 = 0.05;

/// Footprint of a deposit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Falloff {
    /// Gaussian with `sigma = radius / 2`, cut at `1.5 * radius` (3 sigma).
    Gaussian,
    /// Uniform disc of `radius`.
    Uniform,
}

/// One tile of dose cells.
#[derive(Clone, Debug, PartialEq)]
pub struct DoseTile {
    /// Dose per cell, J/mm², index `j_local * DOSE_TILE_EDGE + i_local`.
    pub cells: Box<[f32]>,
    /// Layer version of the last change.
    pub version: u64,
}

impl DoseTile {
    fn new() -> Self {
        Self { cells: vec![0.0; (DOSE_TILE_EDGE * DOSE_TILE_EDGE) as usize].into_boxed_slice(), version: 0 }
    }

    /// Smallest and largest cell dose.
    #[must_use]
    pub fn range(&self) -> (f32, f32) {
        self.cells.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| (lo.min(*d), hi.max(*d)))
    }
}

/// What one deposit did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DoseDeposit {
    /// Cells that received energy.
    pub cells: Vec<CellRef>,
    /// Energy stored, J.
    pub stored_j: f64,
    /// Energy that fell outside the lattice, J.
    pub dropped_j: f64,
}

/// The dose layer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DoseLayer {
    /// Cell size, mm (0 until configured).
    pub pitch_mm: f64,
    /// Part-frame XY of the corner of cell (0, 0).
    pub origin: DVec2,
    /// Cells along X and Y.
    pub size: (u32, u32),
    /// Tiles by `(u, v)`.
    pub tiles: BTreeMap<(i32, i32), DoseTile>,
    /// Incremented by every change.
    pub version: u64,
}

impl DoseLayer {
    /// A layer of `size_mm` from `origin` at `pitch_mm` (at least [`MIN_LAYER_PITCH_MM`]).
    #[must_use]
    pub fn new(origin: DVec2, size_mm: DVec2, pitch_mm: f64) -> Self {
        let pitch = pitch_mm.max(MIN_LAYER_PITCH_MM);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = |mm: f64| (mm / pitch).ceil().max(1.0) as u32;
        Self { pitch_mm: pitch, origin, size: (count(size_mm.x), count(size_mm.y)), ..Self::default() }
    }

    /// Centre of a cell, part frame.
    #[must_use]
    pub fn cell_center(&self, cell: CellRef) -> DVec2 {
        self.origin + (DVec2::new(f64::from(cell.i), f64::from(cell.j)) + 0.5) * self.pitch_mm
    }

    /// Dose of a cell, J/mm² (0 when never touched).
    #[must_use]
    pub fn dose(&self, cell: CellRef) -> f32 {
        let (key, index) = Self::locate(cell);
        self.tiles.get(&key).map_or(0.0, |t| t.cells[index])
    }

    /// Total stored energy, J.
    #[must_use]
    pub fn energy_j(&self) -> f64 {
        let area = self.pitch_mm * self.pitch_mm;
        self.tiles.values().flat_map(|t| t.cells.iter()).map(|d| f64::from(*d) * area).sum()
    }

    /// Ids of the tiles in use, ascending.
    pub fn tile_ids(&self) -> impl Iterator<Item = LayerTileId> + '_ {
        self.tiles.keys().map(|(u, v)| LayerTileId { layer: LayerKind::Dose, u: *u, v: *v })
    }

    fn locate(cell: CellRef) -> ((i32, i32), usize) {
        let e = DOSE_TILE_EDGE;
        #[allow(clippy::cast_possible_wrap)]
        let key = ((cell.i / e) as i32, (cell.j / e) as i32);
        (key, ((cell.j % e) * e + cell.i % e) as usize)
    }

    /// Adds `joules` around `center` (see the module documentation).
    pub fn add(&mut self, center: DVec2, radius_mm: f64, joules: f64, falloff: Falloff) -> DoseDeposit {
        let mut deposit = DoseDeposit::default();
        if self.pitch_mm <= 0.0 || joules.is_nan() || joules <= 0.0 {
            return deposit;
        }
        let r = radius_mm.max(0.0);
        let reach = match falloff {
            Falloff::Gaussian => 1.5 * r,
            Falloff::Uniform => r,
        };
        let sigma = (r / 2.0).max(1e-9);
        let p = self.pitch_mm;
        let rel = (center - self.origin) / p;
        let span = reach / p;
        #[allow(clippy::cast_possible_truncation)]
        let (i0, i1, j0, j1) = (
            (rel.x - span - 0.5).floor() as i64,
            (rel.x + span - 0.5).ceil() as i64,
            (rel.y - span - 0.5).floor() as i64,
            (rel.y + span - 0.5).ceil() as i64,
        );
        let mut weights: Vec<(i64, i64, f64)> = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                #[allow(clippy::cast_precision_loss)]
                let c = self.origin + DVec2::new(i as f64 + 0.5, j as f64 + 0.5) * p;
                let d2 = c.distance_squared(center);
                if d2 > reach * reach {
                    continue;
                }
                let w = match falloff {
                    Falloff::Gaussian => (-d2 / (2.0 * sigma * sigma)).exp(),
                    Falloff::Uniform => 1.0,
                };
                weights.push((i, j, w));
            }
        }
        let sum: f64 = weights.iter().map(|w| w.2).sum();
        if weights.is_empty() || sum <= 0.0 {
            // A footprint smaller than a cell: everything goes to the cell under the centre.
            #[allow(clippy::cast_possible_truncation)]
            let (i, j) = (rel.x.floor() as i64, rel.y.floor() as i64);
            weights = vec![(i, j, 1.0)];
        }
        let sum: f64 = weights.iter().map(|w| w.2).sum();
        self.version += 1;
        let version = self.version;
        let area = p * p;
        for (i, j, w) in weights {
            let energy = joules * w / sum;
            let (Ok(i), Ok(j)) = (u32::try_from(i), u32::try_from(j)) else {
                deposit.dropped_j += energy;
                continue;
            };
            if i >= self.size.0 || j >= self.size.1 {
                deposit.dropped_j += energy;
                continue;
            }
            let cell = CellRef { i, j };
            let (key, index) = Self::locate(cell);
            let tile = self.tiles.entry(key).or_insert_with(DoseTile::new);
            #[allow(clippy::cast_possible_truncation)]
            let add = (energy / area) as f32;
            tile.cells[index] += add;
            tile.version = version;
            deposit.stored_j += f64::from(add) * area;
            deposit.cells.push(cell);
        }
        deposit
    }

    /// Removes every dose.
    pub fn clear(&mut self) {
        self.tiles.clear();
        self.version += 1;
    }
}
