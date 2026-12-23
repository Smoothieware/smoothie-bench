//! Applies command batches to a workshop: validation, atomicity, idempotency and the undo journal.
use crate::catalogue::{self, MachineClass};
use crate::command::{Command, CommandBatch, CommandOutcome, DesignFamily, SlotSide};
use crate::model::ParcelDesign;
use crate::model::{
    DeviceLink, HeightMode, Item, ItemId, ItemKind, LinkMode, Location, Order, OrderLine, ParamValue, Slot,
    SlotId, SlotKind, WorkbenchSpec, Workshop,
};
use crate::packing::parcel_for;
use crate::refusal::{Refusal, RefusalCode};
use crate::rules::{check_placement, find_free_place, find_free_surface, snap_drawer};
use crate::stand::{manual_stand, stand_for};
use std::collections::VecDeque;
mod deliveries;
mod fitting;
mod moves;
mod history;
use history::HistoryAction;
use deliveries::{order_design, place_order, sort_into_storage, unpack_parcel};
use moves::{move_item, put_away};

const JOURNAL_LIMIT: usize = 100;
const SEEN_LIMIT: usize = 256;

type Reply = Result<CommandOutcome, Refusal>;

/// A workshop plus its undo journal and the recent command ids.
#[derive(Debug, Clone)]
pub struct WorkshopEngine {
    shop: Workshop,
    undo: Vec<(std::sync::Arc<Workshop>, HistoryAction)>,
    redo: Vec<(std::sync::Arc<Workshop>, HistoryAction)>,
    seen: VecDeque<(String, Reply)>,
}

fn unknown_item(id: &ItemId) -> Refusal {
    Refusal::new(RefusalCode::UnknownId, format!("There is no item {id}.")).with_items([id.clone()])
}

fn item_mut<'a>(shop: &'a mut Workshop, id: &ItemId) -> Result<&'a mut Item, Refusal> {
    shop.items.get_mut(id).ok_or_else(|| unknown_item(id))
}

fn is_powered(item: &Item) -> bool {
    item.state.powered && matches!(item.kind, ItemKind::Machine { .. } | ItemKind::Computer)
}

