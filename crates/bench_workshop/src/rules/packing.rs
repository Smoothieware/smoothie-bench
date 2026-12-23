//! Deterministic searches for available workbench storage.
use super::{bench_of, check_placement, overlap, rotated_extent, surface_of};
use crate::catalogue;
use crate::model::{HangerKind, Item, ItemId, Location, SlotId, Workshop, DRAWER_GRID_MM};

/// Snaps a drawer position to the drawer grid.
#[must_use]
pub fn snap_drawer(location: Location) -> Location {
    match location {
        Location::Drawer { slot, drawer, x_mm, y_mm, yaw_deg } => Location::Drawer {
            slot,
            drawer,
            yaw_deg,
            x_mm: (x_mm / DRAWER_GRID_MM).round() * DRAWER_GRID_MM,
            y_mm: (y_mm / DRAWER_GRID_MM).round() * DRAWER_GRID_MM,
        },
        other => other,
    }
}

/// Gap kept between scattered items, in millimetres.
pub const SCATTER_GAP_MM: f64 = 14.0;

/// A small repeatable yaw in -10..10 degrees from an item id, so scattered items do not look ruled.
#[must_use]
pub fn seeded_yaw(item_id: &ItemId) -> f64 {
    let sum = item_id.0.bytes().fold(7_u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
    f64::from(sum % 21) - 10.0
}

/// Finds a free surface position for `item` on `slot`, nearest to `near` (bench millimetres, defaulting to the
/// front centre), keeping `SCATTER_GAP_MM` to its neighbours. The scan order is fixed so scatter is reproducible
/// (plan 20 decision 7: cosmetic placement is seeded and never affects simulation).
#[must_use]
pub fn find_free_surface_near(
    shop: &Workshop,
    item: &Item,
    slot: &SlotId,
    near: Option<(f64, f64)>,
) -> Option<Location> {
    let (w, d, _) = surface_of(shop, slot, item).ok()?;
    let target = near.unwrap_or((w / 2.0, d * 0.35));
    let step = 25.0;
    // Compute each distance once. Keep the same y, then x tie-break for replay.
    let mut cells = Vec::new();
    let mut y = step;
    while y < d {
        let mut x = step;
        while x < w {
            cells.push(((x - target.0).hypot(y - target.1), y, x));
            x += step;
        }
        y += step;
    }
    cells.sort_unstable_by(|a, b| {
        a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)).then_with(|| a.2.total_cmp(&b.2))
    });
    let entry = catalogue::entry(&item.catalogue_id)?;
    for yaw in [seeded_yaw(&item.item_id), 0.0] {
        let (ew, ed) = rotated_extent(entry, yaw);
        for &(_, y, x) in &cells {
            let candidate =
                Location::Surface { slot: slot.clone(), x_mm: x, y_mm: y, yaw_deg: yaw, stacked_on: None };
            if check_placement(shop, item, &candidate).is_err() {
                continue;
            }
            // Keep a gap: the same footprint grown by the gap must not touch another item.
            let me = (x, y, ew / 2.0 + SCATTER_GAP_MM, ed / 2.0 + SCATTER_GAP_MM);
            let crowded =
                shop.items.values().filter(|o| o.item_id != item.item_id).any(|o| match &o.location {
                    Location::Surface { slot: s, x_mm: ox, y_mm: oy, yaw_deg: oyaw, .. } if s == slot => {
                        catalogue::entry(&o.catalogue_id).is_some_and(|oe| {
                            let (ow, od) = rotated_extent(oe, *oyaw);
                            overlap(me, (*ox, *oy, ow / 2.0, od / 2.0))
                        })
                    }
                    _ => false,
                });
            if !crowded {
                return Some(candidate);
            }
        }
    }
    None
}

/// Finds a free surface position anywhere on `slot`, starting at the front centre.
#[must_use]
pub fn find_free_surface(shop: &Workshop, item: &Item, slot: &SlotId) -> Option<Location> {
    find_free_surface_near(shop, item, slot, None)
}

/// Finds a free pegboard place for `item` on `slot`, scanning rows then columns from the top left.
#[must_use]
pub fn find_free_wall(shop: &Workshop, item: &Item, slot: &SlotId) -> Option<Location> {
    let bench = bench_of(shop, slot).ok()?;
    let entry = catalogue::entry(&item.catalogue_id)?;
    let (cw, ch) = entry.wall_cells();
    for row in (0..bench.wall_rows.saturating_sub(ch - 1)).step_by(usize::from(ch)) {
        for column in 0..bench.wall_columns.saturating_sub(cw - 1) {
            let candidate = Location::Wall { slot: slot.clone(), column, row, hanger: HangerKind::default() };
            if check_placement(shop, item, &candidate).is_ok() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Finds a free place in some drawer of `slot`, scanning drawers top to bottom on the drawer grid.
#[must_use]
pub fn find_free_drawer(shop: &Workshop, item: &Item, slot: &SlotId) -> Option<Location> {
    let bench = bench_of(shop, slot).ok()?;
    let entry = catalogue::entry(&item.catalogue_id)?;
    let yaw = match &item.location {
        Location::Drawer { yaw_deg, .. } | Location::Surface { yaw_deg, .. } => *yaw_deg,
        _ => 0.0,
    };
    let (w, d) = rotated_extent(entry, yaw);
    let (hw, hd) = (w / 2.0, d / 2.0);
    for (index, spec) in bench.drawers.iter().enumerate() {
        let mut y = (hd / DRAWER_GRID_MM).ceil() * DRAWER_GRID_MM;
        while y + hd <= f64::from(spec.inner_y_mm) {
            let mut x = (hw / DRAWER_GRID_MM).ceil() * DRAWER_GRID_MM;
            while x + hw <= f64::from(spec.inner_x_mm) {
                let candidate = snap_drawer(Location::Drawer {
                    slot: slot.clone(),
                    drawer: u8::try_from(index).ok()?,
                    x_mm: x,
                    y_mm: y,
                    yaw_deg: yaw,
                });
                if check_placement(shop, item, &candidate).is_ok() {
                    return Some(candidate);
                }
                x += DRAWER_GRID_MM;
            }
            y += DRAWER_GRID_MM;
        }
    }
    None
}

/// Finds a place for a new item on a bench: surface first, then wall, then drawer (only where its entry allows
/// them). The caller decides what to do when there is none.
#[must_use]
pub fn find_free_place(
    shop: &Workshop,
    item: &Item,
    slot: &SlotId,
    near: Option<(f64, f64)>,
) -> Option<Location> {
    let entry = catalogue::entry(&item.catalogue_id)?;
    (entry.allowed.surface)
        .then(|| find_free_surface_near(shop, item, slot, near))
        .flatten()
        .or_else(|| entry.allowed.wall.then(|| find_free_wall(shop, item, slot)).flatten())
        .or_else(|| entry.allowed.drawer.then(|| find_free_drawer(shop, item, slot)).flatten())
}
