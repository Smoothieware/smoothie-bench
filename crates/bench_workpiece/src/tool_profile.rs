//! Tool profiles (spec 04 4.10.1, plan 04 WP-12): solids of revolution described by a polyline of `(r, h)`
//! points from the tip upward, with builders for the standard cutter shapes and arc tessellation.
use crate::error::WorkpieceError;
use serde::{Deserialize, Serialize};

/// One profile point, mm (`r >= 0`, `h` non-decreasing).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfilePoint {
    /// Radius.
    pub r: f32,
    /// Height above the tip.
    pub h: f32,
}

/// Shape family of a profile (informational; the geometry is the polyline).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ToolKind {
    /// Flat end mill.
    Flat,
    /// Ball end mill.
    Ball,
    /// Bull-nose end mill.
    BullNose {
        /// Corner radius, mm.
        corner_radius: f64,
    },
    /// V-bit, engraving cone or chamfer mill.
    Cone {
        /// Included angle, degrees.
        included_angle_deg: f64,
    },
    /// Twist drill.
    Drill {
        /// Point angle, degrees.
        point_angle_deg: f64,
    },
    /// Extrusion bead (spec 04 4.10.6).
    ExtruderBead {
        /// Bead width, mm.
        width_mm: f64,
        /// Bead height (layer height), mm.
        height_mm: f64,
    },
    /// Arbitrary polyline.
    Custom,
}

/// Segments per quarter arc of a bead profile.
pub const BEAD_ARC_SEGMENTS: u32 = 8;

/// One frustum between consecutive profile points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    /// Radius at `h0`.
    pub r0: f64,
    /// Lower height.
    pub h0: f64,
    /// Radius at `h1`.
    pub r1: f64,
    /// Upper height.
    pub h1: f64,
}

/// A solid of revolution about the local +Z axis, tip at the origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolProfile {
    /// Points from the tip upward; `points[0]` is on the axis or the tip flat.
    pub points: Vec<ProfilePoint>,
    /// Height range that removes material; above it the body is shank.
    pub cutting_length_mm: f64,
    /// Total length.
    pub total_length_mm: f64,
    /// Shape family.
    pub kind: ToolKind,
    /// Largest radius.
    pub max_radius_mm: f64,
    /// Smallest radius of curvature that matters for substep spacing (spec 04 4.10.3 `R_min`).
    pub feature_radius_mm: f64,
}

/// Number of segments for an arc of radius `rho` over `theta` radians with chord error `e` (at least 2).
#[must_use]
pub fn arc_segments(rho: f64, theta: f64, e: f64) -> u32 {
    if rho <= e || e <= 0.0 {
        return 2;
    }
    let step = 2.0 * libm::acos(1.0 - e / rho);
    ((theta / step).ceil() as u32).max(2)
}

fn point(r: f64, h: f64) -> ProfilePoint {
    ProfilePoint { r: r as f32, h: h as f32 }
}

/// Default chord error for a pitch: `pitch / 20`, never above 0.005 mm.
#[must_use]
pub fn default_chord_error(pitch: f64) -> f64 {
    (pitch / 20.0).min(0.005)
}

impl ToolProfile {
    fn finish(points: Vec<ProfilePoint>, cut: f64, total: f64, kind: ToolKind, feature: f64) -> Self {
        let max_radius = points.iter().map(|p| f64::from(p.r)).fold(0.0, f64::max);
        Self {
            points,
            cutting_length_mm: cut,
            total_length_mm: total,
            kind,
            max_radius_mm: max_radius,
            feature_radius_mm: feature,
        }
    }

    fn shank(points: &mut Vec<ProfilePoint>, radius: f64, cut: f64, shank_diameter: f64, total: f64) {
        points.push(point(radius, cut));
        let shank = if shank_diameter > 0.0 { shank_diameter / 2.0 } else { radius };
        if total > cut {
            points.push(point(shank, cut));
            points.push(point(shank, total));
        }
    }

    /// Flat end mill: `(0,0) -> (R,0) -> (R,cut)`, then the shank.
    #[must_use]
    pub fn flat(diameter: f64, cut_length: f64, shank_diameter: f64, total_length: f64) -> Self {
        let r = diameter / 2.0;
        let mut points = vec![point(0.0, 0.0), point(r, 0.0)];
        Self::shank(&mut points, r, cut_length, shank_diameter, total_length);
        Self::finish(points, cut_length, total_length.max(cut_length), ToolKind::Flat, r)
    }

