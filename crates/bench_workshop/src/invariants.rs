//! Whole-workshop consistency check, used by tests and after loading a file.
use crate::model::{Location, Workshop};
use crate::rules::check_placement;

/// Verifies that every item's key matches its id and every non-trashed item passes the placement rules against the
/// others.
///
/// # Errors
/// A sentence naming the first broken invariant.
pub fn check(shop: &Workshop) -> Result<(), String> {
    check_with(shop, false)
}

pub(crate) fn check_loaded(shop: &Workshop) -> Result<(), String> {
    check_with(shop, true)
}

fn check_with(shop: &Workshop, loading: bool) -> Result<(), String> {
    for (id, item) in &shop.items {
        if id != &item.item_id {
            return Err(format!("key {id} differs from item id {}", item.item_id));
        }
        if matches!(item.location, Location::Trash) {
            continue;
        }
        let result = if loading {
            crate::rules::check_saved(shop, item)
        } else {
            check_placement(shop, item, &item.location)
        };
        result.map_err(|r| format!("{id}: {r}"))?;
    }
    Ok(())
}
