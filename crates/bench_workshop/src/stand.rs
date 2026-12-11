//! The table under a standalone machine (plan 20 section 20.4).
//!
//! The profile is chosen by beam theory, not by a vendor table: a generic hollow square extrusion of side `s`
//! with wall `max(1.5, s / 10)` mm in aluminium (E = 69 GPa, the usual figure for 6060 and 6063 alloys). The top frame has
//! two rails across the width, each simply supported and loaded at mid-span by half the machine weight, with a
//! stiffness limit of span/500. Each of four legs must also carry four times its share before Euler buckling
//! (pinned ends). Both checks use SI units. The smallest side from 20 to 100 mm in 10 mm steps that passes wins;
//! a machine too heavy for 100 mm gets 100 mm and a note. These are workshop-game rules, not an engineering certificate.
use crate::model::{HeightMode, StandSpec};

const YOUNG_PA: f64 = 69.0e9;
const GRAVITY: f64 = 9.81;
const SAFETY_ON_LEGS: f64 = 4.0;
const SPAN_STIFFNESS: f64 = 500.0;
/// Thickness of the wooden top in millimetres.
pub const TOP_THICKNESS_MM: f64 = 30.0;
/// Margin the top has around the machine on each side, in millimetres.
pub const TOP_MARGIN_MM: f64 = 50.0;
/// Lowest and highest top height the stand can have, in millimetres.
pub const HEIGHT_RANGE_MM: (f64, f64) = (300.0, 1200.0);

/// Second moment of area of the generic hollow square profile, in m^4.
fn second_moment(side_mm: u32) -> f64 {
    let s = f64::from(side_mm) / 1000.0;
    let wall = (f64::from(side_mm) / 10.0).max(1.5) / 1000.0;
    let inner = s - 2.0 * wall;
    (s.powi(4) - inner.powi(4)) / 12.0
}

/// Whether a profile of this side carries the machine at this size and top height.
fn carries(side_mm: u32, mass_kg: f64, span_mm: f64, leg_mm: f64) -> bool {
    let weight = mass_kg * GRAVITY;
    let i = second_moment(side_mm);
    let span = span_mm / 1000.0;
    let sag = (weight / 2.0) * span.powi(3) / (48.0 * YOUNG_PA * i);
    let leg = leg_mm.max(1.0) / 1000.0;
    let buckling = std::f64::consts::PI.powi(2) * YOUNG_PA * i / (leg * leg);
    sag <= span / SPAN_STIFFNESS && buckling >= SAFETY_ON_LEGS * weight / 4.0
}

/// The smallest profile side (20 to 100 mm, steps of 10) for a machine, or 100 and a flag when none is enough.
#[must_use]
pub fn profile_side_mm(mass_g: u32, span_mm: f64, leg_mm: f64) -> (u32, bool) {
    let mass_kg = f64::from(mass_g) / 1000.0;
    (2..=10)
        .map(|n| n * 10)
        .find(|side| carries(*side, mass_kg, span_mm, leg_mm))
        .map_or((100, true), |side| (side, false))
}

/// Rounds up to the next 10 mm.
fn up10(value: f64) -> f64 {
    (value / 10.0).ceil() * 10.0
}

/// Designs the stand for a machine: the top is the footprint plus a margin, rounded to 10 mm, and the top surface
/// is `bench_height - work_surface` so the machine's work surface meets the bench tops (clamped, with a note).
#[must_use]
pub fn stand_for(
    mass_g: u32,
    footprint_mm: [f64; 2],
    work_surface_mm: f64,
    bench_height_mm: f64,
) -> StandSpec {
    let top_w = up10(footprint_mm[0] + 2.0 * TOP_MARGIN_MM);
    let top_d = up10(footprint_mm[1] + 2.0 * TOP_MARGIN_MM);
    let ideal = bench_height_mm - work_surface_mm;
    let height = ideal.clamp(HEIGHT_RANGE_MM.0, HEIGHT_RANGE_MM.1).round();
    let mut notes = Vec::new();
    if (height - ideal).abs() > 0.5 {
        notes.push(format!("The exact height of {ideal:.0} mm is out of range, so the table is {height:.0} mm and the work surface sits {:.0} mm {} the benches.", (ideal - height).abs(), if height < ideal { "above" } else { "below" }));
    }
    let (profile_mm, too_heavy) = profile_side_mm(mass_g, top_w, height);
    if too_heavy {
        notes.push("This machine is heavier than the strongest generic profile is meant for; the table is drawn with the largest one.".to_owned());
    }
    StandSpec {
        profile_mm,
        top_mm: [top_w, top_d, TOP_THICKNESS_MM],
        top_height_mm: height,
        height_mode: HeightMode::Auto,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
    }
}

