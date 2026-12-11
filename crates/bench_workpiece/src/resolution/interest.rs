//! Interest registry (spec 12 section 12.5, plan 12 AR-11): who wants which region at which level, until
//! when. One interest per source key; time is passed in (milliseconds of wall time), so the registry is pure.
use bench_types::resolution::{InterestSource, Region};
use glam::DVec3;
use std::collections::BTreeMap;

/// Lifetime of a view interest after its last hint, ms.
pub const VIEW_TTL_MS: u64 = 10_000;
/// Lifetime of a render-camera interest, ms.
pub const RENDER_TTL_MS: u64 = 30_000;
/// Lifetime of a warning-focus interest, ms.
pub const WARNING_TTL_MS: u64 = 60_000;
/// Lifetime of a verification interest, ms.
pub const VERIFY_TTL_MS: u64 = 2_000;

/// One interest.
#[derive(Clone, Debug, PartialEq)]
pub struct Interest {
    /// Registry id (stable while the key lives).
    pub id: u64,
    /// Source, also the key.
    pub source: InterestSource,
    /// Region, part frame.
    pub region: Region,
    /// Wanted level (finer is lower); ignored for frustum regions, whose level comes from screen-space error.
    pub wanted_level: i8,
    /// 0 is the highest priority.
    pub priority: u8,
    /// Expiry, ms (`None`: until removed).
    pub expires_at_ms: Option<u64>,
}

/// Every interest of one workpiece.
#[derive(Clone, Debug, Default)]
pub struct InterestRegistry {
    items: BTreeMap<InterestSource, Interest>,
    next: u64,
}

impl InterestRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces the interest of `source`; returns its id (kept across updates).
    pub fn upsert(
        &mut self,
        source: InterestSource,
        region: Region,
        wanted_level: i8,
        priority: u8,
        ttl_ms: Option<u64>,
        now_ms: u64,
    ) -> u64 {
        let expires_at_ms = ttl_ms.map(|t| now_ms.saturating_add(t));
        if let Some(item) = self.items.get_mut(&source) {
            item.region = region;
            item.wanted_level = wanted_level;
            item.priority = priority;
            item.expires_at_ms = expires_at_ms;
            return item.id;
        }
        self.next += 1;
        let id = self.next;
        self.items
            .insert(source.clone(), Interest { id, source, region, wanted_level, priority, expires_at_ms });
        id
    }

    /// Removes the interest of `source`; whether one existed.
    pub fn remove(&mut self, source: &InterestSource) -> bool {
        self.items.remove(source).is_some()
    }

    /// Removes every interest whose source matches `pred`; how many.
    pub fn remove_where(&mut self, pred: impl Fn(&InterestSource) -> bool) -> usize {
        let before = self.items.len();
        self.items.retain(|k, _| !pred(k));
        before - self.items.len()
    }

    /// Drops expired interests; how many.
    pub fn expire(&mut self, now_ms: u64) -> usize {
        let before = self.items.len();
        self.items.retain(|_, i| i.expires_at_ms.is_none_or(|t| t > now_ms));
        before - self.items.len()
    }

    /// The interest of `source`.
    #[must_use]
    pub fn get(&self, source: &InterestSource) -> Option<&Interest> {
        self.items.get(source)
    }

    /// Every interest, sorted by id (deterministic).
    #[must_use]
    pub fn snapshot(&self) -> Vec<Interest> {
        let mut out: Vec<Interest> = self.items.values().cloned().collect();
        out.sort_by_key(|i| i.id);
        out
    }

    /// Number of interests.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Interests per source kind (`view_camera`, `tool_tip`, ...).
    #[must_use]
    pub fn counts(&self) -> BTreeMap<String, u32> {
        let mut out = BTreeMap::new();
        for item in self.items.values() {
            *out.entry(item.source.kind().to_owned()).or_insert(0) += 1;
        }
        out
    }
}

/// Region of the tool-tip interest: a box around the sphere of radius `3 * tool_radius + 2 mm` at the tip,
/// stretched along the motion by `velocity * lookahead_ms` (spec 12.5), clipped to `bounds` (`None` outside).
#[must_use]
pub fn tool_tip_region(
    tip: DVec3,
    tool_radius_mm: f64,
    velocity_mm_s: DVec3,
    lookahead_ms: f64,
    bounds: (DVec3, DVec3),
) -> Option<Region> {
    let r = 3.0 * tool_radius_mm.max(0.0) + 2.0;
    let ahead = tip + velocity_mm_s * (lookahead_ms / 1000.0);
    let min = tip.min(ahead) - DVec3::splat(r);
    let max = tip.max(ahead) + DVec3::splat(r);
    clip_box(min, max, bounds)
}

