//! Whole-workshop consistency check, used by tests and after loading a file.
use crate::model::{Location, Workshop};
use crate::rules::check_placement;

/// Verifies that every item's key matches its id and every non-trashed item passes the placement rules against the
/// others.
///
/// # Errors
/// A sentence naming the first broken invariant.
pub fn check(shop: &Workshop) -> Result<(), String> {
    for (id, item) in &shop.items {
        if id != &item.item_id {
            return Err(format!("key {id} differs from item id {}", item.item_id));
        }
        if matches!(item.location, Location::Trash) {
            continue;
        }
        check_placement(shop, item, &item.location).map_err(|r| format!("{id}: {r}"))?;
    }
    Ok(())
}
