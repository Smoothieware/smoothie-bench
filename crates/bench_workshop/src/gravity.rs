//! Things resting on things: heights of piles, carrying a pile along with its base, and falling when the
//! support leaves.
use crate::catalogue;
use crate::model::SlotId;
use crate::model::{Item, ItemId, Location, Workshop};
use crate::refusal::{Refusal, RefusalCode};
use crate::rules::{check_placement, overlap, rotated_extent};

/// A footprint on a bench top, as `rules::overlap` takes it.
pub(crate) type Rect = (f64, f64, f64, f64);

/// Deepest pile that is followed; a guard against a cycle in a damaged file.
const MAX_PILE: usize = 32;

/// Height of an item in millimetres (zero for one the catalogue does not know).
pub(crate) fn height_of(item: &Item) -> f64 {
    catalogue::entry(&item.catalogue_id).map_or(0.0, |entry| entry.size_mm[2])
}

fn support_of(item: &Item) -> Option<&ItemId> {
    match &item.location {
        Location::Surface { stacked_on, .. } => stacked_on.as_ref(),
        _ => None,
    }
}

/// How far above the bench top the underside of an item is, millimetres.
#[must_use]
pub fn base_mm(shop: &Workshop, item_id: &ItemId) -> f64 {
    let mut base = 0.0;
    let mut at = shop.items.get(item_id);
    for _ in 0..MAX_PILE {
        let Some(below) = at.and_then(support_of).and_then(|id| shop.items.get(id)) else { break };
        base += height_of(below);
        at = Some(below);
    }
    base
}

/// Whether `item_id` rests on `below`, directly or through other things.
pub(crate) fn is_above(shop: &Workshop, item_id: &ItemId, below: &ItemId) -> bool {
    let mut at = shop.items.get(item_id);
    for _ in 0..MAX_PILE {
        let Some(next) = at.and_then(support_of) else { return false };
        if next == below {
            return true;
        }
        at = shop.items.get(next);
    }
    false
}

/// Everything resting on an item, the lowest first.
pub(crate) fn riders(shop: &Workshop, item_id: &ItemId) -> Vec<ItemId> {
    let mut found: Vec<(f64, ItemId)> = shop
        .items
        .keys()
        .filter(|id| is_above(shop, id, item_id))
        .map(|id| (base_mm(shop, id), id.clone()))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1 .0.cmp(&b.1 .0)));
    found.into_iter().map(|(_, id)| id).collect()
}

/// Footprint on a bench top as (x, y, half width, half depth), with the slot.
pub(crate) fn footprint(item: &Item) -> Option<(&SlotId, Rect)> {
    let Location::Surface { slot, x_mm, y_mm, yaw_deg, .. } = &item.location else { return None };
    let entry = catalogue::entry(&item.catalogue_id)?;
    let (w, d) = rotated_extent(entry, *yaw_deg);
    Some((slot, (*x_mm, *y_mm, w / 2.0, d / 2.0)))
}

/// Whether two footprints on the same bench cover common ground.
fn is_over(a: &Item, b: &Item) -> bool {
    match (footprint(a), footprint(b)) {
        (Some((slot_a, box_a)), Some((slot_b, box_b))) => slot_a == slot_b && overlap(box_a, box_b),
        _ => false,
    }
}

/// Whether the vertical extents of two things cross.
pub(crate) fn heights_cross(a_base: f64, a_height: f64, b_base: f64, b_height: f64) -> bool {
    a_base < b_base + b_height - 1e-6 && b_base < a_base + a_height - 1e-6
}

/// Where the riders of a moved base go: with it on a bench top, keeping their places relative to it.
/// A base that leaves the bench tops leaves its riders behind, and [`settle`] lets them fall.
///
/// # Errors
/// When a rider would hang over an edge or run into something at the new place.
pub(crate) fn carry(
    shop: &mut Workshop,
    base_id: &ItemId,
    from: &Location,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    let carried = transform_riders(shop, base_id, from, changed);
    for id in &carried {
        let Some(item) = shop.items.get(id) else { continue };
        check_placement(shop, item, &item.location).map_err(|_| {
            Refusal::new(
                RefusalCode::NoRoom,
                format!("There is no room there for what lies on it: {}.", item.name),
            )
            .with_items([id.clone()])
        })?;
    }
    Ok(())
}

/// Defer occupancy checks until every root of a formation has moved.
pub(crate) fn transform_riders(
    shop: &mut Workshop,
    base_id: &ItemId,
    from: &Location,
    changed: &mut Vec<ItemId>,
) -> Vec<ItemId> {
    let Location::Surface { x_mm: from_x, y_mm: from_y, yaw_deg: from_yaw, .. } = from else { return Vec::new() };
    let Some(Location::Surface { slot, x_mm, y_mm, yaw_deg, .. }) =
        shop.items.get(base_id).map(|item| item.location.clone())
    else {
        return Vec::new();
    };
    let turn = yaw_deg - from_yaw;
    // Yaw runs clockwise seen from above, with y towards the back of the bench.
    let (sin, cos) = crate::rules::yaw_axes(turn);
    let carried = riders(shop, base_id);
    for id in &carried {
        let Some(item) = shop.items.get_mut(id) else { continue };
        if let Location::Surface { slot: s, x_mm: x, y_mm: y, yaw_deg: yaw, .. } = &mut item.location {
            let (dx, dy) = (*x - from_x, *y - from_y);
            s.clone_from(&slot);
            *x = x_mm + dx * cos + dy * sin;
            *y = y_mm + dy * cos - dx * sin;
            *yaw = (*yaw + turn + 180.0).rem_euclid(360.0) - 180.0;
            changed.push(id.clone());
        }
    }
    carried
}

/// The thing an item would come to rest on: the highest one under its footprint that is not resting on it.
fn highest_under(shop: &Workshop, item_id: &ItemId) -> Option<ItemId> {
    let item = shop.items.get(item_id)?;
    shop.items
        .values()
        .filter(|o| &o.item_id != item_id && is_over(item, o) && !is_above(shop, &o.item_id, item_id))
        .map(|o| (base_mm(shop, &o.item_id) + height_of(o), o.item_id.clone()))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

/// Whether a stacked item still rests on its support and runs into nothing.
fn is_at_rest(shop: &Workshop, item: &Item, below: &ItemId) -> bool {
    let supported = shop
        .items
        .get(below)
        .is_some_and(|support| is_over(item, support) && !is_above(shop, below, &item.item_id));
    let base = base_mm(shop, &item.item_id);
    supported
        && !shop.items.values().any(|o| {
            let other = base_mm(shop, &o.item_id);
            o.item_id != item.item_id
                && other <= base
                && is_over(item, o)
                && heights_cross(base, height_of(item), other, height_of(o))
        })
}

/// Lets everything whose support moved away fall onto what is under it now.
pub(crate) fn settle(shop: &mut Workshop, changed: &mut Vec<ItemId>) {
    // Each pass settles at least the lowest unsettled item, so a pile settles within its own depth.
    for _ in 0..MAX_PILE {
        let loose = shop
            .items
            .values()
            .filter(|item| support_of(item).is_some_and(|below| !is_at_rest(shop, item, below)))
            .map(|item| (base_mm(shop, &item.item_id), item.item_id.clone()))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, id)) = loose else { return };
        let below = highest_under(shop, &id);
        if let Some(Item { location: Location::Surface { stacked_on, .. }, .. }) = shop.items.get_mut(&id) {
            *stacked_on = below;
        }
        changed.push(id);
    }
}
