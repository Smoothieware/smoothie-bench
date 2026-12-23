//! Placement rules (plan 20 section 20.4): fit, wall cells, drawer limits and bench mass limit.
use crate::catalogue::{self, ShopEntry, WALL_GRAMS_PER_CELL};
use crate::gravity;
use crate::model::{Item, ItemId, Location, SlotId, SlotKind, WorkbenchSpec, Workshop};
use crate::refusal::{Refusal, RefusalCode};

/// Largest total mass a bench top carries, in grams.
pub const BENCH_MASS_LIMIT_G: u32 = 150_000;

/// Exact axes keep an edge touching a drawer wall legal after a quarter turn.
pub(crate) fn yaw_axes(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        angle => angle.to_radians().sin_cos(),
    }
}

/// Rotated footprint extent (width, depth) in millimetres.
#[must_use]
pub fn rotated_extent(entry: &ShopEntry, yaw_deg: f64) -> (f64, f64) {
    let (sin, cos) = yaw_axes(yaw_deg);
    let (w, d) = (entry.size_mm[0], entry.size_mm[1]);
    (w * cos.abs() + d * sin.abs(), w * sin.abs() + d * cos.abs())
}

pub(crate) fn bench_of<'a>(shop: &'a Workshop, slot: &SlotId) -> Result<&'a WorkbenchSpec, Refusal> {
    match shop.slot(slot).map(|s| &s.kind) {
        Some(SlotKind::Workbench(spec)) => Ok(spec),
        Some(SlotKind::MachineStand { .. }) => {
            Err(Refusal::new(RefusalCode::LocationNotAllowed, "A machine table holds only its machine."))
        }
        None => Err(Refusal::new(RefusalCode::UnknownId, format!("There is no slot {slot}."))),
    }
}

/// The top that `item` would stand on in `slot`: width and depth in mm and the mass limit in grams.
/// A bench top takes anything that fits; a machine table takes only its own machine.
fn surface_of(shop: &Workshop, slot: &SlotId, item: &Item) -> Result<(f64, f64, u32), Refusal> {
    match shop.slot(slot).map(|s| &s.kind) {
        Some(SlotKind::Workbench(spec)) => {
            Ok((f64::from(spec.width_mm), f64::from(spec.depth_mm), BENCH_MASS_LIMIT_G))
        }
        Some(SlotKind::MachineStand { machine_item, stand }) if machine_item == &item.item_id => {
            Ok((stand.top_mm[0], stand.top_mm[1], u32::MAX))
        }
        Some(SlotKind::MachineStand { .. }) => {
            Err(Refusal::new(RefusalCode::LocationNotAllowed, "A machine table holds only its machine."))
        }
        None => Err(Refusal::new(RefusalCode::UnknownId, format!("There is no slot {slot}."))),
    }
}

pub(crate) fn overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    // (x, y, half width, half depth)
    (a.0 - b.0).abs() < a.2 + b.2 && (a.1 - b.1).abs() < a.3 + b.3
}

fn entry_of(item: &Item) -> Result<&'static ShopEntry, Refusal> {
    catalogue::entry(&item.catalogue_id).ok_or_else(|| {
        Refusal::new(RefusalCode::UnknownId, format!("{} is not in the catalogue.", item.catalogue_id))
    })
}

/// The centre must rest on a support large enough to hold the footprint.
fn supported(held: gravity::Rect, base: gravity::Rect) -> bool {
    (held.0 - base.0).abs() <= base.2
        && (held.1 - base.1).abs() <= base.3
        && base.2 * base.3 >= 0.3 * held.2 * held.3
}

/// Checks that `item` may be at `to`, given every other item in `shop` (the item itself is ignored).
///
/// # Errors
/// The first rule that fails, with a sentence and the items in the way.
pub fn check_placement(shop: &Workshop, item: &Item, to: &Location) -> Result<(), Refusal> {
    validate(shop, item, to, false)
}

