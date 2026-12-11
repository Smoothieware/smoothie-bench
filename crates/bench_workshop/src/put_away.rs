//! Putting one item away, to the home position pinned for it or to free storage on its bench (plan 21 part 4).
use crate::catalogue;
use crate::model::{Item, ItemId, Location, SlotId, Workshop};
use crate::refusal::{Refusal, RefusalCode};
use crate::rules::{check_placement, find_free_drawer, find_free_place, find_free_wall};

fn refuse(item_id: &ItemId, message: &str) -> Refusal {
    Refusal::new(RefusalCode::InvalidCommand, message).with_items([item_id.clone()])
}

fn loose<'a>(shop: &'a Workshop, item_id: &ItemId) -> Result<&'a Item, Refusal> {
    let item = shop.items.get(item_id).ok_or_else(|| refuse(item_id, "That item no longer exists."))?;
    match item.location {
        Location::Surface { .. } | Location::Wall { .. } | Location::Drawer { .. } => Ok(item),
        _ => Err(refuse(item_id, "Only something on a bench, wall or drawer can do that.")),
    }
}

/// Remembers where an item lies now as its home, or forgets it.
///
/// # Errors
/// When the item is not on a bench, wall or in a drawer.
pub fn pin_home(shop: &mut Workshop, item_id: &ItemId, is_pinned: bool) -> Result<(), Refusal> {
    let home = is_pinned.then(|| loose(shop, item_id).map(|item| item.location.clone())).transpose()?;
    let item = shop.items.get_mut(item_id).ok_or_else(|| refuse(item_id, "That item no longer exists."))?;
    item.state.home = home;
    Ok(())
}

/// The slot an item is on; storage is looked for there.
fn slot_of(location: &Location) -> Option<&SlotId> {
    match location {
        Location::Surface { slot, .. } | Location::Wall { slot, .. } | Location::Drawer { slot, .. } => {
            Some(slot)
        }
        _ => None,
    }
}

/// Where "Put away" takes an item: its pinned home when free, otherwise free wall or drawer space of its
/// bench. `None` means it is already at home.
///
/// # Errors
/// When the item cannot be put away or nothing is free.
pub fn put_away_target(shop: &Workshop, item_id: &ItemId) -> Result<Option<Location>, Refusal> {
    let item = loose(shop, item_id)?;
    if item.state.home.as_ref() == Some(&item.location) {
        return Ok(None);
    }
    let home = item.state.home.clone().filter(|home| check_placement(shop, item, home).is_ok());
    let storage = || {
        let slot = slot_of(&item.location)?;
        let allowed = catalogue::entry(&item.catalogue_id)?.allowed;
        let is_on_top = matches!(item.location, Location::Surface { .. });
        let wall = (is_on_top && allowed.wall).then(|| find_free_wall(shop, item, slot)).flatten();
        wall.or_else(|| (is_on_top && allowed.drawer).then(|| find_free_drawer(shop, item, slot)).flatten())
    };
    home.or_else(storage)
        .map(Some)
        .ok_or_else(|| refuse(item_id, "There is no free home, wall or drawer place for it."))
}

/// Where an item goes when carried one area up (drawer, bench top, wall) or down.
///
/// # Errors
/// When there is no further area, the item may not go there, or nothing is free.
pub fn shift_target(shop: &Workshop, item_id: &ItemId, is_up: bool) -> Result<Location, Refusal> {
    let item = loose(shop, item_id)?;
    let slot = slot_of(&item.location).ok_or_else(|| refuse(item_id, "That item is not on a bench."))?;
    let allowed = catalogue::entry(&item.catalogue_id).map(|entry| entry.allowed);
    let allowed = allowed.ok_or_else(|| refuse(item_id, "That item is not in the catalogue."))?;
    let place = match (&item.location, is_up) {
        (Location::Drawer { .. }, true) | (Location::Wall { .. }, false) if allowed.surface => {
            find_free_place(shop, item, slot, None)
        }
        (Location::Surface { .. }, true) if allowed.wall => find_free_wall(shop, item, slot),
        (Location::Surface { .. }, false) if allowed.drawer => find_free_drawer(shop, item, slot),
        _ => return Err(refuse(item_id, "It cannot go that way.")),
    };
    place.ok_or_else(|| refuse(item_id, "There is no free place there."))
}