fn apply_one(shop: &mut Workshop, command: &Command, changed: &mut Vec<ItemId>) -> Result<(), Refusal> {
    match command {
        Command::AddSlot { side, spec } => {
            let slot_id = shop.new_slot_id();
            let label = format!("Bench {}", shop.next_ids.slot);
            let slot = Slot {
                slot_id,
                kind: SlotKind::Workbench(spec.clone().unwrap_or_else(WorkbenchSpec::standard)),
                label,
            };
            let (id, is_bench) = (slot.slot_id.clone(), matches!(slot.kind, SlotKind::Workbench(_)));
            let text = slot.label.clone();
            match side {
                SlotSide::Left => shop.slots.insert(0, slot),
                SlotSide::Right => shop.slots.push(slot),
            }
            if is_bench {
                changed.extend(crate::plates::give_plate(shop, &id, &text)); // every new workbench comes with a plate
            }
            Ok(())
        }
        Command::RemoveSlot { slot_id } => remove_slot(shop, slot_id),
        Command::RenameSlot { slot_id, label } => {
            let slot = shop.slots.iter_mut().find(|s| &s.slot_id == slot_id);
            slot.ok_or_else(|| Refusal::new(RefusalCode::UnknownId, format!("There is no slot {slot_id}.")))?
                .label
                .clone_from(label);
            Ok(())
        }
        Command::MoveFormation { roots } => moves::formation(shop, roots, changed),
        Command::MoveItem { item_id, to } => move_item(shop, item_id, to, changed),
        Command::DeleteItem { item_id } => {
            let item = item_mut(shop, item_id)?;
            if is_powered(item) {
                return Err(Refusal::new(RefusalCode::MachinePowered, "Switch it off before deleting it.")
                    .with_items([item_id.clone()]));
            }
            if !matches!(item.location, Location::Trash) {
                item.trashed_from = Some(std::mem::replace(&mut item.location, Location::Trash));
            }
            changed.push(item_id.clone());
            Ok(())
        }
        Command::RestoreItem { item_id } => restore_item(shop, item_id, changed),
        Command::MoveSlot { slot_id, side } => {
            let at = shop
                .slots
                .iter()
                .position(|s| &s.slot_id == slot_id)
                .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "There is no such bench."))?;
            let other = match side {
                SlotSide::Left => at.checked_sub(1),
                SlotSide::Right => Some(at + 1).filter(|n| *n < shop.slots.len()),
            };
            let other = other.ok_or_else(|| {
                Refusal::new(RefusalCode::InvalidCommand, "That bench is already at the end of the row.")
            })?;
            shop.slots.swap(at, other);
            Ok(())
        }
        Command::SetPlateLook { item_id, panel, stencil, pen } => {
            crate::plates::apply_look(item_mut(shop, item_id)?, panel, stencil, pen)?;
            changed.push(item_id.clone());
            Ok(())
        }
        Command::RenameItem { item_id, name } => {
            item_mut(shop, item_id)?.name.clone_from(name);
            changed.push(item_id.clone());
            Ok(())
        }
        Command::SetBattery { item_id, level } => {
            let item = item_mut(shop, item_id)?;
            if item.state.battery.is_none() || !level.is_finite() {
                return Err(Refusal::new(RefusalCode::InvalidCommand, "That item has no battery.")
                    .with_items([item_id.clone()]));
            }
            item.state.battery = Some(level.clamp(0.0, 1.0));
            changed.push(item_id.clone());
            Ok(())
        }
        Command::SetPower { item_id, on } => {
            if *on && shop.items.get(item_id).is_some_and(|i| i.catalogue_id.starts_with("lathe_machine_")) {
                for part in shop.items.values().filter(|part| matches!(&part.location,
                    Location::OnMachine { machine, .. } if machine == item_id)) {
                    if part.catalogue_id == "lathe_tooling_centre_height_gauge" {
                        return Err(Refusal::new(RefusalCode::InvalidCommand, "Remove the centre height gauge before switching on."));
                    }
                    if part.catalogue_id == "lathe_tooling_chuck_key" {
                        return Err(Refusal::new(RefusalCode::InvalidCommand, "Remove the chuck key before switching on."));
                    }
                    if part.catalogue_id.starts_with("lathe_bar_") {
                        if part.state.hold != crate::model::Hold::Chucked {
                            return Err(Refusal::new(RefusalCode::InvalidCommand, "Use the chuck key on the bar before switching on."));
                        }
                        crate::rules::check_hold(shop, part, part.state.hold)?;
                    }
                }
            }
            let item = item_mut(shop, item_id)?;
            if !matches!(item.kind, ItemKind::Machine { .. } | ItemKind::Computer)
                || matches!(item.location, Location::Trash)
            {
                return Err(Refusal::new(RefusalCode::InvalidCommand, "That item has no power switch.")
                    .with_items([item_id.clone()]));
            }
            let machine_id = item_id.clone();
            let is_laser =
                catalogue::entry(&item.catalogue_id).is_some_and(|e| e.tags.iter().any(|t| t == "laser"));
            if *on && is_laser {
                let tags_of =
                    |i: &Item| catalogue::entry(&i.catalogue_id).map(|e| e.tags.clone()).unwrap_or_default();
                let on_it = |i: &&Item| matches!(&i.location, Location::OnMachine { machine, .. } if *machine == machine_id);
                let hazard = shop.items.values().filter(on_it).find(|i| {
                    tags_of(i).iter().any(|t| matches!(t.as_str(), "vinyl" | "pvc" | "polycarbonate"))
                });
                if let Some(bad) = hazard {
                    return Err(Refusal::new(RefusalCode::InvalidCommand, format!("{} gives off toxic fumes under a laser (WKS_HAZARD_MATERIAL); take it off first.", bad.name)).with_items([bad.item_id.clone(), machine_id]));
                }
                let extraction = shop.items.values().any(|i| {
                    !matches!(i.location, Location::Trash) && tags_of(i).iter().any(|t| t == "extraction")
                });
                let goggles = shop.items.values().any(|i| {
                    !matches!(i.location, Location::Trash)
                        && !i.state.sealed
                        && i.catalogue_id.contains("goggles")
                });
                let air = shop.items.values().any(|i| {
                    !matches!(i.location, Location::Trash) && !i.state.sealed && fitting::gives_air(i)
                });
                let owned = |name: &str| shop.items.values().any(|i| {
                    !matches!(i.location, Location::Trash) && !i.state.sealed && i.name == name
                });
                let key = owned("Key switch");
                let enclosed = owned("Enclosure") && !owned("Interlock switch");
                let missing: Vec<&str> = [
                    (!extraction).then_some("WKS_NO_EXTRACTION: no fume extraction is fitted."),
                    (!air).then_some("WKS_NO_AIR: no air-assist pump or compressor for the cut."),
                    (!goggles).then_some("Wear laser goggles: none are in the workshop."),
                    (!key).then_some("WKS_NO_KEY: no key switch keeps the laser from being started by anyone."),
                    enclosed.then_some("WKS_NO_INTERLOCK: the enclosure has no interlock switch on its lid."),
                ]
                .into_iter()
                .flatten()
                .collect();
                let item = item_mut(shop, item_id)?;
                item.state.warning = (!missing.is_empty()).then(|| missing.join(" "));
            }
            // Vacuum nozzles and a power drawbar both run on compressed air.
            let uses_air = catalogue::entry(&item_mut(shop, item_id)?.catalogue_id)
                .is_some_and(|e| e.tags.iter().any(|t| t == "pick and place" || t == "atc"));
            if *on && uses_air {
                let has_compressor = shop.items.values().any(|i| {
                    !matches!(i.location, Location::Trash)
                        && !i.state.sealed
                        && i.catalogue_id.contains("compressor")
                });
                item_mut(shop, item_id)?.state.warning = (!has_compressor)
                    .then(|| "WKS_NO_AIR: no compressor in the workshop for its air.".into());
            }
            if *on {
                if let Some(missing) = fitting::missing_fitting(shop, item_id) {
                    let item = item_mut(shop, item_id)?;
                    item.state.warning = Some(match item.state.warning.take() {
                        Some(earlier) => format!("{earlier} {missing}"),
                        None => missing,
                    });
                }
            }
            let item = item_mut(shop, item_id)?;
            if !*on {
                item.state.warning = None;
            }
            item.state.powered = *on;
            changed.push(item_id.clone());
            Ok(())
        }
        Command::PlaceOrder { lines, slot_id } => place_order(shop, lines, slot_id.as_ref(), changed),
        Command::UnpackParcel { item_id } => unpack_parcel(shop, item_id, changed),
        Command::SortIntoStorage { slot_id } => sort_into_storage(shop, slot_id, changed),
        Command::AttachMachine { item_id, machine_id, board_ids } => {
            let item = item_mut(shop, item_id)?;
            let ItemKind::Machine { machine_id: m, board_ids: b } = &mut item.kind else {
                return Err(Refusal::new(RefusalCode::InvalidCommand, "That item is not a machine.")
                    .with_items([item_id.clone()]));
            };
            *m = Some(machine_id.clone());
            b.clone_from(board_ids);
            changed.push(item_id.clone());
            Ok(())
        }
        Command::SetBasket { lines } => set_basket(shop, lines),
        Command::SetWishlist { ids } => {
            if let Some(unknown) = ids.iter().find(|id| catalogue::entry(id).is_none()) {
                return Err(Refusal::new(
                    RefusalCode::UnknownId,
                    format!("{unknown} is not in the catalogue."),
                ));
            }
            let mut kept: Vec<String> = Vec::new();
            for id in ids {
                if !kept.contains(id) {
                    kept.push(id.clone());
                }
            }
            shop.wishlist = kept;
            Ok(())
        }
        Command::SetSettings { settings } => {
            if !(50..=200).contains(&settings.interface_scale_percent) {
                return Err(Refusal::new(
                    RefusalCode::InvalidCommand,
                    "The interface scale must be 50 to 200 percent.",
                ));
            }
            shop.settings = settings.clone();
            Ok(())
        }
        Command::LinkDevice { device, target, mode } => link_device(shop, device, target.as_ref(), *mode),
        Command::TakeOff { item_id } => {
            let item = shop.items.get(item_id).ok_or_else(|| unknown_item(item_id))?;
            let Location::OnMachine { machine, .. } = &item.location else {
                return Err(Refusal::new(RefusalCode::InvalidCommand, "That is not fitted to a machine.")
                    .with_items([item_id.clone()]));
            };
            let (slot, near) = beside(shop, machine)?;
            let place = slot
                .and_then(|slot| find_free_place(shop, item, &slot, near))
                .unwrap_or(Location::Floor { x_mm: 0.0 });
            let moved = item_mut(shop, item_id)?;
            moved.state.hold = crate::model::Hold::Resting;
            moved.state.table_placement = None;
            moved.location = place;
            changed.push(item_id.clone());
            Ok(())
        }
        Command::OrderDesign { machine_id, name, family, footprint_mm, slot_id } => {
            order_design(shop, machine_id, name, *family, *footprint_mm, slot_id.as_ref(), changed)
        }
        Command::AddPrint { machine, size_mm, corner_mm, material } => {
            add_print(shop, machine, *size_mm, *corner_mm, material, changed)
        }
        Command::SetTight { item_id, tight } => {
            item_mut(shop, item_id)?.state.tight = *tight;
            changed.push(item_id.clone());
            fitting::refresh_for_item(shop, item_id, changed);
            Ok(())
        }
        Command::SetHold { item_id, hold } => {
            let item = shop.items.get(item_id).ok_or_else(|| unknown_item(item_id))?;
            crate::rules::check_hold(shop, item, *hold).map_err(|r| r.with_items([item_id.clone()]))?;
            if item.state.hold != *hold {
                moves::use_solvent(shop, item_id, *hold, changed);
                moves::use_adhesive(shop, *hold, changed)?;
            }
            let held = item_mut(shop, item_id)?;
            // A new way of holding starts loose: the knob or screw is tightened by hand.
            if held.state.hold != *hold {
                held.state.tight = *hold == crate::model::Hold::Chucked;
            }
            held.state.hold = *hold;
            changed.push(item_id.clone());
            fitting::refresh_for_item(shop, item_id, changed);
            Ok(())
        }
        Command::FillCoolant { item_id } => moves::fill_coolant(shop, item_id, changed),
        Command::PinHome { item_id, is_pinned } => {
            crate::put_away::pin_home(shop, item_id, *is_pinned)?;
            changed.push(item_id.clone());
            Ok(())
        }
        Command::PutAway { item_id } => put_away(shop, item_id, changed),
        Command::ArrangeDrawer { slot_id, drawer } => {
            changed.extend(crate::arrange::arrange_drawer(shop, slot_id, *drawer)?);
            Ok(())
        }
        Command::ShiftArea { item_id, is_up } => {
            let to = crate::put_away::shift_target(shop, item_id, *is_up)?;
            move_item(shop, item_id, &to, changed)
        }
        Command::NudgeOnTable { item_id, step } => {
            crate::table_place::nudge(shop, item_id, *step)?;
            changed.push(item_id.clone());
            Ok(())
        }
        Command::EditStand { slot_id, mode, top_height_mm, profile_mm } => {
            edit_stand(shop, slot_id, *mode, *top_height_mm, *profile_mm)
        }
        Command::UnlinkDevice { device } => {
            shop.links.retain(|link| &link.device != device);
            Ok(())
        }
        Command::RotateItem { item_id, yaw_deg } => rotate_item(shop, item_id, *yaw_deg, changed),
        Command::SetItemState { item_id, state } => {
            item_mut(shop, item_id)?.state = state.clone();
            changed.push(item_id.clone());
            Ok(())
        }
    }
}