/// Old drawers were packed using unturned rectangles. Accept that geometry only on
/// hydration, without changing any saved pose or relaxing checks for a new move.
pub(crate) fn check_saved(shop: &Workshop, item: &Item) -> Result<(), Refusal> {
    let result = check_placement(shop, item, &item.location);
    if result.is_err() && matches!(item.location, Location::Drawer { .. }) {
        return validate(shop, item, &item.location, true);
    }
    result
}

fn wall_fits(mass_g: u32, columns: u16) -> bool {
    mass_g <= u32::from(columns) * WALL_GRAMS_PER_CELL
}

fn validate(shop: &Workshop, item: &Item, to: &Location, legacy_drawer: bool) -> Result<(), Refusal> {
    let entry = entry_of(item)?;
    if let Location::Surface { x_mm, y_mm, yaw_deg, .. } | Location::Drawer { x_mm, y_mm, yaw_deg, .. } = to {
        if !x_mm.is_finite() || !y_mm.is_finite() || !yaw_deg.is_finite() {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "Use finite coordinates and angle."));
        }
    }
    let others = || {
        shop.items.values().filter(|o| o.item_id != item.item_id && !matches!(o.location, Location::Trash))
    };
    match to {
        Location::Trash | Location::Floor { .. } | Location::Inside { .. } => Ok(()),
        Location::OnMachine { machine, mount } => check_on_machine(shop, item, entry, machine, mount),
        Location::Surface { slot, x_mm, y_mm, yaw_deg, stacked_on } => {
            let (top_w, top_d, mass_limit) = surface_of(shop, slot, item)?;
            let on_bench = matches!(shop.slot(slot).map(|s| &s.kind), Some(SlotKind::Workbench(_)));
            if on_bench && !entry.allowed.surface {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} cannot stand on a bench.", entry.name),
                ));
            }
            let (w, d) = rotated_extent(entry, *yaw_deg);
            let is_standalone =
                entry.machine.as_ref().is_some_and(|m| m.class == catalogue::MachineClass::Standalone);
            if entry.mass_g > mass_limit || w > top_w || d > top_d || (on_bench && is_standalone) {
                return Err(Refusal::new(
                    RefusalCode::TooBigForBench,
                    format!("{} needs a standalone place.", entry.name),
                ));
            }
            let (hw, hd) = (w / 2.0, d / 2.0);
            if x_mm - hw < 0.0 || y_mm - hd < 0.0 || x_mm + hw > top_w || y_mm + hd > top_d {
                return Err(Refusal::new(
                    RefusalCode::NoRoom,
                    format!("{} would hang over the edge of the bench.", entry.name),
                ));
            }
            let me = (*x_mm, *y_mm, hw, hd);
            let is_under =
                |o: &Item| gravity::footprint(o).is_some_and(|(s, there)| s == slot && overlap(me, there));
            // The underside is at the top of what it lies on, and nothing may cross that height range.
            let base = match stacked_on {
                None => 0.0,
                Some(below) => {
                    let support = shop.items.get(below).filter(|o| {
                        below != &item.item_id
                            && !gravity::is_above(shop, below, &item.item_id)
                            && is_under(o)
                    });
                    let Some(support) = support else {
                        return Err(Refusal::new(RefusalCode::NoRoom, "There is nothing there to lie on.")
                            .with_items([below.clone()]));
                    };
                    if support.state.open {
                        return Err(Refusal::new(RefusalCode::NoRoom, "Close the laptop first."));
                    }
                    let base_entry = entry_of(support)?;
                    if base_entry.kind == catalogue::EntryKind::Machine
                        || matches!(
                            base_entry.visual.shape,
                            catalogue::ShopShape::Cone
                                | catalogue::ShopShape::Sphere
                                | catalogue::ShopShape::Rod
                        )
                        || !gravity::footprint(support).is_some_and(|(_, base)| supported(me, base))
                    {
                        return Err(Refusal::new(RefusalCode::NoRoom, "Needs a wider flat support."));
                    }
                    gravity::base_mm(shop, below) + gravity::height_of(support)
                }
            };
            let blockers: Vec<ItemId> = others()
                .filter(|o| is_under(o) && !gravity::is_above(shop, &o.item_id, &item.item_id))
                .filter(|o| {
                    let other = gravity::base_mm(shop, &o.item_id);
                    gravity::heights_cross(base, entry.size_mm[2], other, gravity::height_of(o))
                })
                .map(|o| o.item_id.clone())
                .collect();
            if blockers.is_empty() {
                Ok(())
            } else {
                Err(Refusal::new(RefusalCode::NoRoom, "Something is already there.").with_items(blockers))
            }
        }
        Location::Wall { slot, column, row, .. } => {
            let bench = bench_of(shop, slot)?;
            if !entry.allowed.wall {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} cannot hang on the wall.", entry.name),
                ));
            }
            let (cw, ch) = entry.wall_cells();
            if column.checked_add(cw).is_none_or(|end| end > bench.wall_columns)
                || row.checked_add(ch).is_none_or(|end| end > bench.wall_rows)
            {
                return Err(Refusal::new(RefusalCode::NoRoom, "That is past the edge of the pegboard."));
            }
            if !wall_fits(entry.mass_g, cw) {
                return Err(Refusal::new(
                    RefusalCode::WallOverload,
                    format!("The hooks cannot carry {}.", entry.name),
                ));
            }
            let blockers: Vec<ItemId> = others()
                .filter_map(|o| match &o.location {
                    Location::Wall { slot: s, column: oc, row: or, .. } if s == slot => {
                        let (ocw, och) = catalogue::entry(&o.catalogue_id)?.wall_cells();
                        let hit = column < &oc.saturating_add(ocw)
                            && oc < &(column + cw)
                            && row < &or.saturating_add(och)
                            && or < &(row + ch);
                        hit.then(|| o.item_id.clone())
                    }
                    _ => None,
                })
                .collect();
            if blockers.is_empty() {
                Ok(())
            } else {
                Err(Refusal::new(RefusalCode::WallCellsTaken, "Those holes are already used.")
                    .with_items(blockers))
            }
        }
        Location::Drawer { slot, drawer, x_mm, y_mm, yaw_deg } => {
            let bench = bench_of(shop, slot)?;
            if !entry.allowed.drawer {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} does not fit in a drawer.", entry.name),
                ));
            }
            let spec = bench
                .drawers
                .get(usize::from(*drawer))
                .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "That drawer does not exist."))?;
            let (w, d) = rotated_extent(entry, if legacy_drawer { 0.0 } else { *yaw_deg });
            // Height is not checked: drawers take things of any height for now.
            if w > f64::from(spec.inner_x_mm) || d > f64::from(spec.inner_y_mm) {
                return Err(Refusal::new(
                    RefusalCode::DrawerTooSmall,
                    format!("{} is larger than the drawer.", entry.name),
                ));
            }
            if x_mm - w / 2.0 < 0.0
                || y_mm - d / 2.0 < 0.0
                || x_mm + w / 2.0 > f64::from(spec.inner_x_mm)
                || y_mm + d / 2.0 > f64::from(spec.inner_y_mm)
            {
                return Err(Refusal::new(RefusalCode::NoRoom, "That sticks out of the drawer."));
            }
            let me = (*x_mm, *y_mm, w / 2.0, d / 2.0);
            let mut total = entry.mass_g;
            let mut blockers = Vec::new();
            for o in others() {
                if let Location::Drawer { slot: s, drawer: dr, x_mm: ox, y_mm: oy, yaw_deg: angle } =
                    &o.location
                {
                    if s == slot && dr == drawer {
                        if let Some(oe) = catalogue::entry(&o.catalogue_id) {
                            total += oe.mass_g;
                            let (ow, od) = rotated_extent(oe, if legacy_drawer { 0.0 } else { *angle });
                            if overlap(me, (*ox, *oy, ow / 2.0, od / 2.0)) {
                                blockers.push(o.item_id.clone());
                            }
                        }
                    }
                }
            }
            if !blockers.is_empty() {
                return Err(
                    Refusal::new(RefusalCode::NoRoom, "Something is already there.").with_items(blockers)
                );
            }
            if total > spec.mass_limit_g {
                return Err(Refusal::new(RefusalCode::DrawerOverload, "The drawer would be too heavy."));
            }
            Ok(())
        }
    }
}

