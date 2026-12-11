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
        find(&|x| x.material.as_deref().is_some_and(|m| m.starts_with("aluminum")) && x.allowed.machine);
    let steel = find(&|x| x.material.as_deref().is_some_and(|m| m.starts_with("steel")) && x.allowed.machine);
    let vise = find(&|x| x.compat.iter().any(|c| c == "holding:vise") && x.allowed.machine);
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
