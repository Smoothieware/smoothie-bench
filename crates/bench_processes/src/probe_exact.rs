//! Contact timing for a spherical tip moving along a part-frame chord.
use bench_types::SimTime;
use bench_workpiece::engine::SphereContact;
use bench_workpiece::error::WorkpieceError;
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;

/// Sphere-centre motion over one closed segment.
#[derive(Clone, Copy, Debug)]
pub struct ProbeMotion {
    /// Centre at the beginning of the segment, in part coordinates.
    pub from: DVec3,
    /// Centre at the end of the segment, in part coordinates.
    pub to: DVec3,
    /// Simulated time of `from`.
    pub start: SimTime,
    /// Simulated time of `to`.
    pub end: SimTime,
}

/// A first sampled hit, refined to a spatial bracket.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeContact {
    /// Time the tip touched the part, rounded up to a simulated microsecond.
    pub time: SimTime,
    /// Fraction along the centre's motion.
    pub fraction: f64,
    /// Contact point and material detected on the ray.
    pub surface: SphereContact,
    /// Outward direction from the contact point towards the tip centre.
    pub normal: DVec3,
    /// Width of the final motion bracket, excluding lateral sampling error.
    pub bracket_mm: f64,
    /// Whether the tip was already touching the part at the start.
    pub already_touching: bool,
}

/// Finds the first sampled hit along the chord and bisects the transition from air to material.
/// The tolerance controls the motion bracket. A brief grazing hit between samples can be missed.
pub fn first_sphere_contact(
    workpiece: &TriDexelWorkpiece,
    motion: ProbeMotion,
    radius_mm: f64,
    tolerance_mm: f64,
    accepts_material: impl Fn(MaterialId) -> bool,
) -> Result<Option<ProbeContact>, WorkpieceError> {
    if !motion.from.is_finite()
        || !motion.to.is_finite()
        || motion.end < motion.start
        || !radius_mm.is_finite()
        || radius_mm <= 0.0
        || !tolerance_mm.is_finite()
        || tolerance_mm <= 0.0
    {
        return Err(WorkpieceError::ProbeQueryInvalid("invalid probe motion, radius or tolerance".into()));
    }
    let distance = motion.from.distance(motion.to);
    let pitch = workpiece.dims().pitch;
    // A lateral displacement of this scale adds at most one tolerance to the depth of a spherical cap.
    let spacing = pitch.min((radius_mm * tolerance_mm).sqrt());
    let sample_count = (distance / radius_mm.min(pitch * 0.5)).ceil().max(1.0);
    if sample_count > 10_000.0 {
        return Err(WorkpieceError::ProbeQueryInvalid("probe motion needs a shorter segment".into()));
    }
    let sample_count = sample_count as u32;
    let at = |fraction| motion.from.lerp(motion.to, fraction);
    let query = |fraction| workpiece.sphere_contact(at(fraction), radius_mm, spacing, &accepts_material);
    let contact = |fraction: f64, surface: SphereContact, bracket_mm: f64| {
        let duration = motion.end.0 - motion.start.0;
        let elapsed = ((duration as f64) * fraction).ceil() as u64;
        ProbeContact {
            time: SimTime(motion.start.0 + elapsed.min(duration)),
            fraction,
            normal: (at(fraction) - surface.point_mm).normalize_or_zero(),
            surface,
            bracket_mm,
            already_touching: fraction == 0.0,
        }
    };
    if let Some(hit) = query(0.0)? {
        return Ok(Some(contact(0.0, hit, 0.0)));
    }
    if distance == 0.0 {
        return Ok(None);
    }
    let mut lo = 0.0;
    for sample in 1..=sample_count {
        let mut hi = f64::from(sample) / f64::from(sample_count);
        if let Some(mut hit) = query(hi)? {
            while (hi - lo) * distance > tolerance_mm {
                let mid = (lo + hi) * 0.5;
                if mid.total_cmp(&lo).is_eq() || mid.total_cmp(&hi).is_eq() {
                    break;
                }
                if let Some(mid_hit) = query(mid)? {
                    hi = mid;
                    hit = mid_hit;
                } else {
                    lo = mid;
                }
            }
            return Ok(Some(contact(hi, hit, (hi - lo) * distance)));
        }
        lo = hi;
    }
    Ok(None)
}