/// A table the player sized by hand: the height must be in range, the profile one of the 20 to 100 mm sizes. A profile weaker than the
/// calculated one is allowed (it is the player's table) and carries a warning in `note`.
///
/// # Errors
/// A sentence when the height or the profile is not an allowed value.
pub fn manual_stand(
    previous: &StandSpec,
    mass_g: u32,
    profile_mm: Option<u32>,
    top_height_mm: f64,
) -> Result<StandSpec, String> {
    if !top_height_mm.is_finite() || top_height_mm < HEIGHT_RANGE_MM.0 || top_height_mm > HEIGHT_RANGE_MM.1 {
        return Err(format!(
            "A table is between {:.0} and {:.0} mm high.",
            HEIGHT_RANGE_MM.0, HEIGHT_RANGE_MM.1
        ));
    }
    let profile = profile_mm.unwrap_or(previous.profile_mm);
    if !(20..=100).contains(&profile) || !profile.is_multiple_of(10) {
        return Err("The profile side is 20 to 100 mm in steps of 10.".to_owned());
    }
    let (needed, too_heavy) = profile_side_mm(mass_g, previous.top_mm[0], top_height_mm);
    let note = if too_heavy || profile < needed {
        Some(format!("A {profile} mm profile is lighter than the {needed} mm this machine needs here; the table may sag or buckle."))
    } else {
        None
    };
    Ok(StandSpec {
        profile_mm: profile,
        top_height_mm,
        height_mode: HeightMode::Manual,
        note,
        ..previous.clone()
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::float_cmp)] // Table values are exact.

    use super::*;

    #[test]
    fn heavier_machines_get_equal_or_larger_profiles() {
        let mut last = 0;
        for kg in [5_u32, 20, 60, 150, 400, 1000, 3000] {
            let (side, _) = profile_side_mm(kg * 1000, 1000.0, 800.0);
            assert!(side >= last, "{kg} kg gave {side} after {last}");
            assert!(side % 10 == 0 && (20..=100).contains(&side));
            last = side;
        }
    }

    #[test]
    fn longer_spans_never_need_smaller_profiles() {
        let short = profile_side_mm(100_000, 600.0, 800.0).0;
        let long = profile_side_mm(100_000, 1600.0, 800.0).0;
        assert!(long >= short);
    }

    #[test]
    fn a_manual_table_is_checked_and_warned() {
        let auto = stand_for(80_000, [900.0, 700.0], 250.0, 900.0);
        assert!(manual_stand(&auto, 80_000, None, 100.0).is_err());
        assert!(manual_stand(&auto, 80_000, Some(35), 600.0).is_err());
        let weak = manual_stand(&auto, 400_000, Some(20), 900.0).expect("allowed with a warning");
        assert!(weak.note.is_some() && weak.height_mode == HeightMode::Manual);
        let fine = manual_stand(&auto, 5_000, Some(100), 500.0).expect("fine");
        assert!(fine.note.is_none());
    }

    #[test]
    fn the_work_surface_meets_the_bench_height() {
        let stand = stand_for(80_000, [900.0, 700.0], 250.0, 900.0);
        assert!((stand.top_height_mm - 650.0).abs() < 1.0);
        assert!(stand.note.is_none());
        assert_eq!(stand.top_mm[0] % 10.0, 0.0);
        assert!(stand.top_mm[0] >= 900.0 + 2.0 * TOP_MARGIN_MM);
    }

    #[test]
    fn an_impossible_height_is_clamped_with_a_message() {
        let stand = stand_for(80_000, [900.0, 700.0], 850.0, 900.0);
        assert_eq!(stand.top_height_mm, HEIGHT_RANGE_MM.0);
        assert!(stand.note.as_deref().is_some_and(|n| n.contains("out of range")));
    }

    #[test]
    fn an_absurdly_heavy_machine_gets_the_largest_profile_and_a_note() {
        let stand = stand_for(200_000_000, [900.0, 700.0], 250.0, 900.0);
        assert_eq!(stand.profile_mm, 100);
        assert!(stand.note.is_some());
    }
}