/// A slot and a position on it, either of which may be unknown.
type Beside = (Option<SlotId>, Option<(f64, f64)>);

/// The slot and position a part leaving `machine` is put near.
fn beside(shop: &Workshop, machine: &ItemId) -> Result<Beside, Refusal> {
    let host = shop.items.get(machine).ok_or_else(|| unknown_item(machine))?;
    Ok(match &host.location {
        Location::Surface { slot, x_mm, y_mm, .. } => (Some(slot.clone()), Some((*x_mm, *y_mm))),
        _ => (shop.slots.first().map(|s| s.slot_id.clone()), None),
    })
}

fn add_print(
    shop: &mut Workshop,
    machine: &ItemId,
    size_mm: [f64; 3],
    corner_mm: [f64; 3],
    material: &str,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    if !size_mm.iter().all(|v| v.is_finite() && *v > 0.0) || !corner_mm.iter().all(|v| v.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "There is nothing on the build plate to remove.",
        ));
    }
    let (slot, near) = beside(shop, machine)?;
    let mut item = new_item(shop, "printed_part", Location::Floor { x_mm: 0.0 })?;
    item.name = format!("Printed {} part", material.to_uppercase());
    item.size_mm = Some(size_mm);
    item.params.insert("material".into(), ParamValue::Text(material.into()));
    for (key, value) in ["print_x_mm", "print_y_mm", "print_z_mm"].into_iter().zip(corner_mm) {
        item.params.insert(key.into(), ParamValue::Number(value));
    }
    if let Some(place) = slot.and_then(|slot| find_free_place(shop, &item, &slot, near)) {
        item.location = place;
    }
    changed.push(item.item_id.clone());
    shop.items.insert(item.item_id.clone(), item);
    Ok(())
}

