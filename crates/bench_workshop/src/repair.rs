//! Repairs a saved workshop whose catalogue sizes changed since it was saved (a machine model became a few
//! millimetres bigger and now overhangs its bench), so that loading it never fails for that reason.
//!
//! Nothing is thrown away: an item is first nudged back inside its bench top, then moved to a free place on a
//! bench, and only when there is none left put in the trash, from where the player can restore it.
use crate::catalogue;
use crate::model::{Item, ItemId, Location, SlotId, SlotKind, Workshop};
use crate::rules::{check_placement, find_free_place, rotated_extent};

/// Brings every misplaced item of `shop` back to a valid place; returns one sentence per item that moved.
pub fn fit_to_catalogue(shop: &mut Workshop) -> Vec<String> {
    let mut moved = Vec::new();
    // Heaviest first, as when unpacking, so that big machines keep the good places; riders come after their supports.
    let mut ids: Vec<ItemId> = shop.items.keys().cloned().collect();
    ids.sort_by_key(|id| {
        std::cmp::Reverse(catalogue::entry(&shop.items[id].catalogue_id).map_or(0, |e| e.mass_g))
    });
    for id in ids {
        let item = shop.items[&id].clone();
        if matches!(item.location, Location::Trash) || check_placement(shop, &item, &item.location).is_ok() {
            continue;
        }
        let name = item.name.clone();
        let place = nudged(shop, &item).or_else(|| elsewhere(shop, &item)).unwrap_or(Location::Trash);
        let (dx, dy) = shift(&item.location, &place);
        if let Some(entry) = shop.items.get_mut(&id) {
            entry.location = place.clone();
        }
        // What lies on a moved thing in a pile travels with it.
        if !matches!(place, Location::Trash) {
            carry_riders(shop, &id, dx, dy);
        }
        moved.push(format!("{name} ({id}) was moved to fit its bench"));
    }
    moved
}

/// The same place pulled inside the top (a machine table grows to its machine instead).
fn nudged(shop: &mut Workshop, item: &Item) -> Option<Location> {
    let Location::Surface { slot, x_mm, y_mm, yaw_deg, stacked_on } = &item.location else { return None };
    let entry = catalogue::entry(&item.catalogue_id)?;
    let (w, d) = rotated_extent(entry, *yaw_deg);
    let (width, depth) = match &mut shop.slots.iter_mut().find(|s| &s.slot_id == slot)?.kind {
        SlotKind::Workbench(spec) => (f64::from(spec.width_mm), f64::from(spec.depth_mm)),
        SlotKind::MachineStand { stand, .. } => {
            stand.top_mm = [stand.top_mm[0].max(w.ceil()), stand.top_mm[1].max(d.ceil()), stand.top_mm[2]];
            (stand.top_mm[0], stand.top_mm[1])
        }
    };
    if w > width || d > depth {
        return None;
    }
    let place = Location::Surface {
        slot: slot.clone(),
        x_mm: x_mm.clamp(w / 2.0, width - w / 2.0),
        y_mm: y_mm.clamp(d / 2.0, depth - d / 2.0),
        yaw_deg: *yaw_deg,
        stacked_on: stacked_on.clone(),
    };
    check_placement(shop, item, &place).is_ok().then_some(place)
}

/// A free place on the same bench first, then on any other bench.
fn elsewhere(shop: &Workshop, item: &Item) -> Option<Location> {
    let own: Option<SlotId> = match &item.location {
        Location::Surface { slot, .. } | Location::Wall { slot, .. } | Location::Drawer { slot, .. } => {
            Some(slot.clone())
        }
        _ => None,
    };
    let benches = own.into_iter().chain(
        shop.slots.iter().filter(|s| matches!(s.kind, SlotKind::Workbench(_))).map(|s| s.slot_id.clone()),
    );
    let mut lifted = item.clone();
    // Looking for a place, the item must not count as lying on anything.
    if let Location::Surface { stacked_on, .. } = &mut lifted.location {
        *stacked_on = None;
    }
    benches.into_iter().find_map(|bench| find_free_place(shop, &lifted, &bench, None))
}

fn shift(from: &Location, to: &Location) -> (f64, f64) {
    match (from, to) {
        (
            Location::Surface { slot: a, x_mm: ax, y_mm: ay, .. },
            Location::Surface { slot: b, x_mm: bx, y_mm: by, .. },
        ) if a == b => (bx - ax, by - ay),
        _ => (0.0, 0.0),
    }
}

fn carry_riders(shop: &mut Workshop, support: &ItemId, dx: f64, dy: f64) {
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    for item in shop.items.values_mut() {
        if let Location::Surface { x_mm, y_mm, stacked_on: Some(on), .. } = &mut item.location {
            if *on == *support {
                *x_mm += dx;
                *y_mm += dy;
            }
        }
    }
}
