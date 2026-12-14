//! Where a piece of stock was nudged to on a machine's work area (plan 20 section 23.1), relative to the corner
//! the machine would give it by itself. It lasts until the stock leaves the machine.
use crate::catalogue::entry;
use crate::model::{ItemId, Location, MachineMount, Workshop};
use crate::refusal::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Farther than any work area the bench models, mm.
const LIMIT_MM: f64 = 10_000.0;

/// A shift in the part frame and a turn about Z.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TablePlacement {
    /// Shift along X, mm.
    pub shift_x_mm: f64,
    /// Shift along Y, mm.
    pub shift_y_mm: f64,
    /// Turn about Z, degrees in `0..360`.
    pub turn_deg: f64,
}

/// Adds a step to the placement of an item lying on a work area.
///
/// # Errors
/// When the item is unknown, not on a work area, or the step is not a usable number.
pub fn nudge(shop: &mut Workshop, item_id: &ItemId, step: TablePlacement) -> Result<(), Refusal> {
    let refuse =
        |message: &str| Refusal::new(RefusalCode::InvalidCommand, message).with_items([item_id.clone()]);
    let item = shop.items.get_mut(item_id).ok_or_else(|| refuse("That item no longer exists."))?;
    if !matches!(item.location, Location::OnMachine { mount: MachineMount::WorkArea { .. }, .. }) {
        return Err(refuse("Only a part on a machine's work area can be adjusted."));
    }
    let old = item.state.table_placement.unwrap_or_default();
    let Location::OnMachine { machine, .. } = &item.location else { return Err(refuse("That item is not on a machine.")) };
    // The shift is from the middle of the bed, which is never wider than the machine itself.
    let host_id = machine.clone();
    let half = shop.items.get(&host_id).and_then(|host| entry(&host.catalogue_id))
        .map_or([LIMIT_MM; 2], |e| [e.size_mm[0] / 2.0, e.size_mm[1] / 2.0]);
    let item = shop.items.get_mut(item_id).ok_or_else(|| refuse("That item no longer exists."))?;
    let new = TablePlacement {
        shift_x_mm: old.shift_x_mm + step.shift_x_mm,
        shift_y_mm: old.shift_y_mm + step.shift_y_mm,
        turn_deg: (old.turn_deg + step.turn_deg).rem_euclid(360.0),
    };
    let is_usable = [new.shift_x_mm, new.shift_y_mm].iter().zip(half).all(|(v, limit)| v.is_finite() && v.abs() <= limit)
        && new.turn_deg.is_finite();
    if !is_usable {
        return Err(refuse("That is farther than any work area reaches."));
    }
    item.state.table_placement = Some(new);
    Ok(())
}