/// Region of an extruder's nozzle interest: a box of `3 * nozzle_diameter` around the nozzle tip (the bead and
/// the layers it rests on), stretched along the motion by `velocity * lookahead_ms`, clipped to `bounds`.
#[must_use]
pub fn nozzle_region(
    tip: DVec3,
    nozzle_mm: f64,
    velocity_mm_s: DVec3,
    lookahead_ms: f64,
    bounds: (DVec3, DVec3),
) -> Option<Region> {
    let r = 3.0 * nozzle_mm.max(0.0);
    let ahead = tip + velocity_mm_s * (lookahead_ms / 1000.0);
    clip_box(tip.min(ahead) - DVec3::splat(r), tip.max(ahead) + DVec3::splat(r), bounds)
}

/// Region covering a tool whose axis is long and tilted (5-axis): the box of the segment from the tip to the
/// tip plus `axis * length`, padded by the radius rule above and clipped to `bounds`.
#[must_use]
pub fn tool_body_region(
    tip: DVec3,
    axis: DVec3,
    length_mm: f64,
    tool_radius_mm: f64,
    bounds: (DVec3, DVec3),
) -> Option<Region> {
    let r = 3.0 * tool_radius_mm.max(0.0) + 2.0;
    let top = tip + axis.normalize_or_zero() * length_mm.max(0.0);
    clip_box(tip.min(top) - DVec3::splat(r), tip.max(top) + DVec3::splat(r), bounds)
}

/// `[min, max]` clipped to `bounds` as an AABB region; `None` when they do not meet.
#[must_use]
pub fn clip_box(min: DVec3, max: DVec3, bounds: (DVec3, DVec3)) -> Option<Region> {
    let lo = min.max(bounds.0);
    let hi = max.min(bounds.1);
    (lo.cmple(hi).all() && lo.is_finite() && hi.is_finite())
        .then(|| Region::Aabb { min: lo.to_array(), max: hi.to_array() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aabb(a: f64, b: f64) -> Region {
        Region::Aabb { min: [a; 3], max: [b; 3] }
    }

    #[test]
    fn upsert_is_idempotent_and_keeps_the_id() {
        let mut r = InterestRegistry::new();
        let view = InterestSource::ViewCamera("ui-1".into());
        let id = r.upsert(view.clone(), aabb(0.0, 1.0), 0, 3, Some(VIEW_TTL_MS), 0);
        assert_eq!(r.upsert(view.clone(), aabb(0.0, 2.0), 0, 3, Some(VIEW_TTL_MS), 5), id);
        assert_eq!(r.len(), 1);
        assert_eq!(r.get(&view).map(|i| i.region.clone()), Some(aabb(0.0, 2.0)));
        r.upsert(InterestSource::ViewCamera("ui-2".into()), aabb(0.0, 1.0), 0, 3, Some(VIEW_TTL_MS), 0);
        assert_eq!(r.counts().get("view_camera"), Some(&2), "two clients give two interests");
    }

    #[test]
    fn interests_expire_after_their_ttl() {
        let mut r = InterestRegistry::new();
        r.upsert(InterestSource::ViewCamera("a".into()), aabb(0.0, 1.0), 0, 3, Some(VIEW_TTL_MS), 1000);
        r.upsert(InterestSource::UserPin("p".into()), aabb(0.0, 1.0), 0, 2, None, 1000);
        assert_eq!(r.expire(1000 + VIEW_TTL_MS - 1), 0);
        assert_eq!(r.expire(1000 + VIEW_TTL_MS), 1);
        assert_eq!(r.len(), 1, "pins never expire");
        assert!(r.remove(&InterestSource::UserPin("p".into())));
        assert!(r.is_empty());
    }

    #[test]
    fn tool_tip_region_covers_the_lookahead_and_is_clipped() {
        let bounds = (DVec3::ZERO, DVec3::splat(100.0));
        let Some(Region::Aabb { min, max }) =
            tool_tip_region(DVec3::new(50.0, 50.0, 10.0), 3.0, DVec3::new(100.0, 0.0, 0.0), 100.0, bounds)
        else {
            panic!("region")
        };
        assert_eq!(min.map(f64::to_bits), [39.0, 39.0, 0.0].map(f64::to_bits));
        assert_eq!(max.map(f64::to_bits), [71.0, 61.0, 21.0].map(f64::to_bits));
        assert!(tool_tip_region(DVec3::splat(500.0), 1.0, DVec3::ZERO, 100.0, bounds).is_none(), "outside");
        // A 5-axis tool tilted 45 degrees: the box covers the whole body segment.
        let Some(Region::Aabb { min, max }) =
            tool_body_region(DVec3::new(50.0, 50.0, 0.0), DVec3::new(1.0, 0.0, 1.0), 40.0, 2.0, bounds)
        else {
            panic!("body")
        };
        assert!(max[0] - min[0] > 28.0 + 16.0 - 1e-9 && max[2] > 28.0, "{min:?} {max:?}");
    }
}