mod changer;
use changer::check_changer_slot;
mod packing;
pub use packing::{
    find_free_drawer, find_free_place, find_free_surface, find_free_surface_near, find_free_wall, seeded_yaw,
    snap_drawer, SCATTER_GAP_MM,
};

/// Whether the catalogue entry of a machine item carries a tag.
fn host_has(host: &Item, tag: &str) -> bool {
    catalogue::entry(&host.catalogue_id).is_some_and(|e| e.tags.iter().any(|t| t == tag))
}

/// Rules for putting stock, workholding or a tool on a machine (plan 20 part 4, 23.1 and 23.2).
fn check_on_machine(
    shop: &Workshop,
    item: &Item,
    entry: &ShopEntry,
    machine: &ItemId,
    mount: &crate::model::MachineMount,
) -> Result<(), Refusal> {
    use crate::model::MachineMount;
    let host = shop
        .items
        .get(machine)
        .filter(|m| !matches!(m.location, Location::Trash))
        .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "There is no such machine."))?;
    if !catalogue::entry(&host.catalogue_id).is_some_and(|e| e.is_machine) {
        return Err(Refusal::new(RefusalCode::LocationNotAllowed, "That is not a machine."));
    }
    if &item.item_id == machine {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "A machine cannot sit on itself."));
    }
    let lathe = host_has(host, "lathe");
    let bar = entry.id.starts_with("lathe_bar_");
    let turning = entry.id.starts_with("lathe_tooling_");
    if (bar || turning) && !lathe || lathe && !(bar || turning || entry.id.starts_with("rotary_holding_")) {
        return Err(Refusal::new(RefusalCode::LocationNotAllowed, "Use lathe stock, tooling and workholding on a lathe."));
    }
    if lathe && matches!(mount, MachineMount::ToolMount) != entry.sim_tool.is_some() {
        return Err(Refusal::new(RefusalCode::LocationNotAllowed, "Fit cutters in the tool post and accessories on the bed."));
    }
    if lathe {
        let seat = |id: &str| match id {
            "rotary_holding_3_jaw_chuck" | "rotary_holding_4_jaw_chuck"
            | "rotary_holding_collet_chuck" | "rotary_holding_faceplate" => "headstock",
            "rotary_holding_live_centre" | "rotary_holding_dead_centre"
            | "lathe_tooling_drill_chuck_on_taper" | "lathe_tooling_tap_guide"
            | "lathe_tooling_die_holder" => "tailstock taper",
            _ => "",
        };
        if matches!(entry.id.as_str(), "rotary_holding_rotary_table" | "rotary_holding_indexer") {
            return Err(Refusal::new(RefusalCode::LocationNotAllowed, "That fixture needs a milling table."));
        }
        let place = seat(&entry.id);
        if host.state.powered && !bar && entry.sim_tool.is_none() {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "Switch off before fitting a lathe accessory."));
        }
        for other in shop.items.values().filter(|o| o.item_id != item.item_id &&
            matches!(&o.location, Location::OnMachine { machine: m, .. } if m == machine)) {
            if !place.is_empty() && place == seat(&other.catalogue_id) {
                return Err(Refusal::new(RefusalCode::NoRoom, format!("The {place} already has a fitting.")));
            }
            if place == "headstock" && other.state.hold == crate::model::Hold::Chucked {
                return Err(Refusal::new(RefusalCode::InvalidCommand, "Release the bar before changing the chuck."));
            }
            if entry.sim_tool.is_none() && other.catalogue_id == entry.id {
                return Err(Refusal::new(RefusalCode::NoRoom, format!("{} is already fitted.", entry.name)));
            }
        }
    }
    let mut others = shop.items.values().filter(|o| o.item_id != item.item_id);
    match mount {
        MachineMount::WorkArea { .. } => {
            let is_board = entry.tags.iter().any(|t| t == "pcb") && host_has(host, "pick and place");
            // A tool height sensor stands on the bed of a machine that has a spindle.
            let is_setter = entry.tags.iter().any(|t| t == "tool_setter")
                && (host_has(host, "mill") || host_has(host, "router"));
            if !is_board
                && !is_setter
                && !matches!(
                    entry.kind,
                    crate::catalogue::EntryKind::Stock | crate::catalogue::EntryKind::Workholding
                )
            {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} does not go on the work area.", entry.name),
                ));
            }
            if entry.kind == crate::catalogue::EntryKind::Stock {
                let taken: Vec<ItemId> = others
                    .filter(|o| matches!(&o.location, Location::OnMachine { machine: m, mount: MachineMount::WorkArea { .. } } if m == machine) && catalogue::entry(&o.catalogue_id).is_some_and(|e| e.kind == crate::catalogue::EntryKind::Stock))
                    .map(|o| o.item_id.clone())
                    .collect();
                if !taken.is_empty() {
                    return Err(Refusal::new(
                        RefusalCode::NoRoom,
                        "The work area already holds a workpiece; take it off first.",
                    )
                    .with_items(taken));
                }
            }
            Ok(())
        }
        MachineMount::ToolMount => {
            if entry.tags.iter().any(|t| t == "tool_setter") {
                let message = format!("{} stands on the bed, not in the spindle.", entry.name);
                return Err(Refusal::new(RefusalCode::LocationNotAllowed, message));
            }
            let is_pen = entry.kind == crate::catalogue::EntryKind::Consumable
                && entry.tags.iter().any(|t| t == "pen");
            if is_pen {
                let plotter = catalogue::entry(&host.catalogue_id)
                    .is_some_and(|e| e.tags.iter().any(|t| t == "plotter"));
                if !plotter {
                    return Err(Refusal::new(
                        RefusalCode::LocationNotAllowed,
                        "A pen only fits a plotter's holder.",
                    ));
                }
            } else if entry.tags.iter().any(|t| t == "nozzle") {
                let (wanted, refusal) = if entry.tags.iter().any(|t| t == "pick and place") {
                    ("pick and place", "A vacuum nozzle only fits a pick-and-place head.")
                } else {
                    ("printer", "A nozzle only fits a printer's hot end.")
                };
                if !host_has(host, wanted) {
                    return Err(Refusal::new(RefusalCode::LocationNotAllowed, refusal));
                }
            } else if entry.kind == crate::catalogue::EntryKind::Tool
                && catalogue::entry(&host.catalogue_id).is_some_and(|e| {
                    e.tags
                        .iter()
                        .any(|t| matches!(t.as_str(), "printer" | "plotter" | "laser" | "pick and place"))
                })
            {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} is a cutting tool; this machine has no spindle.", entry.name),
                ));
            } else if entry.kind != crate::catalogue::EntryKind::Tool {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} does not go in the spindle.", entry.name),
                ));
            }
            let collet_of = |compat: &[String]| {
                compat.iter().find_map(|c| c.strip_prefix("collet:").map(str::to_uppercase))
            };
            if let (Some(needs), Some(has)) = (
                collet_of(&entry.compat),
                catalogue::entry(&host.catalogue_id).and_then(|e| collet_of(&e.compat)),
            ) {
                if needs != has {
                    return Err(Refusal::new(
                        RefusalCode::LocationNotAllowed,
                        format!("{} needs an {needs} collet; this spindle takes {has}.", entry.name),
                    ));
                }
            }
            let taken: Vec<ItemId> = others
                .filter(|o| matches!(&o.location, Location::OnMachine { machine: m, mount: MachineMount::ToolMount } if m == machine))
                .map(|o| o.item_id.clone())
                .collect();
            if taken.is_empty() {
                Ok(())
            } else {
                Err(Refusal::new(
                    RefusalCode::NoRoom,
                    "The holder already carries something; take it out first.",
                )
                .with_items(taken))
            }
        }
        MachineMount::Spool => {
            let wanted: Vec<&String> = entry.compat.iter().filter(|c| c.starts_with("spool:")).collect();
            let takes: Vec<String> = catalogue::entry(&host.catalogue_id)
                .map(|e| e.compat.iter().filter(|c| c.starts_with("spool:")).cloned().collect())
                .unwrap_or_default();
            if wanted.is_empty() {
                Err(Refusal::new(RefusalCode::LocationNotAllowed, format!("{} is not a filament spool.", entry.name)))
            } else if !takes.is_empty() && !wanted.iter().any(|w| takes.contains(w)) {
                Err(Refusal::new(RefusalCode::LocationNotAllowed, format!("This printer takes {} mm filament; {} does not fit.", takes.join(", ").replace("spool:", ""), entry.name)))
            } else if others.any(|o| matches!(&o.location, Location::OnMachine { machine: m, mount: MachineMount::Spool } if m == machine)) {
                Err(Refusal::new(RefusalCode::NoRoom, "The holder already carries a spool; take it off first."))
            } else { Ok(()) }
        }
        MachineMount::Feeder { lane } => {
            if !entry.tags.iter().any(|t| t == "feeder") {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    format!("{} is not a feeder.", entry.name),
                ));
            }
            let pnp = catalogue::entry(&host.catalogue_id)
                .is_some_and(|e| e.tags.iter().any(|t| t == "pick and place"));
            if !pnp {
                return Err(Refusal::new(
                    RefusalCode::LocationNotAllowed,
                    "Feeders only fit a pick and place machine.",
                ));
            }
            if *lane >= 8 {
                return Err(Refusal::new(RefusalCode::InvalidCommand, "A machine has feeder lanes 0 to 7."));
            }
            let taken: Vec<ItemId> = others.filter(|o| matches!(&o.location, Location::OnMachine { machine: m, mount: MachineMount::Feeder { lane: l } } if m == machine && l == lane)).map(|o| o.item_id.clone()).collect();
            if taken.is_empty() {
                Ok(())
            } else {
                Err(Refusal::new(RefusalCode::NoRoom, format!("Lane {lane} already has a feeder."))
                    .with_items(taken))
            }
        }
        MachineMount::ChangerSlot { n } => check_changer_slot(host, entry, *n, &mut others, machine),
    }
}