fn remove_slot(shop: &mut Workshop, slot_id: &SlotId) -> Result<(), Refusal> {
    let index = shop
        .slots
        .iter()
        .position(|s| &s.slot_id == slot_id)
        .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, format!("There is no slot {slot_id}.")))?;
    let holds = |loc: &Location| match loc {
        Location::Surface { slot, .. } | Location::Wall { slot, .. } | Location::Drawer { slot, .. } => {
            slot == slot_id
        }
        Location::OnMachine { .. } | Location::Inside { .. } | Location::Floor { .. } | Location::Trash => {
            false
        }
    };
    // A name plate leaves with its bench; anything else must be taken off first.
    let inside: Vec<ItemId> =
        shop.items.values().filter(|i| holds(&i.location) && !crate::plates::is_plate(i)).map(|i| i.item_id.clone()).collect();
    if !inside.is_empty() {
        return Err(Refusal::new(RefusalCode::SlotNotEmpty, "Empty the bench first.").with_items(inside));
    }
    shop.items.retain(|_, i| !(holds(&i.location) && crate::plates::is_plate(i)));
    for item in shop.items.values_mut() {
        if item.trashed_from.as_ref().is_some_and(holds) {
            item.trashed_from = None;
        }
    }
    shop.slots.remove(index);
    Ok(())
}

