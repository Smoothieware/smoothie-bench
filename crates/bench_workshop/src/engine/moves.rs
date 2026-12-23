//! Moving an item: the one place that applies the guards and side effects, whoever chose the destination.
use super::{
    catalogue, check_placement, is_powered, item_mut, snap_drawer, unknown_item, ItemId, Location, Refusal,
    RefusalCode, Workshop,
};

pub(super) fn move_item(
    shop: &mut Workshop,
    item_id: &ItemId,
    to: &Location,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    let item = shop.items.get(item_id).ok_or_else(|| unknown_item(item_id))?;
    if matches!(item.location, Location::Trash) || matches!(to, Location::Trash) {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "Use delete and restore for the trash.")
            .with_items([item_id.clone()]));
    }
    if is_powered(item) {
        return Err(Refusal::new(RefusalCode::MachinePowered, "Switch it off before moving it.")
            .with_items([item_id.clone()]));
    }
    let target = snap_drawer(to.clone());
    check_placement(shop, item, &target)?;
    let from = item.location.clone();
    let autoglue = shop.settings.autoglue;
    let is_stock = catalogue::entry(&item_mut(shop, item_id)?.catalogue_id)
        .is_some_and(|e| e.kind == catalogue::EntryKind::Stock);
    let lands_on_table = autoglue
        && !item_mut(shop, item_id)?.catalogue_id.starts_with("lathe_bar_")
        && is_stock
        && matches!(target, Location::OnMachine { mount: crate::model::MachineMount::WorkArea { .. }, .. });
    // Gluing as it lands uses glue like gluing by hand; an empty tube leaves the part resting. A part that
    // was already on a machine keeps its glue.
    let is_new = !matches!(item_mut(shop, item_id)?.location, Location::OnMachine { .. });
    let is_glued =
        lands_on_table && (!is_new || use_adhesive(shop, crate::model::Hold::Glued, changed).is_ok());
    let came_from = match &item_mut(shop, item_id)?.location {
        Location::OnMachine { machine, .. } => Some(machine.clone()),
        _ => None,
    };
    let moved = item_mut(shop, item_id)?;
    // A hold only means something on a machine's work area.
    if !matches!(target, Location::OnMachine { .. }) {
        moved.state.hold = crate::model::Hold::Resting;
    } else if lands_on_table {
        moved.state.hold = if is_glued { crate::model::Hold::Glued } else { crate::model::Hold::Resting };
    }
    // A nudge belongs to the table it was given on.
    moved.state.table_placement = None;
    moved.location = target;
    // Whatever is moved comes out of its clamp or collet, so it has to be tightened again.
    moved.state.tight = false;
    let goes_to = match &moved.location {
        Location::OnMachine { machine, .. } => Some(machine.clone()),
        _ => None,
    };
    changed.push(item_id.clone());
    crate::gravity::carry(shop, item_id, &from, changed)?;
    for machine in came_from.iter().chain(goes_to.iter()) {
        super::fitting::refresh_fitting_warning(shop, machine, changed);
    }
    Ok(())
}

/// Moves an item to its pinned home or into storage; one already at home stays.
pub(super) fn put_away(
    shop: &mut Workshop,
    item_id: &ItemId,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    match crate::put_away::put_away_target(shop, item_id)? {
        Some(to) => move_item(shop, item_id, &to, changed),
        None => Ok(()),
    }
}

/// Glue and tape are used up (plan 24.6): each new application takes one from an owned tube or roll. A
/// workshop that owns none holds parts as before. The application counts are synthetic.
pub(super) fn use_adhesive(
    shop: &mut Workshop,
    hold: crate::model::Hold,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    let (tag, uses) = match hold {
        crate::model::Hold::Glued => ("glue", 20.0),
        crate::model::Hold::Taped => ("tape", 50.0),
        _ => return Ok(()),
    };
    use_one(shop, tag, uses, changed)
}

/// Releasing a glued part uses release solvent from an owned bottle (plan 24.6). A workshop that owns none
/// releases it by force, and an empty bottle never keeps a part stuck.
pub(super) fn use_solvent(
    shop: &mut Workshop,
    item_id: &ItemId,
    hold: crate::model::Hold,
    changed: &mut Vec<ItemId>,
) {
    let was_glued = shop.items.get(item_id).is_some_and(|i| i.state.hold == crate::model::Hold::Glued);
    if !was_glued || hold == crate::model::Hold::Glued {
        return;
    }
    // An empty bottle is the only refusal, and releasing goes ahead without it.
    use_one(shop, "solvent_release_solvent", 30.0, changed).ok();
}

