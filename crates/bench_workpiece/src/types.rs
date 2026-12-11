//! Core types of the tri-dexel workpiece (spec 04 4.4 and 4.5): axes, tile and cell ids, intervals and the
//! constants every other module shares. The axis discriminants are the wire values of the `SBTL` header
//! (spec 04 4.23.1), so they are fixed.
use glam::DVec3;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::fmt;
use std::str::FromStr;
use ts_rs::TS;

/// Intervals shorter than this are dropped, mm.
pub const MIN_INTERVAL_MM: f32 = 1.0e-4;
/// At most 32 x 32 rays per engine tile.
pub const MAX_TILE_EDGE: u16 = 32;
/// Cell side in level-0 rays: `S = 256 * full pitch`.
pub const CELL_RAYS_AT_LEVEL_0: u16 = 256;

/// Tile edge in rays at level `k`: 32 for `k <= 3` (negative levels included), `256 >> k` for `k = 4..=6`.
#[must_use]
pub fn tile_edge(level: i8) -> u16 {
    if level <= 3 {
        MAX_TILE_EDGE
    } else {
        CELL_RAYS_AT_LEVEL_0 >> level.min(6)
    }
}

/// One of the three ray sets. The numeric values are the wire values (spec 04 4.23).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Rays along Z (one per `(x, y)` lattice position).
    Z = 0,
    /// Rays along X (one per `(y, z)`).
    X = 1,
    /// Rays along Y (one per `(x, z)`).
    Y = 2,
}

impl Axis {
    /// The three sets in wire order.
    pub const ALL: [Axis; 3] = [Axis::Z, Axis::X, Axis::Y];

    /// The two axes perpendicular to this one, in the order that defines tile `(u, v)` and ray `(a, b)`:
    /// Z -> (X, Y), X -> (Y, Z), Y -> (X, Z).
    #[must_use]
    pub fn plane_axes(self) -> (Axis, Axis) {
        match self {
            Axis::Z => (Axis::X, Axis::Y),
            Axis::X => (Axis::Y, Axis::Z),
            Axis::Y => (Axis::X, Axis::Z),
        }
    }

    /// The wire value.
    #[must_use]
    pub fn wire(self) -> u8 {
        self as u8
    }

    /// The axis of a wire value (0, 1 or 2).
    #[must_use]
    pub fn from_wire(value: u8) -> Option<Axis> {
        match value {
            0 => Some(Axis::Z),
            1 => Some(Axis::X),
            2 => Some(Axis::Y),
            _ => None,
        }
    }

    /// Index into `[x, y, z]` component arrays.
    #[must_use]
    pub fn component(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    /// The coordinate of `point` along this axis.
    #[must_use]
    pub fn coord(self, point: DVec3) -> f64 {
        point.to_array()[self.component()]
    }

    /// The unit vector along this axis.
    #[must_use]
    pub fn unit(self) -> DVec3 {
        match self {
            Axis::X => DVec3::X,
            Axis::Y => DVec3::Y,
            Axis::Z => DVec3::Z,
        }
    }

    /// Lower-case letter used in tile id strings.
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Axis::X => 'x',
            Axis::Y => 'y',
            Axis::Z => 'z',
        }
    }
}

pub use bench_types::resolution::CellId;

/// One engine tile: a square of rays of one set at one level, restricted to one cell layer along the ray axis.
/// Ordering is `(axis, level, u, v, w)` lexicographic, which every deterministic iteration relies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct TileId {
    /// Ray set.
    pub axis: Axis,
    /// Level `k` (0 = full pitch).
    pub level: i8,
    /// Tile index along the first perpendicular axis.
    pub u: i32,
    /// Tile index along the second perpendicular axis.
    pub v: i32,
    /// Cell layer along the ray axis.
    pub w: i32,
}

impl fmt::Display for TileId {
    /// `axis/level/u/v/w`, for example `z/0/3/17/0` (spec 06 tile routes).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}/{}/{}", self.axis.letter(), self.level, self.u, self.v, self.w)
    }
}

impl From<TileId> for String {
    fn from(id: TileId) -> String {
        id.to_string()
    }
}

impl TryFrom<String> for TileId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl FromStr for TileId {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let parts: Vec<&str> = text.split('/').collect();
        let [axis, level, u, v, w] = parts.as_slice() else {
            return Err(format!("tile id `{text}` is not axis/level/u/v/w"));
        };
        let axis = match *axis {
            "z" | "0" => Axis::Z,
            "x" | "1" => Axis::X,
            "y" | "2" => Axis::Y,
            other => return Err(format!("unknown axis `{other}`")),
        };
        let number = |s: &str| s.parse::<i32>().map_err(|e| format!("`{s}`: {e}"));
        let level = level.parse::<i8>().map_err(|e| format!("level `{level}`: {e}"))?;
        Ok(TileId { axis, level, u: number(u)?, v: number(v)?, w: number(w)? })
    }
}