fn restore_item(shop: &mut Workshop, item_id: &ItemId, changed: &mut Vec<ItemId>) -> Result<(), Refusal> {
    let item = shop.items.get(item_id).ok_or_else(|| unknown_item(item_id))?;
    if !matches!(item.location, Location::Trash) {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "That item is not in the trash.")
            .with_items([item_id.clone()]));
    }
    let home = item.trashed_from.clone().filter(|loc| check_placement(shop, item, loc).is_ok());
    let target = home
        .or_else(|| shop.slots.iter().find_map(|s| find_free_surface(shop, item, &s.slot_id)))
        .ok_or_else(|| {
        Refusal::new(RefusalCode::NoRoom, "There is no free space to put it back.")
            .with_items([item_id.clone()])
    })?;
    let item = item_mut(shop, item_id)?;
    item.location = target;
    item.trashed_from = None;
    changed.push(item_id.clone());
    Ok(())
}

fn new_item(shop: &mut Workshop, catalogue_id: &str, location: Location) -> Result<Item, Refusal> {
    let entry = catalogue::entry(catalogue_id).ok_or_else(|| {
        Refusal::new(RefusalCode::UnknownId, format!("{catalogue_id} is not in the catalogue."))
    })?;
    Ok(Item {
        item_id: shop.new_item_id(),
        catalogue_id: entry.id.clone(),
        kind: entry.item_kind(),
        name: entry.name.clone(),
        location,
        trashed_from: None,
        state: entry.initial_state(),
        size_mm: None,
        params: std::collections::BTreeMap::new(),
        home: None,
    })
}

/// Basket lines must name items that are for sale; zero-quantity lines are refused (remove them instead).
fn set_basket(shop: &mut Workshop, lines: &[OrderLine]) -> Result<(), Refusal> {
    for line in lines {
        let entry = catalogue::entry(&line.catalogue_id).ok_or_else(|| {
            Refusal::new(RefusalCode::UnknownId, format!("{} is not in the catalogue.", line.catalogue_id))
        })?;
        if !entry.for_sale {
            return Err(Refusal::new(
                RefusalCode::InvalidCommand,
                format!("{} is not for sale yet.", entry.name),
            ));
        }
        if line.quantity == 0 || line.quantity > 99 {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "A basket line holds 1 to 99 items."));
        }
    }
    shop.basket = lines.to_vec();
    Ok(())
}

