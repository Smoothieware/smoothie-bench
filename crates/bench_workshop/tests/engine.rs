//! Rule, idempotency, undo, store and conservation tests for the workshop engine.
#![allow(clippy::float_cmp, clippy::many_single_char_names)] // Exact table values; short test locals.

use bench_workshop::command::{Command, CommandBatch, DesignFamily, SlotSide};
use bench_workshop::invariants;
use bench_workshop::model::{
    HangerKind, ItemId, ItemKind, Location, OrderLine, ParamValue, SlotId, SlotKind, Workshop, WorkshopId,
};
use bench_workshop::refusal::RefusalCode;
use bench_workshop::store::WorkshopStore;
use bench_workshop::table_place::TablePlacement;
use bench_workshop::WorkshopEngine;
use proptest::prelude::*;
#[path = "engine/consumables.rs"]
mod consumables;
#[path = "engine/devices.rs"]
mod devices;
#[path = "engine/fittings.rs"]
mod fittings;
#[path = "engine/shop.rs"]
mod shop;
#[path = "engine/stacking.rs"]
mod stacking;
#[path = "engine/workflows.rs"]
mod workflows;
#[path = "engine/deliveries.rs"]
mod deliveries;

fn batch(id: &str, commands: Vec<Command>) -> CommandBatch {
    CommandBatch { command_id: id.into(), commands }
}

fn engine() -> WorkshopEngine {
    WorkshopEngine::new(Workshop::starter(WorkshopId("test".into())))
}

