//! The area the tool centre may travel in: the stock footprint shrunk by the tool radius, in coordinates centred on
//! the stock. Every generator stays inside it, so no demo move leaves the stock envelope.
use crate::stocks::Outline;

/// Usable region of one stock for one tool.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    outline: Outline,
    radius: f64,
    scale: f64,
}

impl Region {
    /// Region for a tool of this diameter.
    #[must_use]
    pub fn new(outline: Outline, tool_diameter: f64) -> Self {
        Self { outline, radius: tool_diameter / 2.0, scale: 1.0 }
    }

    /// The same area with its half extents multiplied by `factor` (at most 1).
    #[must_use]
    pub fn scaled(&self, factor: f64) -> Self {
        Self { scale: self.scale * factor.clamp(0.0, 1.0), ..*self }
    }

    /// Half extents of the usable area (zero when the tool is larger than the stock).
    #[must_use]
    pub fn half(&self) -> (f64, f64) {
        let (a, b) = self.full_half();
        (a * self.scale, b * self.scale)
    }

    /// True when the point is inside the usable area.
    #[must_use]
    pub fn contains(&self, p: (f64, f64)) -> bool {
        let (hx, hy) = self.half();
        if self.is_disc() { p.0.hypot(p.1) <= hx + 1e-9 } else { p.0.abs() <= hx + 1e-9 && p.1.abs() <= hy + 1e-9 }
    }

    fn full_half(&self) -> (f64, f64) {
        match self.outline {
            Outline::Rect { w, h } => ((w / 2.0 - self.radius).max(0.0), (h / 2.0 - self.radius).max(0.0)),
            Outline::Disc { d } => {
                let r = (d / 2.0 - self.radius).max(0.0);
                (r, r)
            }
        }
    }

    /// True for a round footprint.
    #[must_use]
    pub fn is_disc(&self) -> bool {
        matches!(self.outline, Outline::Disc { .. })
    }

    /// Radius of the largest circle inside the usable area.
    #[must_use]
    pub fn inscribed(&self) -> f64 {
        let (a, b) = self.half();
        a.min(b)
    }

    /// Radius of the smallest circle around the usable area.
    #[must_use]
    pub fn bounding(&self) -> f64 {
        let (a, b) = self.half();
        a.hypot(b)
    }

    /// True when the usable area has no extent (stock smaller than the tool).
    #[must_use]
    pub fn degenerate(&self) -> bool {
        let (a, b) = self.half();
        a < 1e-6 || b < 1e-6
    }

    /// Parameter range `[t0, t1]` for which `p + t * d` (unit `d`) lies in the usable area.
    #[must_use]
    pub fn clip(&self, p: (f64, f64), d: (f64, f64)) -> Option<(f64, f64)> {
        let (hx, hy) = self.half();
        let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
        if self.is_disc() {
            let b = p.0 * d.0 + p.1 * d.1;
            let c = p.0 * p.0 + p.1 * p.1 - hx * hx;
            let disc = b * b - c;
            if disc < 0.0 {
                return None;
            }
            let s = disc.sqrt();
            (t0, t1) = (-b - s, -b + s);
        } else {
            for (pos, dir, half) in [(p.0, d.0, hx), (p.1, d.1, hy)] {
                if dir.abs() < 1e-12 {
                    if pos.abs() > half + 1e-9 {
                        return None;
                    }
                } else {
                    let (a, b) = ((-half - pos) / dir, (half - pos) / dir);
                    t0 = t0.max(a.min(b));
                    t1 = t1.min(a.max(b));
                }
            }
        }
        (t0 <= t1).then_some((t0, t1))
    }

    /// Closed outline of the usable area shrunk by `inset` (never below a point), first point repeated at the end.
    #[must_use]
    pub fn loop_at(&self, inset: f64) -> Vec<(f64, f64)> {
        let (hx, hy) = self.half();
        if self.is_disc() {
            return circle((0.0, 0.0), (hx - inset).max(0.0));
        }
        let (a, b) = ((hx - inset).max(0.0), (hy - inset).max(0.0));
        vec![(-a, -b), (a, -b), (a, b), (-a, b), (-a, -b)]
    }
}

/// Polygon approximating a circle (chord error under 0.01 mm), first point repeated at the end.
#[must_use]
pub fn circle(c: (f64, f64), r: f64) -> Vec<(f64, f64)> {
    if r < 1e-6 {
        return vec![c, c];
    }
    let n = (std::f64::consts::PI / (1.0 - 0.01 / r.max(0.011)).clamp(-1.0, 1.0).acos()).ceil().clamp(16.0, 360.0) as usize;
    (0..=n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i % n) as f64 / n as f64;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_clip_and_degenerate() {
        let r = Region::new(Outline::Rect { w: 100.0, h: 50.0 }, 10.0);
        assert_eq!(r.half(), (45.0, 20.0));
        let (t0, t1) = r.clip((0.0, 0.0), (1.0, 0.0)).unwrap();
        assert!((t0 + 45.0).abs() < 1e-9 && (t1 - 45.0).abs() < 1e-9);
        assert!(r.clip((0.0, 30.0), (1.0, 0.0)).is_none());
        assert!(Region::new(Outline::Rect { w: 8.0, h: 50.0 }, 10.0).degenerate());
    }

    #[test]
    fn disc_clip_and_loop_stay_inside() {
        let r = Region::new(Outline::Disc { d: 25.0 }, 3.0);
        let (t0, t1) = r.clip((0.0, 0.0), (0.0, 1.0)).unwrap();
        assert!((t1 - 11.0).abs() < 1e-9 && (t0 + 11.0).abs() < 1e-9);
        assert!(r.loop_at(0.0).iter().all(|p| p.0.hypot(p.1) <= 11.0 + 1e-9));
    }
}