/// Only items lying on a surface or in a drawer have a heading to change.
fn edit_stand(
    shop: &mut Workshop,
    slot_id: &SlotId,
    mode: HeightMode,
    top_height_mm: Option<f64>,
    profile_mm: Option<u32>,
) -> Result<(), Refusal> {
    let slot =
        shop.slot(slot_id).ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "There is no such table."))?;
    let SlotKind::MachineStand { machine_item, stand } = &slot.kind else {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "Only a machine table can be edited."));
    };
    let machine_item = machine_item.clone();
    let previous = stand.clone();
    let machine = shop.items.get(&machine_item).ok_or_else(|| unknown_item(&machine_item))?;
    if machine.state.powered {
        return Err(Refusal::new(
            RefusalCode::MachinePowered,
            "Switch the machine off before changing its table.",
        )
        .with_items([machine_item]));
    }
    let entry = catalogue::entry(&machine.catalogue_id)
        .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "The machine is not in the catalogue."))?;
    let new_stand = match mode {
        HeightMode::Auto => {
            let bench_height = shop
                .slots
                .iter()
                .find_map(|s| match &s.kind {
                    SlotKind::Workbench(spec) => Some(f64::from(spec.height_mm)),
                    SlotKind::MachineStand { .. } => None,
                })
                .unwrap_or(900.0);
            stand_for(
                entry.mass_g,
                [entry.size_mm[0], entry.size_mm[1]],
                (entry.size_mm[2] * 0.35).round(),
                bench_height,
            )
        }
        HeightMode::Manual => {
            let height = top_height_mm
                .ok_or_else(|| Refusal::new(RefusalCode::InvalidCommand, "A manual table needs a height."))?;
            manual_stand(&previous, entry.mass_g, profile_mm, height)
                .map_err(|sentence| Refusal::new(RefusalCode::InvalidCommand, sentence))?
        }
    };
    if let Some(slot) = shop.slots.iter_mut().find(|s| &s.slot_id == slot_id) {
        slot.kind = SlotKind::MachineStand { machine_item: machine_item_of(&slot.kind), stand: new_stand };
    }
    Ok(())
}

fn machine_item_of(kind: &SlotKind) -> ItemId {
    match kind {
        SlotKind::MachineStand { machine_item, .. } => machine_item.clone(),
        SlotKind::Workbench(_) => ItemId(String::new()),
    }
}

/// The longest cable of a wired pendant, in benches along the row (about 2.5 m at 1.2 m per bench).
pub const CABLE_REACH_SLOTS: usize = 2;

fn slot_index(shop: &Workshop, location: &Location) -> Option<usize> {
    let (Location::Surface { slot, .. } | Location::Wall { slot, .. } | Location::Drawer { slot, .. }) =
        location
    else {
        return None;
    };
    shop.slots.iter().position(|s| &s.slot_id == slot)
}

fn link_device(
    shop: &mut Workshop,
    device: &ItemId,
    target: Option<&ItemId>,
    mode: LinkMode,
) -> Result<(), Refusal> {
    let dev = shop.items.get(device).ok_or_else(|| unknown_item(device))?;
    if !matches!(dev.kind, ItemKind::Computer | ItemKind::Pendant) {
        return Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "Only a computer or a pendant can be linked to a machine.",
        )
        .with_items([device.clone()]));
    }
    let mut stored_target = None;
    if mode == LinkMode::Pinned {
        let id = target
            .ok_or_else(|| Refusal::new(RefusalCode::InvalidCommand, "Pick the machine to link to."))?;
        let machine = shop.items.get(id).ok_or_else(|| unknown_item(id))?;
        if !matches!(machine.kind, ItemKind::Machine { .. }) {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "That item is not a machine.")
                .with_items([id.clone()]));
        }
        let wired = matches!(dev.kind, ItemKind::Pendant)
            && catalogue::entry(&dev.catalogue_id)
                .is_some_and(|e| e.compat.iter().any(|c| c == "link:wired"));
        if wired {
            if let (Some(a), Some(b)) = (slot_index(shop, &dev.location), slot_index(shop, &machine.location))
            {
                if a.abs_diff(b) > CABLE_REACH_SLOTS {
                    return Err(Refusal::new(RefusalCode::CableTooShort, format!("The cable of {} does not reach that machine; move the pendant closer or use a wireless one.", dev.name)).with_items([device.clone(), id.clone()]));
                }
            }
        }
        stored_target = Some(id.clone());
    }
    shop.links.retain(|link| &link.device != device);
    shop.links.push(DeviceLink { device: device.clone(), target: stored_target, mode });
    Ok(())
}

fn rotate_item(
    shop: &mut Workshop,
    item_id: &ItemId,
    yaw_deg: f64,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    if !yaw_deg.is_finite() {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "The heading must be a number."));
    }
    let yaw = ((yaw_deg + 180.0).rem_euclid(360.0)) - 180.0;
    let item = item_mut(shop, item_id)?;
    let from = item.location.clone();
    match &mut item.location {
        Location::Surface { yaw_deg, .. } | Location::Drawer { yaw_deg, .. } => *yaw_deg = yaw,
        _ => {
            return Err(Refusal::new(
                RefusalCode::InvalidCommand,
                "Only an item on a bench top or in a drawer can be turned.",
            ))
        }
    }
    changed.push(item_id.clone());
    // What lies on it turns with it.
    crate::gravity::carry(shop, item_id, &from, changed)
}