fn order(e: &mut WorkshopEngine, id: &str, catalogue_id: &str, quantity: u32) -> Vec<ItemId> {
    let lines = vec![OrderLine { catalogue_id: catalogue_id.into(), quantity }];
    let out = e.apply(&batch(id, vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let parcel = out.changed[0].clone();
    let out = e
        .apply(&batch(&format!("{id}-open"), vec![Command::UnpackParcel { item_id: parcel }]), None)
        .expect("unpack");
    out.changed
}

#[test]
fn an_item_is_put_away_home_when_pinned_else_into_storage() {
    let mut e = engine();
    let id = order(&mut e, "o1", "caliper_150", 1)[0].clone();
    let pin = |item_id: &ItemId, is_pinned| Command::PinHome { item_id: item_id.clone(), is_pinned };
    let away = |item_id: &ItemId| Command::PutAway { item_id: item_id.clone() };
    let start = e.workshop().items[&id].location.clone();
    e.apply(&batch("a1", vec![away(&id)]), None).expect("stored");
    let stored = e.workshop().items[&id].location.clone();
    assert!(matches!(stored, Location::Wall { .. } | Location::Drawer { .. }));
    assert!(e.apply(&batch("a2", vec![away(&id)]), None).is_err(), "already stored and no home");
    e.apply(&batch("m", vec![Command::MoveItem { item_id: id.clone(), to: start.clone() }]), None)
        .expect("back");
    e.apply(&batch("p", vec![pin(&id, true)]), None).expect("pinned");
    e.apply(&batch("m2", vec![Command::MoveItem { item_id: id.clone(), to: stored }]), None).expect("away");
    e.apply(&batch("a3", vec![away(&id)]), None).expect("home");
    assert_eq!(e.workshop().items[&id].location, start);
    e.apply(&batch("u", vec![pin(&id, false)]), None).expect("forgotten");
    assert!(e.workshop().items[&id].state.home.is_none());
    // Pinned where it lies on the bench top, neither Put away nor the bench tidy may take it elsewhere.
    e.apply(&batch("p2", vec![pin(&id, true)]), None).expect("pinned on top");
    let slot_id = match &e.workshop().items[&id].location {
        Location::Surface { slot, .. } => slot.clone(),
        other => panic!("on the bench, not {other:?}"),
    };
    e.apply(&batch("a4", vec![away(&id), Command::SortIntoStorage { slot_id }]), None).expect("stays");
    assert_eq!(e.workshop().items[&id].location, start);
    let shift = |is_up| Command::ShiftArea { item_id: id.clone(), is_up };
    e.apply(&batch("s1", vec![shift(false)]), None).expect("into a drawer");
    assert!(matches!(e.workshop().items[&id].location, Location::Drawer { .. }));
    assert!(e.apply(&batch("s2", vec![shift(false)]), None).is_err(), "nothing below the drawers");
    e.apply(&batch("s3", vec![shift(true)]), None).expect("back on top");
    assert!(matches!(e.workshop().items[&id].location, Location::Surface { .. }));
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
fn starter_is_consistent_and_has_a_laptop() {
    let shop = Workshop::starter(WorkshopId("s".into()));
    invariants::check(&shop).expect("consistent");
    assert_eq!(shop.slots.len(), 1);
    assert_eq!(shop.items.len(), 2, "the laptop and the bench's free name plate");
}

#[test]
fn order_unpack_places_a_machine_on_the_bench() {
    let mut e = engine();
    let ids = order(&mut e, "o1", "mill_desktop_3axis", 1);
    assert_eq!(ids.len(), 1);
    let item = &e.workshop().items[&ids[0]];
    assert!(matches!(item.location, Location::Surface { .. }));
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
fn wall_cells_taken_names_the_blocker() {
    let mut e = engine();
    let ids = order(&mut e, "o1", "caliper_150", 2);
    let slot = e.workshop().slots[0].slot_id.clone();
    let at = |column| Command::MoveItem {
        item_id: ids[0].clone(),
        to: Location::Wall { slot: slot.clone(), column, row: 3, hanger: HangerKind::default() },
    };
    e.apply(&batch("w1", vec![at(8)]), None).expect("first hang");
    let second = Command::MoveItem {
        item_id: ids[1].clone(),
        to: Location::Wall { slot: slot.clone(), column: 10, row: 3, hanger: HangerKind::default() },
    };
    let refusal = e.apply(&batch("w2", vec![second]), None).expect_err("overlap");
    assert_eq!(refusal.code, RefusalCode::WallCellsTaken);
    assert_eq!(refusal.item_ids, vec![ids[0].clone()]);
}

#[test]
fn heavy_or_wide_items_are_refused_in_wrong_places() {
    let mut e = engine();
    let ids = order(&mut e, "o1", "mill_desktop_3axis", 1);
    let slot = e.workshop().slots[0].slot_id.clone();
    let to = Location::Drawer { slot: slot.clone(), drawer: 0, x_mm: 300.0, y_mm: 250.0, yaw_deg: 0.0 };
    let refusal = e
        .apply(&batch("d", vec![Command::MoveItem { item_id: ids[0].clone(), to }]), None)
        .expect_err("drawer");
    assert_eq!(refusal.code, RefusalCode::LocationNotAllowed);
    let off = Location::Surface { slot, x_mm: 5.0, y_mm: 5.0, yaw_deg: 0.0, stacked_on: None };
    let refusal = e
        .apply(&batch("e", vec![Command::MoveItem { item_id: ids[0].clone(), to: off }]), None)
        .expect_err("edge");
    assert_eq!(refusal.code, RefusalCode::NoRoom);
}

#[test]
fn batches_are_atomic_idempotent_and_revision_checked() {
    let mut e = engine();
    let bad = batch(
        "b",
        vec![
            Command::AddSlot { side: SlotSide::Right, spec: None },
            Command::RemoveSlot { slot_id: SlotId("nope".into()) },
        ],
    );
    assert_eq!(e.apply(&bad, None).expect_err("refused").code, RefusalCode::UnknownId);
    assert_eq!(e.workshop().slots.len(), 1, "first command rolled back");
    let good = batch("g", vec![Command::AddSlot { side: SlotSide::Left, spec: None }]);
    let first = e.apply(&good, Some(0)).expect("added");
    assert_eq!(first.revision, 1);
    assert_eq!(e.apply(&good, Some(0)).expect("replayed"), first, "same command id, same reply");
    assert_eq!(e.workshop().slots.len(), 2);
    let stale = batch("s", vec![Command::AddSlot { side: SlotSide::Left, spec: None }]);
    assert_eq!(e.apply(&stale, Some(0)).expect_err("stale").code, RefusalCode::RevisionConflict);
}

#[test]
fn trash_restore_and_undo_redo() {
    let mut e = engine();
    let ids = order(&mut e, "o1", "caliper_150", 1);
    let before = e.workshop().items[&ids[0]].location.clone();
    e.apply(&batch("del", vec![Command::DeleteItem { item_id: ids[0].clone() }]), None).expect("delete");
    assert_eq!(e.workshop().items[&ids[0]].location, Location::Trash);
    e.apply(&batch("res", vec![Command::RestoreItem { item_id: ids[0].clone() }]), None).expect("restore");
    assert_eq!(e.workshop().items[&ids[0]].location, before);
    let rev = e.workshop().revision;
    e.undo().expect("undo");
    assert_eq!(e.workshop().items[&ids[0]].location, Location::Trash);
    assert_eq!(e.workshop().revision, rev + 1, "revision keeps increasing");
    e.redo().expect("redo");
    assert_eq!(e.workshop().items[&ids[0]].location, before);
}

#[test]
fn power_blocks_moves_and_clears_the_journal() {
    let mut e = engine();
    let ids = order(&mut e, "o1", "mill_desktop_3axis", 1);
    e.apply(&batch("p", vec![Command::SetPower { item_id: ids[0].clone(), on: true }]), None)
        .expect("power on");
    assert_eq!(e.undo().expect_err("journal cleared").code, RefusalCode::NotUndoable);
    let slot = e.workshop().slots[0].slot_id.clone();
    let to = Location::Surface { slot, x_mm: 700.0, y_mm: 350.0, yaw_deg: 0.0, stacked_on: None };
    let refusal = e
        .apply(&batch("m", vec![Command::MoveItem { item_id: ids[0].clone(), to }]), None)
        .expect_err("powered");
    assert_eq!(refusal.code, RefusalCode::MachinePowered);
}

#[test]
fn removing_a_slot_needs_it_empty() {
    let mut e = engine();
    let slot = e.workshop().slots[0].slot_id.clone();
    let refusal =
        e.apply(&batch("r", vec![Command::RemoveSlot { slot_id: slot }]), None).expect_err("laptop on it");
    assert_eq!(refusal.code, RefusalCode::SlotNotEmpty);
}

#[test]
fn store_round_trips_and_ignores_leftover_temp_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = WorkshopStore::new(dir.path());
    let id = WorkshopId("default".into());
    let created = store.create_starter(&id).expect("create");
    assert!(store.create_starter(&id).is_err());
    std::fs::write(dir.path().join("workshops/.default.toml.tmp1-1"), "garbage").expect("leftover");
    assert_eq!(store.list().expect("list"), vec![id.clone()]);
    assert_eq!(store.load(&id).expect("load"), created);
    assert!(store.load(&WorkshopId("../x".into())).is_err());
    store.delete(&id).expect("delete");
    assert!(store.list().expect("list").is_empty());
}

fn command_strategy() -> impl Strategy<Value = Vec<u16>> {
    proptest::collection::vec(any::<u16>(), 1..40)
}

/// Turns a random number into one of the commands, aimed at existing ids so many are accepted.
fn pick(e: &WorkshopEngine, n: u16, step: usize) -> Command {
    let shop = e.workshop();
    let items: Vec<&ItemId> = shop.items.keys().collect();
    let slots: Vec<&SlotId> = shop.slots.iter().map(|s| &s.slot_id).collect();
    let item = |k: u16| {
        items.get(usize::from(k) % items.len().max(1)).map_or(ItemId("none".into()), |i| (*i).clone())
    };
    let slot = |k: u16| {
        slots.get(usize::from(k) % slots.len().max(1)).map_or(SlotId("none".into()), |s| (*s).clone())
    };
    let k = n / 10;
    match n % 10 {
        0 => Command::AddSlot {
            side: if k.is_multiple_of(2) { SlotSide::Left } else { SlotSide::Right },
            spec: None,
        },
        1 => Command::RemoveSlot { slot_id: slot(k) },
        2 => Command::MoveItem {
            item_id: item(k),
            to: Location::Surface {
                slot: slot(k / 3),
                x_mm: f64::from(k % 1500),
                y_mm: f64::from(k % 700),
                yaw_deg: f64::from(k % 4) * 45.0,
                stacked_on: None,
            },
        },
        3 => Command::MoveItem {
            item_id: item(k),
            to: Location::Wall {
                slot: slot(k / 3),
                column: k % 80,
                row: k % 52,
                hanger: HangerKind::default(),
            },
        },
        4 => Command::MoveItem {
            item_id: item(k),
            to: Location::Drawer {
                slot: slot(k / 3),
                drawer: (k % 4) as u8,
                x_mm: f64::from(k % 620),
                y_mm: f64::from(k % 520),
                yaw_deg: 0.0,
            },
        },
        5 => Command::DeleteItem { item_id: item(k) },
        6 => Command::RestoreItem { item_id: item(k) },
        7 => Command::PlaceOrder {
            lines: vec![OrderLine {
                catalogue_id: ["caliper_150", "endmill_3mm", "stock_wood_100", "mill_desktop_3axis"]
                    [usize::from(k % 4)]
                .into(),
                quantity: u32::from(k % 3) + 1,
            }],
            slot_id: None,
        },
        8 => Command::UnpackParcel { item_id: item(k) },
        _ => Command::SetPower { item_id: item(k + step as u16), on: k.is_multiple_of(2) },
    }
}

proptest! {
    /// Plan 20 conservation: after any command sequence every item has one valid place, nothing overlaps, and
    /// items appear or disappear only through orders and unpacking.
    #[test]
    fn conservation_over_random_sequences(numbers in command_strategy()) {
        let mut e = engine();
        for (step, n) in numbers.iter().enumerate() {
            let command = pick(&e, *n, step);
            let before_items = e.workshop().items.len();
            let is_order = matches!(command, Command::PlaceOrder { .. });
            let is_unpack = matches!(command, Command::UnpackParcel { .. });
            let is_bench = matches!(command, Command::AddSlot { .. } | Command::RemoveSlot { .. });
            let accepted = e.apply(&batch(&format!("c{step}"), vec![command]), None).is_ok();
            let after_items = e.workshop().items.len();
            if !accepted || !(is_order || is_unpack || is_bench) {
                prop_assert_eq!(before_items, after_items);
            }
            prop_assert!(invariants::check(e.workshop()).is_ok(), "{:?}", invariants::check(e.workshop()));
        }
        // Undo everything: still consistent.
        while e.undo().is_ok() {
            prop_assert!(invariants::check(e.workshop()).is_ok());
        }
    }
}

/// Unpacking a mixed order puts every item in a place the rules accept, with no two items overlapping, and
/// keeps a gap between neighbours on the surface (the plan 25 "cluster" defect).
#[test]
fn unpacking_a_mixed_order_spreads_items_legally() {
    let mut e = engine();
    let ids = [
        "caliper_150",
        "endmill_3mm",
        "endmill_flat_6_mm",
        "vise_machine_100_mm",
        "stock_aluminum_6061_block_100_x_100_x_20",
        "spool_filament_pla_1_75_mm_1_kg_white",
        "pendant_wired_pendant_whb04b_style",
        "measure_tool_micrometer_25_mm",
        "laptop_thin",
        "safety_wear_safety_glasses",
    ];
    let lines: Vec<OrderLine> =
        ids.iter().map(|id| OrderLine { catalogue_id: (*id).into(), quantity: 1 }).collect();
    let out =
        e.apply(&batch("mix", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("mix-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    assert_eq!(opened.changed.len(), ids.len());
    let shop = e.workshop();
    invariants::check(shop).expect("consistent");
    for id in &opened.changed {
        let item = &shop.items[id];
        // Moving an item onto its own place must be accepted: the place is legal.
        assert!(!matches!(item.location, Location::Trash), "{} is in the trash", item.name);
        let check = e.check(&batch(
            "legal",
            vec![Command::MoveItem { item_id: id.clone(), to: item.location.clone() }],
        ));
        assert!(check.is_ok(), "{} is somewhere illegal: {:?}", item.name, check);
    }
    // The safety glasses only allow a wall or a drawer.
    let glasses = opened
        .changed
        .iter()
        .map(|i| &shop.items[i])
        .find(|i| i.catalogue_id.starts_with("safety_wear"))
        .expect("glasses");
    assert!(
        matches!(glasses.location, Location::Wall { .. } | Location::Drawer { .. }),
        "{:?}",
        glasses.location
    );
}

#[test]
fn basket_wishlist_settings_and_rotation_are_validated() {
    use bench_workshop::model::WorkshopSettings;
    let mut engine = engine();
    let ok = batch(
        "b1",
        vec![Command::SetBasket {
            lines: vec![OrderLine { catalogue_id: "endmill_3mm".into(), quantity: 2 }],
        }],
    );
    engine.apply(&ok, None).expect("basket accepted");
    assert_eq!(engine.workshop().basket.len(), 1);
    let unknown = batch(
        "b2",
        vec![Command::SetBasket {
            lines: vec![OrderLine { catalogue_id: "nothing_here".into(), quantity: 1 }],
        }],
    );
    assert!(engine.apply(&unknown, None).is_err());
    let zero = batch(
        "b3",
        vec![Command::SetBasket {
            lines: vec![OrderLine { catalogue_id: "endmill_3mm".into(), quantity: 0 }],
        }],
    );
    assert!(engine.apply(&zero, None).is_err());
    assert_eq!(engine.workshop().basket[0].quantity, 2, "a refused batch leaves the basket alone");
    engine
        .apply(
            &batch(
                "w1",
                vec![Command::SetWishlist { ids: vec!["endmill_3mm".into(), "endmill_3mm".into()] }],
            ),
            None,
        )
        .expect("wishlist");
    assert_eq!(engine.workshop().wishlist, vec!["endmill_3mm".to_owned()]);
    let settings = WorkshopSettings { sound: false, ..WorkshopSettings::default() };
    engine.apply(&batch("s1", vec![Command::SetSettings { settings }]), None).expect("settings");
    assert!(!engine.workshop().settings.sound);
}

#[test]
fn a_big_machine_gets_its_own_table_in_the_row() {
    use bench_workshop::model::SlotKind;
    let mut e = engine();
    let before = e.workshop().slots.len();
    let changed = order(&mut e, "big", "router_1300", 1);
    let machine = e.workshop().items.get(&changed[0]).expect("machine item");
    let Location::Surface { slot, .. } = &machine.location else { panic!("machine is on a surface") };
    let stand_slot = e.workshop().slot(slot).expect("table slot");
    let SlotKind::MachineStand { machine_item, stand } = &stand_slot.kind else {
        panic!("a standalone machine stands on a table")
    };
    assert_eq!(machine_item, &machine.item_id);
    assert_eq!(e.workshop().slots.len(), before + 1);
    assert!(stand.top_height_mm >= 300.0 && stand.top_height_mm <= 1200.0);
    assert_eq!(stand.profile_mm % 10, 0);
    invariants::check(e.workshop()).expect("consistent");
    // The machine may not be moved onto a bench.
    let bench = e.workshop().slots[0].slot_id.clone();
    let err = e
        .apply(
            &batch(
                "mv",
                vec![Command::MoveItem {
                    item_id: machine.item_id.clone(),
                    to: Location::Surface {
                        slot: bench,
                        x_mm: 600.0,
                        y_mm: 250.0,
                        yaw_deg: 0.0,
                        stacked_on: None,
                    },
                }],
            ),
            None,
        )
        .expect_err("refused");
    assert_eq!(err.code, RefusalCode::LocationNotAllowed, "{err:?}");
}

#[test]
fn a_standalone_machine_arrives_on_a_pallet_in_the_aisle() {
    let mut e = engine();
    let lines = vec![OrderLine { catalogue_id: "router_1300".into(), quantity: 1 }];
    let out =
        e.apply(&batch("pal", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let parcel = e.workshop().items.get(&out.changed[0]).expect("parcel");
    assert_eq!(parcel.catalogue_id, "parcel_pallet");
    assert!(matches!(parcel.location, Location::Floor { .. }), "{:?}", parcel.location);
    e.apply(&batch("pal-open", vec![Command::UnpackParcel { item_id: parcel.item_id.clone() }]), None)
        .expect("unpack from the aisle");
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
fn devices_link_to_machines_and_a_short_cable_is_refused() {
    let mut e = engine();
    let pendant = order(&mut e, "pen", "pendant_wired_pendant_whb04b_style", 1)[0].clone();
    let mill = order(&mut e, "mill", "mill_desktop_3axis", 1)[0].clone();
    let link = |id: &str, mode, target: Option<&ItemId>| {
        batch(id, vec![Command::LinkDevice { device: pendant.clone(), target: target.cloned(), mode }])
    };
    e.apply(&link("l1", bench_workshop::model::LinkMode::Pinned, Some(&mill)), None)
        .expect("link on the same bench");
    assert_eq!(e.workshop().links.len(), 1);
    assert_eq!(e.workshop().links[0].target.as_ref(), Some(&mill));
    // Pinned without a machine, or to a non-machine, is refused.
    assert!(e.apply(&link("l2", bench_workshop::model::LinkMode::Pinned, None), None).is_err());
    assert!(e.apply(&link("l3", bench_workshop::model::LinkMode::Pinned, Some(&pendant)), None).is_err());
    // Relinking replaces; unlinking removes.
    e.apply(&link("l4", bench_workshop::model::LinkMode::Nearest, None), None).expect("nearest");
    assert_eq!(e.workshop().links.len(), 1);
    e.apply(&batch("l5", vec![Command::UnlinkDevice { device: pendant.clone() }]), None).expect("unlink");
    assert!(e.workshop().links.is_empty());
    // A wired pendant three benches away from the machine is refused.
    for i in 0..3 {
        e.apply(&batch(&format!("b{i}"), vec![Command::AddSlot { side: SlotSide::Right, spec: None }]), None)
            .expect("bench");
    }
    let far = e.workshop().slots.last().expect("slot").slot_id.clone();
    let to = Location::Surface { slot: far, x_mm: 300.0, y_mm: 250.0, yaw_deg: 0.0, stacked_on: None };
    e.apply(&batch("mv", vec![Command::MoveItem { item_id: pendant.clone(), to }]), None)
        .expect("move the pendant away");
    let err = e
        .apply(&link("l6", bench_workshop::model::LinkMode::Pinned, Some(&mill)), None)
        .expect_err("cable too short");
    assert_eq!(err.code, RefusalCode::CableTooShort, "{err:?}");
}

#[test]
fn arranging_a_drawer_packs_its_contents_without_overlap() {
    let mut e = engine();
    let mut ids = Vec::new();
    for (number, catalogue_id) in ["caliper_150", "caliper_150", "caliper_150"].iter().enumerate() {
        ids.extend(order(&mut e, &format!("o{number}"), catalogue_id, 1));
    }
    let small: Vec<_> =
        ids.iter().filter(|id| e.workshop().items[*id].catalogue_id == "caliper_150").cloned().collect();
    for (number, id) in small.iter().enumerate() {
        e.apply(
            &batch(&format!("s{number}"), vec![Command::ShiftArea { item_id: id.clone(), is_up: false }]),
            None,
        )
        .expect("into a drawer");
    }
    let (slot_id, drawer) = match &e.workshop().items[&small[0]].location {
        Location::Drawer { slot, drawer, .. } => (slot.clone(), *drawer),
        other => panic!("in a drawer, not {other:?}"),
    };
    e.apply(&batch("arrange", vec![Command::ArrangeDrawer { slot_id: slot_id.clone(), drawer }]), None)
        .expect("arranged");
    invariants::check(e.workshop()).expect("consistent after arranging");
    let again = e.apply(
        &batch("arrange2", vec![Command::ArrangeDrawer { slot_id: slot_id.clone(), drawer: 99 }]),
        None,
    );
    assert!(again.is_err(), "a drawer that does not exist is refused");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn packing_never_overlaps_or_leaves_the_drawer(sizes in proptest::collection::vec((10.0_f64..180.0, 10.0_f64..120.0), 1..9)) {
        if let Some(centres) = bench_workshop::arrange::pack(&sizes, 400.0, 300.0) {
            for (index, ((w, d), (x, y))) in sizes.iter().zip(&centres).enumerate() {
                prop_assert!(x - w / 2.0 >= -1e-9 && x + w / 2.0 <= 400.0 + 1e-9 && y - d / 2.0 >= -1e-9 && y + d / 2.0 <= 300.0 + 1e-9);
                for ((w2, d2), (x2, y2)) in sizes.iter().zip(&centres).skip(index + 1) {
                    prop_assert!((x - x2).abs() >= (w + w2) / 2.0 - 1e-9 || (y - y2).abs() >= (d + d2) / 2.0 - 1e-9);
                }
            }
        }
    }
}

#[test]
fn a_new_workbench_brings_a_name_plate_that_can_be_moved_renamed_and_deleted() {
    let mut e = engine();
    e.apply(&batch("add", vec![Command::AddSlot { side: SlotSide::Right, spec: None }]), None).expect("add");
    let plates = |e: &WorkshopEngine| -> Vec<ItemId> {
        e.workshop().items.values().filter(|i| i.catalogue_id == "name_plate").map(|i| i.item_id.clone()).collect()
    };
    let found = plates(&e);
    assert_eq!(found.len(), 2, "the starter bench and the new one each have a plate");
    let id = found[1].clone();
    assert!(matches!(e.workshop().items[&id].location, Location::Wall { .. }));
    e.apply(&batch("n", vec![Command::RenameItem { item_id: id.clone(), name: "Mill bench".into() }]), None)
        .expect("rename");
    e.apply(
        &batch("l", vec![Command::SetPlateLook { item_id: id.clone(), panel: "birch".into(), stencil: "block".into(), pen: "red".into() }]),
        None,
    )
    .expect("look");
    assert_eq!(e.workshop().items[&id].params.get("plate_pen"), Some(&ParamValue::Text("red".into())));
    let bad = Command::SetPlateLook { item_id: id.clone(), panel: "../x".into(), stencil: "block".into(), pen: "red".into() };
    assert!(e.apply(&batch("bad", vec![bad]), None).is_err(), "a look word is a short lowercase word");
    e.apply(&batch("m", vec![Command::MoveItem { item_id: id.clone(), to: Location::Wall { slot: slot_of(&e, &id), column: 2, row: 12, hanger: HangerKind::default() } }]), None)
        .expect("move");
    e.apply(&batch("d", vec![Command::DeleteItem { item_id: id.clone() }]), None).expect("delete");
    assert!(matches!(e.workshop().items[&id].location, Location::Trash));
    e.apply(&batch("r", vec![Command::RestoreItem { item_id: id.clone() }]), None).expect("restore");
    assert!(matches!(e.workshop().items[&id].location, Location::Wall { .. }));
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
fn removing_a_bench_takes_its_plate_but_not_other_items() {
    let mut e = engine();
    e.apply(&batch("add", vec![Command::AddSlot { side: SlotSide::Right, spec: None }]), None).expect("add");
    let slot = e.workshop().slots[1].slot_id.clone();
    e.apply(&batch("rm", vec![Command::RemoveSlot { slot_id: slot }]), None).expect("a bench with only its plate is empty");
    assert_eq!(e.workshop().items.values().filter(|i| i.catalogue_id == "name_plate").count(), 1);
}

#[test]
fn a_workshop_saved_before_plates_were_items_gets_one_per_bench_once() {
    let mut shop = Workshop::starter(WorkshopId("old".into()));
    shop.items.retain(|_, i| i.catalogue_id != "name_plate");
    shop.plates_given = false;
    shop.slots[0].label = "Old name".into();
    bench_workshop::plates::give_missing(&mut shop);
    let plate = shop.items.values().find(|i| i.catalogue_id == "name_plate").expect("given");
    assert_eq!(plate.name, "Old name");
    shop.items.retain(|_, i| i.catalogue_id != "name_plate");
    bench_workshop::plates::give_missing(&mut shop);
    assert!(shop.items.values().all(|i| i.catalogue_id != "name_plate"), "a deleted plate stays deleted");
}

fn slot_of(e: &WorkshopEngine, id: &ItemId) -> SlotId {
    match &e.workshop().items[id].location {
        Location::Wall { slot, .. } => slot.clone(),
        other => panic!("not on a wall: {other:?}"),
    }
}

#[path = "engine/formation.rs"]
mod formation;