/// Fills a coolant tank (to 100 %) from one measure of an owned coolant concentrate; a bottle holds a
/// synthetic five fills.
pub(super) fn fill_coolant(
    shop: &mut Workshop,
    item_id: &ItemId,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    const BOTTLE: &str = "fluids_coolant_concentrate";
    let refuse = |why: &str| Refusal::new(RefusalCode::InvalidCommand, why.to_string());
    if item_mut(shop, item_id)?.catalogue_id != "coolant_gear_flood_coolant_tank_and_pump" {
        return Err(refuse("Only a coolant tank can be filled."));
    }
    let owns = shop
        .items
        .values()
        .any(|i| i.catalogue_id == BOTTLE && !matches!(i.location, Location::Trash) && !i.state.sealed);
    if !owns {
        return Err(refuse("No coolant concentrate in the workshop. Order a bottle."));
    }
    use_one(shop, BOTTLE, 5.0, changed)?;
    item_mut(shop, item_id)?.state.remaining = Some(100.0);
    changed.push(item_id.clone());
    Ok(())
}

/// Takes one application of a consumable carrying `tag`, when the workshop owns any.
fn use_one(shop: &mut Workshop, tag: &str, uses: f64, changed: &mut Vec<ItemId>) -> Result<(), Refusal> {
    let owned: Vec<(ItemId, f64)> = shop
        .items
        .values()
        .filter(|i| !matches!(i.location, Location::Trash) && !i.state.sealed)
        .filter(|i| {
            catalogue::entry(&i.catalogue_id).is_some_and(|e| {
                e.kind == catalogue::EntryKind::Consumable && (e.id == tag || e.tags.iter().any(|t| t == tag))
            })
        })
        .map(|i| (i.item_id.clone(), i.state.remaining.unwrap_or(uses)))
        .collect();
    if owned.is_empty() {
        return Ok(());
    }
    let Some((id, left)) = owned.into_iter().find(|(_, left)| *left >= 1.0) else {
        return Err(Refusal::new(RefusalCode::InvalidCommand, format!("The {tag} is used up. Order more.")));
    };
    item_mut(shop, &id)?.state.remaining = Some(left - 1.0);
    changed.push(id);
    Ok(())
}

/// Only called on the engine's disposable batch copy. Vacated footprints cannot obstruct a later root.
pub(super) fn formation(
    shop: &mut Workshop,
    roots: &[(ItemId, Location, Location)],
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    let invalid = || Refusal::new(RefusalCode::InvalidCommand, "Select independent items on one bench.");
    let Some((_, Location::Surface { slot: source, .. }, Location::Surface { slot: target, .. })) =
        roots.first()
    else {
        return Err(invalid());
    };
    let mut ids = std::collections::BTreeSet::new();
    for (id, from, to) in roots {
        let item = shop.items.get(id).ok_or_else(|| unknown_item(id))?;
        let Location::Surface { slot, x_mm, y_mm, yaw_deg, stacked_on } = to else {
            return Err(invalid());
        };
        if !ids.insert(id)
            || slot != target
            || !matches!(from, Location::Surface { slot: s, .. } if s == source)
            || ![x_mm, y_mm, yaw_deg].iter().all(|n| n.is_finite())
            || roots.iter().any(|(base, _, _)| {
                crate::gravity::is_above(shop, id, base)
                    || stacked_on.as_ref().is_some_and(|s| s == base || crate::gravity::is_above(shop, s, base))
            })
        {
            return Err(invalid());
        }
        if &item.location != from {
            return Err(Refusal::new(RefusalCode::RevisionConflict, "Placement changed."));
        }
        if is_powered(item) {
            return Err(Refusal::new(RefusalCode::MachinePowered, format!("Switch {} off first.", item.name)));
        }
    }
    let start = changed.len();
    for (id, from, to) in roots {
        let item = item_mut(shop, id)?;
        item.location.clone_from(to);
        item.state.hold = crate::model::Hold::Resting;
        item.state.table_placement = None;
        item.state.tight = false;
        changed.push(id.clone());
        crate::gravity::transform_riders(shop, id, from, changed);
    }
    for id in &changed[start..] {
        let item = shop.items.get(id).ok_or_else(|| unknown_item(id))?;
        check_placement(shop, item, &item.location).map_err(|mut error| {
            error.message = format!("{}: {}", item.name, error.message);
            error.with_items([id.clone()])
        })?;
    }
    Ok(())
}