/// Interval flag bits.
pub mod flags {
    /// The low end is a face of the original stock.
    pub const LO_STOCK_FACE: u8 = 1;
    /// The high end is a face of the original stock.
    pub const HI_STOCK_FACE: u8 = 2;
    /// The interval was deposited (printing).
    pub const DEPOSITED: u8 = 4;
}

/// One run of material along a ray, `[lo, hi)` in mm from the lattice origin along the ray axis. 12 bytes,
/// byte-identical to the `SBTL` interval encoding.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct Interval {
    /// Start, inclusive.
    pub lo: f32,
    /// End, exclusive.
    pub hi: f32,
    /// Material id, never 0 (air).
    pub material: u8,
    /// Tag id: which tool or process created this surface.
    pub tag: u8,
    /// `flags::*` bits.
    pub flags: u8,
    /// Zero.
    pub reserved: u8,
}

const _: () = assert!(std::mem::size_of::<Interval>() == 12);

impl Interval {
    /// A new interval with zero reserved byte.
    #[must_use]
    pub const fn new(lo: f32, hi: f32, material: u8, tag: u8, flags: u8) -> Self {
        Self { lo, hi, material, tag, flags, reserved: 0 }
    }

    /// Length in mm.
    #[must_use]
    pub fn len(&self) -> f32 {
        self.hi - self.lo
    }

    /// Whether the interval is empty (never stored).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hi <= self.lo
    }

    /// The half-open membership rule `lo <= c < hi` (spec 04 4.4); the only place that encodes it.
    #[must_use]
    pub fn contains(&self, c: f32) -> bool {
        self.lo <= c && c < self.hi
    }

    /// Same material, tag and flags (the merge condition).
    #[must_use]
    pub fn same_kind(&self, other: &Interval) -> bool {
        self.material == other.material && self.tag == other.tag && self.flags == other.flags
    }

    /// Bitwise equality (floats compared by bits, for deterministic collapse).
    #[must_use]
    pub fn bits_eq(&self, other: &Interval) -> bool {
        self.lo.to_bits() == other.lo.to_bits()
            && self.hi.to_bits() == other.hi.to_bits()
            && self.same_kind(other)
    }

    /// The 12 wire bytes.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 12] {
        let mut out = [0_u8; 12];
        out[0..4].copy_from_slice(&self.lo.to_le_bytes());
        out[4..8].copy_from_slice(&self.hi.to_le_bytes());
        out[8] = self.material;
        out[9] = self.tag;
        out[10] = self.flags;
        out[11] = self.reserved;
        out
    }

    /// Decodes 12 wire bytes.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; 12]) -> Self {
        let f = |i: usize| f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        Self { lo: f(0), hi: f(4), material: bytes[8], tag: bytes[9], flags: bytes[10], reserved: bytes[11] }
    }
}

/// Offset into a dense tile's pool, live length and reserved capacity. 8 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RayHead {
    /// Pool offset, `u32::MAX` for an absent ray (outside the lattice or the bounds).
    pub offset: u32,
    /// Live intervals.
    pub len: u16,
    /// Reserved slots at `offset`.
    pub cap: u16,
}

const _: () = assert!(std::mem::size_of::<RayHead>() == 8);

impl RayHead {
    /// The head of an absent ray.
    pub const ABSENT: RayHead = RayHead { offset: u32::MAX, len: 0, cap: 0 };

    /// Whether the ray exists.
    #[must_use]
    pub fn present(&self) -> bool {
        self.offset != u32::MAX
    }
}

/// Scratch buffer for one ray's intervals.
pub type IntervalBuf = SmallVec<[Interval; 8]>;

/// Material id; 0 is air and never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MaterialId(pub u8);

/// Tag id: which (process, tool) pair created a surface; 0 = stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TagId(pub u8);

/// An axis-aligned box in `PartFrame`, mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    /// Minimum corner.
    pub min: DVec3,
    /// Maximum corner.
    pub max: DVec3,
}

impl Aabb {
    /// The empty box (union identity).
    pub const EMPTY: Aabb = Aabb { min: DVec3::splat(f64::INFINITY), max: DVec3::splat(f64::NEG_INFINITY) };

    /// Union with another box.
    #[must_use]
    pub fn union(self, other: Aabb) -> Aabb {
        Aabb { min: self.min.min(other.min), max: self.max.max(other.max) }
    }

    /// Whether the boxes overlap (closed).
    #[must_use]
    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }

    /// Whether the box is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.min.cmpgt(self.max).any()
    }
}