    /// Ball end mill: quarter circle from the tip to `(R, R)`, straight to `cut`, then the shank.
    #[must_use]
    pub fn ball(
        diameter: f64,
        cut_length: f64,
        shank_diameter: f64,
        total_length: f64,
        chord_error: f64,
    ) -> Self {
        let r = diameter / 2.0;
        let n = arc_segments(r, std::f64::consts::FRAC_PI_2, chord_error);
        let mut points = Vec::with_capacity(n as usize + 4);
        for i in 0..=n {
            let t = std::f64::consts::FRAC_PI_2 * f64::from(i) / f64::from(n);
            points.push(point(r * libm::sin(t), r - r * libm::cos(t)));
        }
        Self::shank(&mut points, r, cut_length.max(r), shank_diameter, total_length);
        Self::finish(points, cut_length.max(r), total_length.max(cut_length), ToolKind::Ball, r)
    }

    /// Bull-nose end mill: flat to `R - rc`, quarter arc to `(R, rc)`, straight to `cut`, then the shank.
    #[must_use]
    pub fn bull_nose(
        diameter: f64,
        corner_radius: f64,
        cut_length: f64,
        shank_diameter: f64,
        total_length: f64,
        chord_error: f64,
    ) -> Self {
        let r = diameter / 2.0;
        let rc = corner_radius.clamp(0.0, r);
        let mut points = vec![point(0.0, 0.0)];
        let n = arc_segments(rc, std::f64::consts::FRAC_PI_2, chord_error);
        for i in 0..=n {
            let t = std::f64::consts::FRAC_PI_2 * f64::from(i) / f64::from(n);
            points.push(point(r - rc + rc * libm::sin(t), rc - rc * libm::cos(t)));
        }
        Self::shank(&mut points, r, cut_length.max(rc), shank_diameter, total_length);
        let kind = ToolKind::BullNose { corner_radius: rc };
        Self::finish(points, cut_length.max(rc), total_length.max(cut_length), kind, rc.max(r / 4.0))
    }

    /// V-bit: tip flat `tf`, cone to `max_diameter`, straight to `total_length`.
    #[must_use]
    pub fn cone(
        included_angle_deg: f64,
        max_diameter: f64,
        tip_flat_diameter: f64,
        total_length: f64,
    ) -> Self {
        let rmax = max_diameter / 2.0;
        let tf = (tip_flat_diameter / 2.0).clamp(0.0, rmax);
        let half = (included_angle_deg / 2.0).to_radians();
        let height = (rmax - tf) / libm::tan(half);
        let mut points = vec![point(0.0, 0.0)];
        if tf > 0.0 {
            points.push(point(tf, 0.0));
        }
        points.push(point(rmax, height));
        if total_length > height {
            points.push(point(rmax, total_length));
        }
        let feature = if tf > 0.0 { tf } else { rmax / 4.0 };
        let kind = ToolKind::Cone { included_angle_deg };
        Self::finish(points, height, total_length.max(height), kind, feature)
    }

    /// Twist drill: point cone `(0,0) -> (R, R / tan(point/2))`, straight to `cut`, shank of the same radius.
    #[must_use]
    pub fn drill(diameter: f64, point_angle_deg: f64, cut_length: f64, total_length: f64) -> Self {
        let r = diameter / 2.0;
        let tip = r / libm::tan((point_angle_deg / 2.0).to_radians());
        let mut points = vec![point(0.0, 0.0), point(r, tip)];
        Self::shank(&mut points, r, cut_length.max(tip), 0.0, total_length);
        let kind = ToolKind::Drill { point_angle_deg };
        Self::finish(points, cut_length.max(tip), total_length.max(cut_length), kind, r)
    }

