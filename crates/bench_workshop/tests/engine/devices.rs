//! Engine tests for stock, spools and pendant batteries.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
fn stock_tools_and_holds_follow_the_work_area_rules() {
    use bench_workshop::catalogue;
    use bench_workshop::model::{Hold, MachineMount};
    let find = |pred: &dyn Fn(&catalogue::ShopEntry) -> bool| {
        catalogue::entries().iter().find(|x| x.for_sale && pred(x)).map(|x| x.id.clone()).expect("entry")
    };
    let alu =
        find(&|x| x.material.as_deref().is_some_and(|m| m.starts_with("aluminum")) && x.allowed.machine && x.size_mm[0].min(x.size_mm[1]) <= 100.0);
    let steel = find(&|x| x.material.as_deref().is_some_and(|m| m.starts_with("steel")) && x.allowed.machine);
    let vise = find(&|x| x.id == "vise_machine_100_mm" && x.allowed.machine);
    let tool = find(&|x| x.kind == catalogue::EntryKind::Tool && x.compat.iter().any(|c| c == "collet:er11"));
    let mut e = engine();
    // One order for everything, so there is one parcel and one unpacking.
    let lines: Vec<OrderLine> =
        ["mill_desktop_3axis", alu.as_str(), steel.as_str(), vise.as_str(), tool.as_str()]
            .iter()
            .map(|id| OrderLine { catalogue_id: (*id).into(), quantity: 1 })
            .collect();
    let out =
        e.apply(&batch("big", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("big-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let by = |id: &str| {
        opened.changed.iter().find(|i| e.workshop().items[*i].catalogue_id == id).cloned().expect("item")
    };
    let (mill, a, s, v, t) = (by("mill_desktop_3axis"), by(&alu), by(&steel), by(&vise), by(&tool));
    let work = |m: &ItemId| Location::OnMachine {
        machine: m.clone(),
        mount: MachineMount::WorkArea { x_mm: 100.0, y_mm: 100.0, yaw_deg: 0.0 },
    };
    let mv = |id: &str, item: &ItemId, to: Location| {
        batch(id, vec![Command::MoveItem { item_id: item.clone(), to }])
    };
    e.apply(&mv("p1", &a, work(&mill)), None).expect("stock on the table");
    assert_eq!(e.workshop().items[&a].state.hold, Hold::Glued, "autoglue holds stock put on the table");
    assert_eq!(
        e.apply(&mv("p2", &s, work(&mill)), None).expect_err("second stock").code,
        RefusalCode::NoRoom
    );
    assert!(e.apply(&mv("p3", &t, work(&mill)), None).is_err(), "a tool is not stock");
    e.apply(
        &mv("p4", &t, Location::OnMachine { machine: mill.clone(), mount: MachineMount::ToolMount }),
        None,
    )
    .expect("tool in the spindle");
    let hold = |id: &str, item: &ItemId, h: Hold| {
        batch(id, vec![Command::SetHold { item_id: item.clone(), hold: h }])
    };
    assert!(e.apply(&hold("h1", &a, Hold::Vised), None).is_err(), "no vise on the table yet");
    e.apply(&mv("p5", &v, work(&mill)), None).expect("vise on the table");
    e.apply(&hold("h2", &a, Hold::Vised), None).expect("vised");
    assert!(e.apply(&hold("h3", &a, Hold::Magnetic), None).is_err(), "aluminium is not magnetic");
    assert!(e.apply(&hold("h4", &a, Hold::Chucked), None).is_err());
    let nudge = |id: &str, item: &ItemId, x: f64, turn: f64| {
        let step = TablePlacement { shift_x_mm: x, shift_y_mm: 0.0, turn_deg: turn };
        batch(id, vec![Command::NudgeOnTable { item_id: item.clone(), step }])
    };
    e.apply(&nudge("n1", &a, 10.0, 270.0), None).expect("nudged");
    e.apply(&nudge("n2", &a, -2.5, 105.0), None).expect("nudged again");
    let placed = e.workshop().items[&a].state.table_placement.expect("remembered");
    assert_eq!((placed.shift_x_mm, placed.turn_deg), (7.5, 15.0), "steps add up and turns wrap");
    assert!(e.apply(&nudge("n3", &a, f64::NAN, 0.0), None).is_err());
    assert!(e.apply(&nudge("n5", &a, 5_000.0, 0.0), None).is_err(), "off the machine");
    assert!(e.apply(&nudge("n4", &t, 1.0, 0.0), None).is_err(), "a fitted tool is not on the work area");
    e.apply(&batch("p6", vec![Command::TakeOff { item_id: a.clone() }]), None).expect("taken off");
    assert!(e.workshop().items[&a].state.table_placement.is_none(), "a nudge ends off the table");
    assert!(!matches!(e.workshop().items[&a].location, Location::OnMachine { .. }));
    assert_eq!(e.workshop().items[&a].state.hold, Hold::Resting, "a hold resets off the table");
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
fn a_spool_fits_a_printer_only_when_the_diameter_matches() {
    use bench_workshop::catalogue;
    use bench_workshop::model::MachineMount;
    let printer = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.id.starts_with("printer_corexy"))
        .expect("printer")
        .id
        .clone();
    let spool = |key: &str| {
        catalogue::entries()
            .iter()
            .find(|x| {
                x.for_sale && x.compat.iter().any(|c| c == key) && x.kind == catalogue::EntryKind::Consumable
            })
            .map(|x| x.id.clone())
            .expect("spool")
    };
    let (good, bad) = (spool("spool:1.75"), spool("spool:2.85"));
    let mut e = engine();
    let lines: Vec<OrderLine> = [printer.as_str(), good.as_str(), bad.as_str()]
        .iter()
        .map(|id| OrderLine { catalogue_id: (*id).into(), quantity: 1 })
        .collect();
    let out = e.apply(&batch("sp", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("sp-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let by = |id: &str| {
        opened.changed.iter().find(|i| e.workshop().items[*i].catalogue_id == id).cloned().expect("item")
    };
    let (p, g, b) = (by(&printer), by(&good), by(&bad));
    let on = |item: &ItemId| {
        batch(
            &format!("on-{item}"),
            vec![Command::MoveItem {
                item_id: item.clone(),
                to: Location::OnMachine { machine: p.clone(), mount: MachineMount::Spool },
            }],
        )
    };
    assert!(e.apply(&on(&b), None).is_err(), "2.85 mm does not fit a 1.75 mm printer");
    e.apply(&on(&g), None).expect("1.75 mm spool fits");
}

#[test]
fn a_wireless_battery_drains_is_replaced_and_stays_out_of_undo() {
    let mut e = engine();
    let wireless = bench_workshop::catalogue::entries()
        .iter()
        .find(|entry| {
            entry.kind == bench_workshop::catalogue::EntryKind::Pendant
                && entry.compat.iter().any(|c| c == "link:wireless")
        })
        .expect("a wireless pendant is sold");
    let id = order(&mut e, "o1", &wireless.id, 1)[0].clone();
    assert_eq!(e.workshop().items[&id].state.battery, Some(1.0));
    let set = |e: &mut WorkshopEngine, n: &str, level: f64| {
        e.apply(&batch(n, vec![Command::SetBattery { item_id: id.clone(), level }]), None).expect("battery");
        e.workshop().items[&id].state.battery
    };
    assert_eq!(set(&mut e, "b1", 0.25), Some(0.25));
    assert_eq!(set(&mut e, "b2", -3.0), Some(0.0));
    // Undo takes back the order or its unpacking, not the drain.
    e.undo().expect("something to undo");
    assert!(e.workshop().items.get(&id).is_none_or(|item| item.state.battery != Some(0.25)));
    let mill = order(&mut e, "o2", "mill_desktop_3axis", 1)[0].clone();
    let refused = e.apply(&batch("b3", vec![Command::SetBattery { item_id: mill, level: 1.0 }]), None);
    assert!(refused.is_err(), "a mill has no battery");
}

#[test]
pub(super) fn stock_in_a_vise_warns_until_the_vise_is_tightened() {
    use bench_workshop::model::{Hold, MachineMount};
    let mut e = engine();
    let one = |e: &mut WorkshopEngine, key: &str, id: &str| order(e, key, id, 1)[0].clone();
    let mill = one(&mut e, "m", "mill_desktop_3axis");
    let stock = one(&mut e, "s", "stock_aluminum_6061_block_100_x_100_x_20");
    let vise = one(&mut e, "v", "vise_machine_100_mm");
    let work = Location::OnMachine {
        machine: mill.clone(),
        mount: MachineMount::WorkArea { x_mm: 100.0, y_mm: 100.0, yaw_deg: 0.0 },
    };
    let apply = |e: &mut WorkshopEngine, key: &str, command: Command| e.apply(&batch(key, vec![command]), None).expect(key);
    apply(&mut e, "vise-on", Command::MoveItem { item_id: vise, to: work.clone() });
    apply(&mut e, "stock-on", Command::MoveItem { item_id: stock.clone(), to: work });
    apply(&mut e, "vised", Command::SetHold { item_id: stock.clone(), hold: Hold::Vised });
    assert!(!e.workshop().items[&stock].state.tight, "a new hold starts loose");
    apply(&mut e, "power", Command::SetPower { item_id: mill.clone(), on: true });
    let warning = |e: &WorkshopEngine| e.workshop().items[&mill].state.warning.clone().unwrap_or_default();
    assert!(warning(&e).contains("WKS_LOOSE_WORK"), "{}", warning(&e));
    apply(&mut e, "tight", Command::SetTight { item_id: stock.clone(), tight: true });
    assert!(!warning(&e).contains("WKS_LOOSE_WORK"), "{}", warning(&e));
    apply(&mut e, "loose", Command::SetTight { item_id: stock.clone(), tight: false });
    assert!(warning(&e).contains("WKS_LOOSE_WORK"));
    apply(&mut e, "tight-2", Command::SetTight { item_id: stock.clone(), tight: true });
    apply(&mut e, "reheld", Command::SetHold { item_id: stock.clone(), hold: Hold::Vised });
    assert!(e.workshop().items[&stock].state.tight, "holding it the same way again keeps it tight");
    apply(&mut e, "resting", Command::SetHold { item_id: stock, hold: Hold::Resting });
    assert!(!warning(&e).contains("WKS_LOOSE_WORK"), "loose stock lying on the table needs no knob");
}

#[test]
pub(super) fn a_vise_refuses_stock_wider_than_its_jaws() {
    use bench_workshop::catalogue;
    use bench_workshop::model::{Hold, MachineMount};
    let mut e = engine();
    let wide = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.kind == catalogue::EntryKind::Stock && (101.0..=250.0).contains(&x.size_mm[0].min(x.size_mm[1])))
        .map(|x| x.id.clone())
        .expect("a stock entry wider than a 100 mm vise and small enough for a mill");
    let one = |e: &mut WorkshopEngine, key: &str, id: &str| order(e, key, id, 1)[0].clone();
    let mill = one(&mut e, "m", "mill_desktop_3axis");
    let vise = one(&mut e, "v", "vise_machine_100_mm");
    let slab = one(&mut e, "w", &wide);
    let block = one(&mut e, "b", "stock_aluminum_6061_block_100_x_100_x_20");
    let work = |x: f64| Location::OnMachine {
        machine: mill.clone(),
        mount: MachineMount::WorkArea { x_mm: x, y_mm: 100.0, yaw_deg: 0.0 },
    };
    let go = |e: &mut WorkshopEngine, key: &str, command: Command| e.apply(&batch(key, vec![command]), None);
    go(&mut e, "vise-on", Command::MoveItem { item_id: vise, to: work(100.0) }).expect("vise on");
    let slab_id = slab.clone();
    go(&mut e, "slab-on", Command::MoveItem { item_id: slab.clone(), to: work(100.0) }).expect("slab on");
    let refused = go(&mut e, "slab-vised", Command::SetHold { item_id: slab, hold: Hold::Vised }).expect_err("too wide");
    assert!(refused.message.contains("between the jaws"), "{}", refused.message);
    // A 100 mm block does fit: it takes the slab's place.
    go(&mut e, "slab-off", Command::TakeOff { item_id: slab_id }).expect("slab off");
    go(&mut e, "block-on", Command::MoveItem { item_id: block.clone(), to: work(100.0) }).expect("block on");
    go(&mut e, "block-vised", Command::SetHold { item_id: block, hold: Hold::Vised }).expect("fits");
}

#[test]
pub(super) fn a_spindle_refuses_a_cutter_for_another_collet_size() {
    use bench_workshop::catalogue;
    use bench_workshop::model::MachineMount;
    let mut e = engine();
    let router_bit = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.compat.iter().any(|c| c == "collet:er12"))
        .map(|x| x.id.clone())
        .expect("a cutter for an ER12 collet");
    let mill = order(&mut e, "m", "mill_desktop_3axis", 1)[0].clone();
    let bit = order(&mut e, "b", &router_bit, 1)[0].clone();
    let refused = e
        .apply(&batch("bit-on", vec![Command::MoveItem { item_id: bit, to: Location::OnMachine { machine: mill.clone(), mount: MachineMount::ToolMount } }]), None)
        .expect_err("wrong collet");
    assert!(refused.to_string().contains("ER12 collet") && refused.to_string().contains("ER11"), "{refused}");
    let good = order(&mut e, "g", "endmill_3mm", 1)[0].clone();
    e.apply(&batch("good-on", vec![Command::MoveItem { item_id: good, to: Location::OnMachine { machine: mill, mount: MachineMount::ToolMount } }]), None)
        .expect("an ER11 end mill fits");
}
