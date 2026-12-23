//! Warnings for a switched-on machine that lacks a pen, filament or cutter, kept current as items are fitted.
use super::{catalogue, Item, ItemId, Location, Workshop};

/// What a machine needs fitted before it can do its job, as a stable-coded sentence (plan 24: pen, filament and cutter warnings).
pub(super) fn missing_fitting(shop: &Workshop, machine: &ItemId) -> Option<String> {
    let entry_of = |i: &Item| catalogue::entry(&i.catalogue_id);
    let machine_tags = entry_of(shop.items.get(machine)?).map(|e| e.tags.clone()).unwrap_or_default();
    let fitted = |wanted: &dyn Fn(&catalogue::ShopEntry, &crate::model::MachineMount) -> bool| {
        shop.items.values().any(|i| {
            matches!(&i.location, Location::OnMachine { machine: m, .. } if m == machine)
                && match (&i.location, entry_of(i)) {
                    (Location::OnMachine { mount, .. }, Some(entry)) => wanted(entry, mount),
                    _ => false,
                }
        })
    };
    let is = |t: &str| machine_tags.iter().any(|x| x == t);
    let has_tag = |tag: &'static str| {
        move |e: &catalogue::ShopEntry, _: &crate::model::MachineMount| e.tags.iter().any(|t| t == tag)
    };
    let missing = if is("plotter") && !fitted(&has_tag("pen")) {
        Some("WKS_NO_PEN: no pen is in the holder.".into())
    } else if is("printer") && !fitted(&has_tag("spool")) {
        Some("WKS_NO_FILAMENT: no filament spool is on the printer.".into())
    } else if (is("mill") || is("router"))
        && !fitted(&|e, mount| {
            use crate::model::MachineMount::{ChangerSlot, ToolMount};
            e.kind == catalogue::EntryKind::Tool && matches!(mount, ToolMount | ChangerSlot { .. })
        })
    {
        Some("WKS_NO_TOOL: no cutter is in the tool holder.".into())
    } else {
        None
    };
    match (missing, loose_work(shop, machine)) {
        (Some(missing), Some(loose)) => Some(format!("{missing} {loose}")),
        (one, other) => one.or(other),
    }
}

/// Stock that clamps or a vise are meant to hold but whose knob or screw was never tightened.
fn loose_work(shop: &Workshop, machine: &ItemId) -> Option<String> {
    let mut loose: Vec<&str> = shop
        .items
        .values()
        .filter(|i| {
            i.kind == crate::model::ItemKind::Stock
                && matches!(&i.location, Location::OnMachine { machine: m, .. } if m == machine)
                && matches!(i.state.hold, crate::model::Hold::Clamped | crate::model::Hold::Vised)
                && !i.state.tight
        })
        .map(|i| i.name.as_str())
        .collect();
    loose.sort_unstable();
    (!loose.is_empty()).then(|| format!("WKS_LOOSE_WORK: {} is in a clamp or vise that is not tightened.", loose.join(", ")))
}

/// Codes of the fitting warnings; they come and go as items are fitted or taken off a switched-on machine.
const FITTING_CODES: [&str; 4] = ["WKS_NO_PEN", "WKS_NO_FILAMENT", "WKS_NO_TOOL", "WKS_LOOSE_WORK"];

/// Removes the fitting sentences from a warning text.
fn without_fitting_warnings(warning: &str) -> Option<String> {
    let kept: Vec<&str> = warning
        .split_inclusive(". ")
        .filter(|sentence| !FITTING_CODES.iter().any(|code| sentence.trim_start().starts_with(code)))
        .collect();
    let text = kept.concat().trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Brings a switched-on machine's fitting warning up to date after something was fitted or taken off it.
pub(super) fn refresh_fitting_warning(shop: &mut Workshop, machine: &ItemId, changed: &mut Vec<ItemId>) {
    if !shop.items.get(machine).is_some_and(|m| m.state.powered) {
        return;
    }
    let missing = missing_fitting(shop, machine);
    let Some(item) = shop.items.get_mut(machine) else { return };
    let kept = item.state.warning.as_deref().and_then(without_fitting_warnings);
    let now = match (kept, missing) {
        (Some(kept), Some(missing)) => Some(format!("{kept} {missing}")),
        (Some(only), None) | (None, Some(only)) => Some(only),
        (None, None) => None,
    };
    if now != item.state.warning {
        item.state.warning = now;
        changed.push(machine.clone());
    }
}

/// [`refresh_fitting_warning`] for the machine an item sits on, when it sits on one.
pub(super) fn refresh_for_item(shop: &mut Workshop, item_id: &ItemId, changed: &mut Vec<ItemId>) {
    let machine = match shop.items.get(item_id).map(|i| &i.location) {
        Some(Location::OnMachine { machine, .. }) => machine.clone(),
        _ => return,
    };
    refresh_fitting_warning(shop, &machine, changed);
}

/// Whether an item blows air: an air-assist pump or any compressor.
pub(super) fn gives_air(item: &Item) -> bool {
    catalogue::entry(&item.catalogue_id)
        .is_some_and(|e| e.name == "Air-assist pump" || e.id.contains("compressor"))
}
