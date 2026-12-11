//! Tidying one drawer: every item in it is packed again, row by row on the drawer grid (plan 21 part 2).
use crate::catalogue;
use crate::model::{ItemId, Location, SlotId, Workshop, DRAWER_GRID_MM};
use crate::refusal::{Refusal, RefusalCode};
use crate::rules::bench_of;

/// The footprint of a placed item after its turn: quarter turns swap width and depth.
fn footprint(size_mm: [f64; 3], yaw_deg: f64) -> (f64, f64) {
    let quarter = (yaw_deg / 90.0).round().rem_euclid(2.0) > 0.5;
    if quarter {
        (size_mm[1], size_mm[0])
    } else {
        (size_mm[0], size_mm[1])
    }
}

fn snap_up(value: f64) -> f64 {
    (value / DRAWER_GRID_MM).ceil() * DRAWER_GRID_MM
}

/// Packs boxes (width, depth) into a rectangle in rows, deepest first. Returns the centre of each box in the input
/// order, or `None` when they do not fit.
#[must_use]
pub fn pack(boxes: &[(f64, f64)], inner_x: f64, inner_y: f64) -> Option<Vec<(f64, f64)>> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|a, b| boxes[*b].1.total_cmp(&boxes[*a].1).then(boxes[*b].0.total_cmp(&boxes[*a].0)));
    let mut centres = vec![(0.0, 0.0); boxes.len()];
    let (mut x, mut y, mut row_depth) = (0.0_f64, 0.0_f64, 0.0_f64);
    for index in order {
        let (w, d) = boxes[index];
        if w > inner_x || d > inner_y {
            return None;
        }
        if x + w > inner_x {
            x = 0.0;
            y += snap_up(row_depth);
            row_depth = 0.0;
        }
        if y + d > inner_y {
            return None;
        }
        // The centre is snapped to the grid like any drawer position; the edge is checked after snapping.
        let (cx, cy) = (x + w / 2.0, y + d / 2.0);
        centres[index] = (cx, cy);
        x += snap_up(w);
        row_depth = row_depth.max(d);
    }
    Some(centres)
}

/// Packs the contents of one drawer again.
///
/// # Errors
/// When the drawer does not exist, is empty, or its contents do not fit packed.
pub fn arrange_drawer(shop: &mut Workshop, slot: &SlotId, drawer: u8) -> Result<Vec<ItemId>, Refusal> {
    let spec = bench_of(shop, slot)?
        .drawers
        .get(usize::from(drawer))
        .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "That drawer does not exist."))?
        .clone();
    let mut inside: Vec<(ItemId, f64, (f64, f64))> = Vec::new();
    for item in shop.items.values() {
        if let Location::Drawer { slot: s, drawer: d, yaw_deg, .. } = &item.location {
            if s == slot && *d == drawer {
                let entry = catalogue::entry(&item.catalogue_id)
                    .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "An item has no catalogue entry."))?;
                inside.push((item.item_id.clone(), *yaw_deg, footprint(entry.size_mm, *yaw_deg)));
            }
        }
    }
    if inside.is_empty() {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "That drawer is empty."));
    }
    inside.sort_by(|a, b| a.0.cmp(&b.0));
    let boxes: Vec<(f64, f64)> = inside.iter().map(|entry| entry.2).collect();
    let centres = pack(&boxes, f64::from(spec.inner_x_mm), f64::from(spec.inner_y_mm))
        .ok_or_else(|| Refusal::new(RefusalCode::NoRoom, "These cannot be packed any tighter."))?;
    let mut moved = Vec::new();
    for ((item_id, yaw_deg, _), (x_mm, y_mm)) in inside.into_iter().zip(centres) {
        if let Some(item) = shop.items.get_mut(&item_id) {
            item.location = Location::Drawer { slot: slot.clone(), drawer, x_mm, y_mm, yaw_deg };
            moved.push(item_id);
        }
    }
    Ok(moved)
}
