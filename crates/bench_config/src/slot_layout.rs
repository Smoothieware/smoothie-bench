//! Proposed tool changer slot positions inside the machine envelope (spec 06 section 6.12).
use crate::definition::{MachineDefinition, ToolChangerKind};
use crate::machine_api::{SlotLayout, SlotProposal};

/// Largest slot count.
pub const MAX_SLOTS: u32 = 64;
/// Distance kept from the envelope sides, mm.
const MARGIN_MM: f64 = 20.0;
/// Slot centres closer than this get a warning, mm.
const CLEAR_PITCH_MM: f64 = 40.0;
/// Radius of a turret's slot circle, mm, before it is reduced to fit the envelope.
const TURRET_RADIUS_MM: f64 = 60.0;

/// Why no layout exists.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LayoutError {
    /// The count is outside 1 to [`MAX_SLOTS`].
    #[error("slot_count must be 1 to 64")]
    Count,
    /// A linear axis is missing.
    #[error("the machine has no {0} axis")]
    Axis(char),
}

fn range(definition: &MachineDefinition, letter: char) -> Result<(f64, f64), LayoutError> {
    definition
        .axes
        .iter()
        .find(|a| a.axis_id.0.eq_ignore_ascii_case(&letter))
        .map(|a| (a.min, a.max))
        .ok_or(LayoutError::Axis(letter))
}

/// A rack: one row along X at the back. A drawer: one row along Y at the left side. A carousel: a circle about
/// the middle of the table. A turret: a smaller circle about the same point. A manual change has no slots.
///
/// # Errors
/// [`LayoutError`].
pub fn suggest_slot_layout(
    definition: &MachineDefinition,
    kind: ToolChangerKind,
    count: u32,
) -> Result<SlotLayout, LayoutError> {
    if !(1..=MAX_SLOTS).contains(&count) {
        return Err(LayoutError::Count);
    }
    if kind == ToolChangerKind::ManualPause {
        return Ok(SlotLayout {
            slots: Vec::new(),
            warnings: vec!["a manual tool change has no slots".into()],
        });
    }
    let (x, y, z) = (range(definition, 'x')?, range(definition, 'y')?, range(definition, 'z')?);
    // The margin shrinks on tiny machines so every position stays inside the envelope.
    let inset = |(min, max): (f64, f64)| MARGIN_MM.min((max - min) / 4.0);
    let height = z.0 + inset(z);
    let mut slots = Vec::new();
    let pitch = if kind == ToolChangerKind::Drawer {
        let (from, to) = (y.0 + inset(y), y.1 - inset(y));
        let pitch = if count > 1 { (to - from) / f64::from(count - 1) } else { to - from };
        for index in 0..count {
            let along = if count > 1 { from + pitch * f64::from(index) } else { f64::midpoint(from, to) };
            slots.push(SlotProposal {
                position_mm: [x.0 + inset(x), along, height],
                orientation_deg: [0.0, 0.0, 90.0],
            });
        }
        pitch
    } else if kind == ToolChangerKind::RackLinear {
        let (from, to) = (x.0 + inset(x), x.1 - inset(x));
        let pitch = if count > 1 { (to - from) / f64::from(count - 1) } else { to - from };
        for index in 0..count {
            let along = if count > 1 { from + pitch * f64::from(index) } else { f64::midpoint(from, to) };
            slots.push(SlotProposal {
                position_mm: [along, y.1 - inset(y), height],
                orientation_deg: [0.0; 3],
            });
        }
        pitch
    } else {
        let mut radius = ((x.1 - x.0).min(y.1 - y.0) / 2.0 - MARGIN_MM).max(0.0);
        if kind == ToolChangerKind::Turret {
            radius = radius.min(TURRET_RADIUS_MM);
        }
        let centre = [f64::midpoint(x.0, x.1), f64::midpoint(y.0, y.1)];
        let step = 360.0 / f64::from(count);
        for index in 0..count {
            let angle = step * f64::from(index);
            let (sine, cosine) = angle.to_radians().sin_cos();
            slots.push(SlotProposal {
                position_mm: [centre[0] + radius * cosine, centre[1] + radius * sine, height],
                orientation_deg: [0.0, 0.0, angle],
            });
        }
        if count > 1 {
            2.0 * radius * (step / 2.0).to_radians().sin()
        } else {
            CLEAR_PITCH_MM
        }
    };
    let mut warnings = vec!["check every position against the real changer".to_owned()];
    if pitch < CLEAR_PITCH_MM {
        warnings.push(format!("slots are {pitch:.1} mm apart; large tool holders may touch"));
    }
    Ok(SlotLayout { slots, warnings })
}