/// The jaw width in millimetres a vise's name declares ("100 mm", "Toolmaker 75 mm"); its opening is taken to be that wide.
fn jaw_width_mm(name: &str) -> Option<f64> {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.windows(2).find(|w| w[1].eq_ignore_ascii_case("mm")).and_then(|w| w[0].parse().ok())
}

/// Stock lies flat in a vise, so the shorter side across the table has to fit between the widest jaws on the machine.
fn check_jaws(shop: &Workshop, item: &Item, machine: &ItemId) -> Result<(), Refusal> {
    let widest = shop
        .items
        .values()
        .filter(|o| matches!(&o.location, Location::OnMachine { machine: m, .. } if m == machine))
        .filter_map(|o| catalogue::entry(&o.catalogue_id))
        .filter(|e| e.compat.iter().any(|c| c == "holding:vise"))
        .filter_map(|e| jaw_width_mm(&e.name))
        .fold(None, |best: Option<f64>, w| Some(best.map_or(w, |b| b.max(w))));
    let Some(opening) = widest else { return Ok(()) };
    let Some(entry) = catalogue::entry(&item.catalogue_id) else { return Ok(()) };
    let side = entry.size_mm[0].min(entry.size_mm[1]);
    if side > opening {
        return Err(Refusal::new(
            RefusalCode::InvalidCommand,
            format!("{} is {side:.0} mm across and the vise opens {opening:.0} mm: it does not fit between the jaws.", item.name),
        )
        .with_items([item.item_id.clone()]));
    }
    Ok(())
}

