//! Unsupported-bead and first-layer checks (spec 05 5.5.5, plan 05 PR-11), run after the bead's edit so the
//! queries see the workpiece including this bead and every earlier edit of the batch.
//!
//! Samples every `sample_mm` along the bead centreline (at most `budget` per bead). A sample is supported when
//! material (or the plate) lies within `max_drop_mm` below the bead bottom, ignoring the bead itself. More than
//! `unsupported_fraction` of unsupported samples on a bead longer than `max_bridge_mm` raises
//! `FDM_UNSUPPORTED_BEAD`; a bead with nothing at all below it whose plate gap is above two bead heights raises
//! `FDM_FIRST_LAYER_FLOATING`.
use super::{BeadRecord, ExtrusionProcess};
use crate::process::{ProcessOutput, WorkpieceQuery};
use crate::warnings::{FDM_FIRST_LAYER_FLOATING, FDM_UNSUPPORTED_BEAD};

/// Beads whose bottom is at most this many bead heights above the plate count as first layer.
pub const FIRST_LAYER_WINDOW: f64 = 6.0;

/// Support check settings (spec 05 5.5.5 `UnsupportedCheck::Strict` defaults).
#[derive(Debug, Clone, PartialEq)]
pub struct SupportParams {
    /// Check at all.
    pub enabled: bool,
    /// Sample spacing along the bead, mm.
    pub sample_mm: f64,
    /// Deepest gap that still supports, mm.
    pub max_drop_mm: f64,
    /// Fraction of unsupported samples that makes a bead unsupported.
    pub unsupported_fraction: f64,
    /// Bridges up to this length are allowed, mm.
    pub max_bridge_mm: f64,
    /// Samples per bead at most.
    pub budget: usize,
}

impl Default for SupportParams {
    fn default() -> Self {
        Self {
            enabled: true,
            sample_mm: 0.5,
            max_drop_mm: 0.6,
            unsupported_fraction: 0.4,
            max_bridge_mm: 20.0,
            budget: 64,
        }
    }
}

/// Runs the checks for one deposited bead.
pub(super) fn check(
    p: &mut ExtrusionProcess,
    bead: &BeadRecord,
    wp: &dyn WorkpieceQuery,
    out: &mut ProcessOutput,
) {
    let s = p.params.support.clone();
    if !s.enabled {
        return;
    }
    let length = bead.start.distance(bead.end);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let samples = ((length / s.sample_mm).ceil() as usize + 1).clamp(1, s.budget.max(1));
    let bottom = bead.start.z - bead.height_mm;
    let plate = p.plate_z(wp);
    let eps = wp.pitch_mm() / 2.0;
    let mut unsupported = 0usize;
    let mut first: Option<glam::DVec3> = None;
    let mut anything_below = false;
    for i in 0..samples {
        #[allow(clippy::cast_precision_loss)]
        let u = if samples > 1 { i as f64 / (samples - 1) as f64 } else { 0.5 };
        let at = bead.start.lerp(bead.end, u);
        let below = wp.surface_below(at.x, at.y, bottom - eps);
        anything_below |= below.is_some();
        let support = below.unwrap_or(plate).max(plate);
        if bottom - support > s.max_drop_mm {
            unsupported += 1;
            first.get_or_insert(at);
        }
    }
    let gap = bottom - plate;
    // A first-layer bead (within `FIRST_LAYER_WINDOW` bead heights of the plate) with nothing under it.
    let floating =
        !anything_below && gap > 2.0 * bead.height_mm && gap <= FIRST_LAYER_WINDOW * bead.height_mm;
    p.latch(
        FDM_FIRST_LAYER_FLOATING,
        floating,
        || format!("first layer {gap:.2} mm above the plate (bead height {:.2} mm)", bead.height_mm),
        out,
    );
    #[allow(clippy::cast_precision_loss)]
    let ratio = unsupported as f64 / samples as f64;
    let flagged = !floating && length > s.max_bridge_mm && ratio > s.unsupported_fraction;
    if flagged {
        p.stats.unsupported_beads += 1;
    }
    let at = first.unwrap_or(bead.start);
    p.latch(
        FDM_UNSUPPORTED_BEAD,
        flagged,
        || {
            format!(
                "bead over air at ({:.2}, {:.2}, {:.2}): {:.0}% of it unsupported",
                at.x,
                at.y,
                at.z,
                ratio * 100.0
            )
        },
        out,
    );
}