    /// Extrusion bead (spec 04 4.10.6): the stadium cross-section of width `w` and height `h` as a solid of
    /// revolution about the vertical through the nozzle, from the bead bottom (the profile tip) to its top. At
    /// height `t` the radius is `(w - h) / 2 + sqrt((h/2)^2 - (t - h/2)^2)`; the arcs use [`BEAD_ARC_SEGMENTS`]
    /// segments per quarter (a polyline through points on the arc, under 0.1 percent smaller than the true
    /// stadium's cross-section).
    #[must_use]
    pub fn bead(width: f64, height: f64) -> Self {
        let h = height.max(1e-3);
        let w = width.max(h);
        let core = (w - h) / 2.0;
        let rho = h / 2.0;
        let n = 2 * BEAD_ARC_SEGMENTS;
        // The tip sits on the axis; the arc starts at (core, 0), which is the tip itself for a round bead.
        let first = u32::from(core <= 0.0);
        let points = std::iter::once(point(0.0, 0.0))
            .chain((first..=n).map(|i| {
                let theta = std::f64::consts::PI * f64::from(i) / f64::from(n);
                point(core + rho * libm::sin(theta), rho - rho * libm::cos(theta))
            }))
            .collect();
        Self::finish(points, h, h, ToolKind::ExtruderBead { width_mm: w, height_mm: h }, rho)
    }

    /// A custom polyline, validated.
    pub fn custom(points: Vec<ProfilePoint>, cutting_length: f64) -> Result<Self, WorkpieceError> {
        let total = points.last().map_or(0.0, |p| f64::from(p.h));
        let profile = Self::finish(points, cutting_length, total, ToolKind::Custom, 0.0);
        let feature = profile.max_radius_mm;
        let profile = Self { feature_radius_mm: feature, ..profile };
        profile.validate()?;
        Ok(profile)
    }

    /// `WP_TOOL_PROFILE_INVALID` for fewer than 2 points, NaN, negative radius, decreasing height, a tip off
    /// the axis or no positive radius.
    pub fn validate(&self) -> Result<(), WorkpieceError> {
        let bad = |m: &str| Err(WorkpieceError::ToolProfileInvalid(m.to_owned()));
        if self.points.len() < 2 {
            return bad("fewer than 2 points");
        }
        if self.points.iter().any(|p| !p.r.is_finite() || !p.h.is_finite()) {
            return bad("a point is not finite");
        }
        if self.points.iter().any(|p| p.r < 0.0) {
            return bad("negative radius");
        }
        if self.points.windows(2).any(|w| w[1].h < w[0].h) {
            return bad("decreasing height");
        }
        if self.points[0].h != 0.0 {
            return bad("the profile does not start at the tip (h = 0)");
        }
        if self.max_radius_mm <= 0.0 {
            return bad("no positive radius");
        }
        if self.cutting_length_mm.is_nan() || self.cutting_length_mm <= 0.0 {
            return bad("cutting length must be positive");
        }
        Ok(())
    }

    /// Frusta of consecutive points (radii scaled by `scale`), clipped to `h <= limit`; zero-height discs are
    /// skipped (they bound neighbouring frusta, which carry the volume).
    #[must_use]
    pub fn frusta(&self, scale: f64, limit: f64) -> Vec<Frustum> {
        let mut out = Vec::with_capacity(self.points.len());
        for pair in self.points.windows(2) {
            let (r0, h0) = (f64::from(pair[0].r) * scale, f64::from(pair[0].h));
            let (mut r1, mut h1) = (f64::from(pair[1].r) * scale, f64::from(pair[1].h));
            if h0 >= limit {
                break;
            }
            if h1 > limit {
                r1 = r0 + (r1 - r0) * (limit - h0) / (h1 - h0);
                h1 = limit;
            }
            if h1 - h0 < 1e-9 {
                continue;
            }
            out.push(Frustum { r0, h0, r1, h1 });
        }
        out
    }

    /// Largest radius at or below `limit`.
    #[must_use]
    pub fn max_radius_below(&self, limit: f64) -> f64 {
        self.frusta(1.0, limit).iter().map(|f| f.r0.max(f.r1)).fold(0.0, f64::max)
    }

    /// The profile radius at height `h` (0 outside `[0, total]`); the reference oracle's independent model.
    #[must_use]
    pub fn radius_at(&self, h: f64) -> f64 {
        let mut best: Option<f64> = None;
        for pair in self.points.windows(2) {
            let (h0, h1) = (f64::from(pair[0].h), f64::from(pair[1].h));
            if h < h0 || h > h1 {
                continue;
            }
            let r = if h1 - h0 < 1e-12 {
                f64::from(pair[0].r.max(pair[1].r))
            } else {
                f64::from(pair[0].r) + (f64::from(pair[1].r) - f64::from(pair[0].r)) * (h - h0) / (h1 - h0)
            };
            best = Some(best.map_or(r, |b: f64| b.max(r)));
        }
        best.unwrap_or(0.0)
    }
}