/// Whether `hold` is possible for the stock `item`, given the other items on the same machine (plan 20 part 4, 23.1).
///
/// # Errors
/// A sentence saying what is missing.
pub fn check_hold(shop: &Workshop, item: &Item, hold: crate::model::Hold) -> Result<(), Refusal> {
    use crate::model::{Hold, MachineMount};
    let Location::OnMachine { machine, mount: MachineMount::WorkArea { .. } } = &item.location else {
        return Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "Put the workpiece on a machine's work area first.",
        ));
    };
    if shop.items.get(machine).is_some_and(|host| host_has(host, "lathe")) {
        if hold == Hold::Resting { return Ok(()); }
        if hold != Hold::Chucked || !item.catalogue_id.starts_with("lathe_bar_") {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "Use the lathe chuck to grip bar stock."));
        }
        let fitted = |id: &str| shop.items.values().any(|o| o.catalogue_id == id &&
            matches!(&o.location, Location::OnMachine { machine: m, .. } if m == machine));
        if fitted("rotary_holding_faceplate") {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "A faceplate has no jaws. Fit a chuck for bar stock."));
        }
        if fitted("rotary_holding_collet_chuck") && !item.catalogue_id.contains("round") {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "This collet fits round stock."));
        }
        if item.catalogue_id.contains("square") && !fitted("rotary_holding_4_jaw_chuck") {
            return Err(Refusal::new(RefusalCode::InvalidCommand, "Fit the four-jaw chuck for square bar."));
        }
        return Ok(());
    }
    let has_holder = |key: &str| {
        shop.items.values().any(|o| {
            matches!(&o.location, Location::OnMachine { machine: m, .. } if m == machine)
                && catalogue::entry(&o.catalogue_id).is_some_and(|e| e.compat.iter().any(|c| c == key))
        })
    };
    match hold {
        Hold::Resting | Hold::Glued | Hold::Taped => Ok(()),
        Hold::Vised if has_holder("holding:vise") => check_jaws(shop, item, machine),
        Hold::Vised => Err(Refusal::new(RefusalCode::InvalidCommand, "Put a vise on the work area first.")),
        Hold::Clamped if has_holder("holding:clamp") => Ok(()),
        Hold::Clamped => Err(Refusal::new(RefusalCode::InvalidCommand, "Put clamps on the work area first.")),
        Hold::Magnetic => {
            let ferrous = catalogue::entry(&item.catalogue_id)
                .and_then(|e| e.material.as_deref())
                .is_some_and(|m| m.starts_with("steel") || m.starts_with("iron"));
            if ferrous {
                Ok(())
            } else {
                Err(Refusal::new(RefusalCode::InvalidCommand, "A magnet only holds steel or iron."))
            }
        }
        Hold::Screwed if has_holder("holding:screw") => Ok(()),
        Hold::Screwed => {
            Err(Refusal::new(RefusalCode::InvalidCommand, "Put a spoilboard on the work area first."))
        }
        Hold::Vacuum
            if has_holder("holding:screw")
                && shop.items.values().any(|o| {
                    !matches!(o.location, Location::Trash)
                        && catalogue::entry(&o.catalogue_id).is_some_and(|e| {
                            e.tags.iter().any(|t| t == "pump") && e.tags.iter().any(|t| t == "vacuum")
                        })
                }) =>
        {
            Ok(())
        }
        Hold::Vacuum => Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "Vacuum holding needs vacuum pods on the work area and a vacuum pump in the workshop.",
        )),
        Hold::Chucked => Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "A chuck belongs to a lathe.",
        )),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quarter_turn_exact_fit() {
        let mut case = super::catalogue::entry("caliper_150").expect("fixture").clone();
        case.size_mm = [100.0, 40.0, 20.0];
        for yaw in [-90.0, 90.0, 270.0, 450.0] {
            assert_eq!(super::rotated_extent(&case, yaw), (40.0, 100.0));
        }
        assert_eq!(super::rotated_extent(&case, 180.0), (100.0, 40.0));
    }

    #[test]
    fn exact_hook_capacity() {
        assert!(super::wall_fits(1200, 3));
        assert!(!super::wall_fits(1201, 3));
    }

    #[test]
    fn support_threshold_and_centre_are_both_required() {
        let held = (0.0, 0.0, 50.0, 50.0);
        assert!(!super::supported(held, (0.0, 0.0, 14.5, 50.0)));
        assert!(super::supported(held, (0.0, 0.0, 15.0, 50.0)));
        assert!(!super::supported(held, (15.1, 0.0, 15.0, 50.0)));
    }
}
