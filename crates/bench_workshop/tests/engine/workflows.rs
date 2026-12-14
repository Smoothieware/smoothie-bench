//! Engine tests for workflows: stands, tools, parcels, processes and deliveries.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
pub(super) fn a_machine_table_can_be_edited_by_hand_and_back_to_auto() {
    use bench_workshop::model::{HeightMode, SlotKind};
    let mut e = engine();
    let changed = order(&mut e, "tbl", "router_1300", 1);
    let slot = match &e.workshop().items[&changed[0]].location {
        Location::Surface { slot, .. } => slot.clone(),
        other => panic!("{other:?}"),
    };
    let edit = |id: &str, mode, height, profile| {
        batch(
            id,
            vec![Command::EditStand {
                slot_id: slot.clone(),
                mode,
                top_height_mm: height,
                profile_mm: profile,
            }],
        )
    };
    let stand_of = |e: &WorkshopEngine| match &e.workshop().slot(&slot).expect("slot").kind {
        SlotKind::MachineStand { stand, .. } => stand.clone(),
        SlotKind::Workbench(_) => panic!("table"),
    };
    let auto_height = stand_of(&e).top_height_mm;
    e.apply(&edit("e1", HeightMode::Manual, Some(600.0), Some(60)), None).expect("manual");
    let manual = stand_of(&e);
    assert_eq!(
        (manual.top_height_mm, manual.profile_mm, manual.height_mode),
        (600.0, 60, HeightMode::Manual)
    );
    assert!(e.apply(&edit("e2", HeightMode::Manual, Some(50.0), None), None).is_err());
    assert!(e.apply(&edit("e3", HeightMode::Manual, None, None), None).is_err());
    e.apply(&edit("e4", HeightMode::Auto, None, None), None).expect("auto");
    assert_eq!(stand_of(&e).top_height_mm, auto_height);
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
pub(super) fn a_laser_warns_without_extraction() {
    let mut e = engine();
    let lines = vec![OrderLine { catalogue_id: "laser_corexy_400".into(), quantity: 1 }];
    let out = e.apply(&batch("lz", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("lz-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let laser = opened.changed[0].clone();
    e.apply(&batch("p1", vec![Command::SetPower { item_id: laser.clone(), on: true }]), None)
        .expect("powers on");
    assert!(e.workshop().items[&laser]
        .state
        .warning
        .as_deref()
        .is_some_and(|w| w.contains("WKS_NO_EXTRACTION") && w.contains("goggles")));
    e.apply(&batch("p2", vec![Command::SetPower { item_id: laser.clone(), on: false }]), None)
        .expect("powers off");
    assert!(
        e.workshop().items[&laser].state.warning.is_none(),
        "the warning goes away when the laser is off"
    );
    let lines = vec![OrderLine { catalogue_id: "laser_safety_safety_goggles_445_nm".into(), quantity: 1 }];
    let out = e.apply(&batch("lg", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    e.apply(&batch("lg-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    e.apply(&batch("p3", vec![Command::SetPower { item_id: laser.clone(), on: true }]), None).expect("on");
    assert!(e.workshop().items[&laser].state.warning.as_deref().is_some_and(|w| !w.contains("goggles")));
}

#[test]
pub(super) fn a_pick_and_place_warns_without_a_compressor() {
    warns_until_a_compressor_is_owned("pick_place_scara");
}

#[test]
pub(super) fn a_tool_changer_mill_warns_without_a_compressor() {
    warns_until_a_compressor_is_owned("mill_atc_300");
}

fn warns_until_a_compressor_is_owned(machine_id: &str) {
    let mut e = engine();
    let order = |e: &mut bench_workshop::WorkshopEngine, key: &str, catalogue_id: String| {
        let lines = vec![OrderLine { catalogue_id, quantity: 1 }];
        let out =
            e.apply(&batch(key, vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
        let open = Command::UnpackParcel { item_id: out.changed[0].clone() };
        e.apply(&batch(&format!("{key}-open"), vec![open]), None).expect("unpack").changed[0].clone()
    };
    let machine = order(&mut e, "pp", machine_id.into());
    let power = |on| Command::SetPower { item_id: machine.clone(), on };
    e.apply(&batch("pp-on", vec![power(true)]), None).expect("on");
    assert!(e.workshop().items[&machine].state.warning.as_deref().is_some_and(|w| w.contains("WKS_NO_AIR")));
    e.apply(&batch("pp-off", vec![power(false)]), None).expect("off");
    let compressor = bench_workshop::catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.id.contains("compressor"))
        .expect("compressor")
        .id
        .clone();
    order(&mut e, "pc", compressor);
    e.apply(&batch("pp-on-2", vec![power(true)]), None).expect("on");
    assert!(e.workshop().items[&machine].state.warning.as_deref().is_none_or(|w| !w.contains("WKS_NO_AIR")));
}

#[test]
pub(super) fn a_looks_only_lathe_can_be_ordered_and_placed_but_has_no_power_switch() {
    let mut e = engine();
    let id = bench_workshop::catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.id.starts_with("lathe_machine"))
        .expect("lathe")
        .id
        .clone();
    let out = e
        .apply(
            &batch(
                "lt",
                vec![Command::PlaceOrder {
                    lines: vec![OrderLine { catalogue_id: id, quantity: 1 }],
                    slot_id: None,
                }],
            ),
            None,
        )
        .expect("order");
    let opened = e
        .apply(&batch("lt-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let lathe = opened
        .changed
        .iter()
        .find(|i| e.workshop().items[*i].catalogue_id.starts_with("lathe_machine"))
        .cloned()
        .expect("lathe item");
    assert!(matches!(e.workshop().items[&lathe].location, Location::Surface { .. } | Location::Floor { .. }));
    let refused = e
        .apply(&batch("lt-on", vec![Command::SetPower { item_id: lathe, on: true }]), None)
        .expect_err("no switch");
    assert_eq!(refused.code, RefusalCode::InvalidCommand);
}

#[test]
pub(super) fn a_pen_clips_into_a_plotter_holder() {
    use bench_workshop::catalogue;
    use bench_workshop::model::MachineMount;
    let pen = catalogue::entries()
        .iter()
        .find(|x| {
            x.for_sale
                && x.id.starts_with("pen")
                && x.tags.iter().any(|t| t == "pen")
                && x.kind == catalogue::EntryKind::Consumable
        })
        .expect("pen")
        .id
        .clone();
    let mut e = engine();
    let lines: Vec<OrderLine> = ["plotter_corexy_400", pen.as_str()]
        .iter()
        .map(|id| OrderLine { catalogue_id: (*id).into(), quantity: 1 })
        .collect();
    let out = e.apply(&batch("pl", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("pl-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let by = |id: &str| {
        opened.changed.iter().find(|i| e.workshop().items[*i].catalogue_id == id).cloned().expect("item")
    };
    let (plotter, pen_item) = (by("plotter_corexy_400"), by(&pen));
    let into = |m: &ItemId, tag: &str| {
        batch(
            tag,
            vec![Command::MoveItem {
                item_id: pen_item.clone(),
                to: Location::OnMachine { machine: m.clone(), mount: MachineMount::ToolMount },
            }],
        )
    };
    e.apply(&into(&plotter, "b"), None).expect("pen in the plotter holder");
}

#[test]
pub(super) fn feeders_fill_lanes_on_a_pick_and_place_machine() {
    use bench_workshop::catalogue;
    use bench_workshop::model::MachineMount;
    let feeder = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.tags.iter().any(|t| t == "feeder"))
        .expect("feeder")
        .id
        .clone();
    let mut e = engine();
    let lines: Vec<OrderLine> = vec![
        OrderLine { catalogue_id: "pick_place_scara".into(), quantity: 1 },
        OrderLine { catalogue_id: feeder.clone(), quantity: 2 },
    ];
    let out = e.apply(&batch("fd", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("fd-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let machine = opened
        .changed
        .iter()
        .find(|i| e.workshop().items[*i].catalogue_id == "pick_place_scara")
        .cloned()
        .expect("machine");
    let feeders: Vec<ItemId> =
        opened.changed.iter().filter(|i| e.workshop().items[*i].catalogue_id == feeder).cloned().collect();
    let to = |item: &ItemId, lane: u8, tag: &str| {
        batch(
            tag,
            vec![Command::MoveItem {
                item_id: item.clone(),
                to: Location::OnMachine { machine: machine.clone(), mount: MachineMount::Feeder { lane } },
            }],
        )
    };
    e.apply(&to(&feeders[0], 0, "a"), None).expect("lane 0");
    assert!(e.apply(&to(&feeders[1], 0, "b"), None).is_err(), "lane 0 is taken");
    assert!(e.apply(&to(&feeders[1], 9, "c"), None).is_err(), "no lane 9");
    e.apply(&to(&feeders[1], 1, "d"), None).expect("lane 1");
}

#[test]
pub(super) fn a_nozzle_fits_a_printer_hot_end() {
    use bench_workshop::catalogue;
    use bench_workshop::model::MachineMount;
    let nozzle = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.tags.iter().any(|t| t == "nozzle"))
        .expect("nozzle")
        .id
        .clone();
    let mut e = engine();
    let lines: Vec<OrderLine> = vec![
        OrderLine { catalogue_id: "printer_corexy_250".into(), quantity: 1 },
        OrderLine { catalogue_id: nozzle.clone(), quantity: 1 },
    ];
    let out = e.apply(&batch("nz", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("nz-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let by = |id: &str| {
        opened.changed.iter().find(|i| e.workshop().items[*i].catalogue_id == id).cloned().expect("item")
    };
    let (printer, n) = (by("printer_corexy_250"), by(&nozzle));
    let (printer2, n2) = (printer.clone(), n.clone());
    e.apply(
        &batch(
            "nz-on",
            vec![Command::MoveItem {
                item_id: n,
                to: Location::OnMachine { machine: printer, mount: MachineMount::ToolMount },
            }],
        ),
        None,
    )
    .expect("nozzle on the hot end");
    assert!(
        matches!(&e.workshop().items[&n2].location, Location::OnMachine { machine, mount: MachineMount::ToolMount } if *machine == printer2),
        "the nozzle stays on the printer's tool mount"
    );
}

#[test]
pub(super) fn an_end_mill_is_refused_on_a_printer() {
    use bench_workshop::catalogue;
    use bench_workshop::model::MachineMount;
    let tool = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.kind == catalogue::EntryKind::Tool)
        .expect("tool")
        .id
        .clone();
    let mut e = engine();
    let lines: Vec<OrderLine> = vec![
        OrderLine { catalogue_id: "printer_corexy_250".into(), quantity: 1 },
        OrderLine { catalogue_id: tool.clone(), quantity: 1 },
    ];
    let out = e.apply(&batch("em", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("em-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let by = |id: &str| {
        opened.changed.iter().find(|i| e.workshop().items[*i].catalogue_id == id).cloned().expect("item")
    };
    let refused = e
        .apply(
            &batch(
                "em-on",
                vec![Command::MoveItem {
                    item_id: by(&tool),
                    to: Location::OnMachine {
                        machine: by("printer_corexy_250"),
                        mount: MachineMount::ToolMount,
                    },
                }],
            ),
            None,
        )
        .expect_err("refused");
    assert!(refused.message.contains("no spindle"));
}

#[test]
pub(super) fn ordering_a_kit_delivers_its_parts() {
    use bench_workshop::catalogue;
    let kit = catalogue::entries().iter().find(|x| x.for_sale && !x.bundle.is_empty()).expect("kit");
    let mut e = engine();
    let out = e
        .apply(
            &batch(
                "kit",
                vec![Command::PlaceOrder {
                    lines: vec![OrderLine { catalogue_id: kit.id.clone(), quantity: 1 }],
                    slot_id: None,
                }],
            ),
            None,
        )
        .expect("order");
    let parcel = &e.workshop().items[&out.changed[0]];
    let expected: u32 = kit.bundle.iter().map(|b| b.quantity).sum();
    assert_eq!(parcel.state.parcel_contents.len() as u32, expected);
    assert!(!parcel.state.parcel_contents.contains(&kit.id), "the kit itself is not an item");
}

#[test]
pub(super) fn every_kit_can_be_ordered_and_unpacked_on_a_standard_bench() {
    use bench_workshop::catalogue;
    for kit in catalogue::entries().iter().filter(|x| x.for_sale && !x.bundle.is_empty()) {
        let mut e = engine();
        let out = e
            .apply(
                &batch(
                    "k",
                    vec![Command::PlaceOrder {
                        lines: vec![OrderLine { catalogue_id: kit.id.clone(), quantity: 1 }],
                        slot_id: None,
                    }],
                ),
                None,
            )
            .unwrap_or_else(|r| panic!("{}: {r:?}", kit.id));
        let mut ordered = e.workshop().items[&out.changed[0]].state.parcel_contents.clone();
        let mut listed: Vec<String> =
            kit.bundle.iter().flat_map(|b| std::iter::repeat_n(b.id.clone(), b.quantity as usize)).collect();
        ordered.sort();
        listed.sort();
        assert_eq!(ordered, listed, "{} parcel contents", kit.id);
        e.apply(&batch("k-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
            .unwrap_or_else(|r| panic!("unpack {}: {r:?}", kit.id));
        invariants::check(e.workshop()).expect("consistent");
    }
}

#[test]
pub(super) fn parcels_go_to_the_floor_when_the_bench_is_full() {
    let mut e = engine();
    for n in 0..6 {
        let id = format!("full{n}");
        e.apply(
            &batch(
                &id,
                vec![Command::PlaceOrder {
                    lines: vec![OrderLine { catalogue_id: "mill_desktop_3axis".into(), quantity: 1 }],
                    slot_id: None,
                }],
            ),
            None,
        )
        .unwrap_or_else(|r| panic!("order {n}: {r:?}"));
        invariants::check(e.workshop()).expect("consistent");
    }
    assert!(e.workshop().items.values().any(|i| matches!(i.location, Location::Floor { .. })));
}

#[test]
pub(super) fn a_floor_parcel_opens_onto_a_workbench_even_when_a_machine_table_is_rightmost() {
    let mut e = engine();
    let order = |e: &mut WorkshopEngine, id: &str, what: &str| {
        e.apply(
            &batch(
                id,
                vec![Command::PlaceOrder {
                    lines: vec![OrderLine { catalogue_id: what.into(), quantity: 1 }],
                    slot_id: None,
                }],
            ),
            None,
        )
        .expect("order")
        .changed[0]
            .clone()
    };
    let laser = order(&mut e, "a", "laser_corexy_400");
    let printer = order(&mut e, "b", "printer_corexy_250");
    e.apply(&batch("c", vec![Command::UnpackParcel { item_id: laser }]), None).expect("laser");
    e.apply(&batch("d", vec![Command::UnpackParcel { item_id: printer }]), None).expect("printer");
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
pub(super) fn benches_can_be_reordered_and_the_ends_refuse() {
    use bench_workshop::command::SlotSide;
    let mut e = engine();
    e.apply(&batch("add", vec![Command::AddSlot { side: SlotSide::Right, spec: None }]), None).expect("add");
    let first = e.workshop().slots[0].slot_id.clone();
    e.apply(&batch("mv", vec![Command::MoveSlot { slot_id: first.clone(), side: SlotSide::Right }]), None)
        .expect("move");
    assert_eq!(e.workshop().slots[1].slot_id, first);
    let refused = e
        .apply(&batch("mv2", vec![Command::MoveSlot { slot_id: first.clone(), side: SlotSide::Right }]), None)
        .expect_err("end");
    assert!(refused.message.contains("end of the row"));
    e.undo().expect("undo");
    assert_eq!(e.workshop().slots[0].slot_id, first);
}

#[test]
pub(super) fn a_spoilboard_allows_screwing_and_with_a_pump_vacuum_holding() {
    use bench_workshop::catalogue;
    use bench_workshop::model::{Hold, MachineMount};
    let find = |f: &dyn Fn(&catalogue::ShopEntry) -> bool| {
        catalogue::entries().iter().find(|x| x.for_sale && f(x)).expect("entry").id.clone()
    };
    let board = find(&|x| x.compat.iter().any(|c| c == "holding:screw"));
    let pump = find(&|x| x.tags.iter().any(|t| t == "pump") && x.tags.iter().any(|t| t == "vacuum"));
    let stock =
        find(&|x| x.kind == catalogue::EntryKind::Stock && x.allowed.machine && x.size_mm[0] <= 120.0);
    let mut e = engine();
    let mut ids = Vec::new();
    for (n, what) in ["router_1300", board.as_str(), stock.as_str(), pump.as_str()].iter().enumerate() {
        let what = if n == 0 {
            find(&|x| x.machine.as_ref().is_some_and(|m| m.template == "mill_3axis_300"))
        } else {
            (*what).to_string()
        };
        let parcel = e
            .apply(
                &batch(
                    &format!("o{n}"),
                    vec![Command::PlaceOrder {
                        lines: vec![OrderLine { catalogue_id: what.clone(), quantity: 1 }],
                        slot_id: None,
                    }],
                ),
                None,
            )
            .expect("order")
            .changed[0]
            .clone();
        let opened = e
            .apply(&batch(&format!("u{n}"), vec![Command::UnpackParcel { item_id: parcel }]), None)
            .expect("unpack");
        ids.push(opened.changed[0].clone());
    }
    let on = || Location::OnMachine {
        machine: ids[0].clone(),
        mount: MachineMount::WorkArea { x_mm: 0.0, y_mm: 0.0, yaw_deg: 0.0 },
    };
    let hold = |e: &mut WorkshopEngine, n: &str, hold: Hold| {
        e.apply(&batch(n, vec![Command::SetHold { item_id: ids[2].clone(), hold }]), None)
    };
    e.apply(&batch("s", vec![Command::MoveItem { item_id: ids[2].clone(), to: on() }]), None).expect("stock");
    assert!(hold(&mut e, "h1", Hold::Screwed).expect_err("no board").message.contains("spoilboard"));
    e.apply(&batch("b", vec![Command::MoveItem { item_id: ids[1].clone(), to: on() }]), None).expect("board");
    hold(&mut e, "h2", Hold::Screwed).expect("screwed");
    hold(&mut e, "h3", Hold::Vacuum).expect("vacuum with pump");
    assert!(hold(&mut e, "h4", Hold::Chucked).expect_err("chuck").message.contains("lathe"));
}

#[test]
pub(super) fn a_workshop_read_back_after_a_restart_shows_machines_off() {
    let mut e = engine();
    let parcel = e
        .apply(
            &batch(
                "o",
                vec![Command::PlaceOrder {
                    lines: vec![OrderLine { catalogue_id: "laser_corexy_400".into(), quantity: 1 }],
                    slot_id: None,
                }],
            ),
            None,
        )
        .expect("order")
        .changed[0]
        .clone();
    let laser =
        e.apply(&batch("u", vec![Command::UnpackParcel { item_id: parcel }]), None).expect("unpack").changed
            [0]
        .clone();
    e.apply(&batch("p", vec![Command::SetPower { item_id: laser.clone(), on: true }]), None).expect("power");
    let mut back = WorkshopEngine::new(e.workshop().clone());
    back.power_off_after_restart();
    assert!(!back.workshop().items[&laser].state.powered);
    assert!(back.workshop().items[&laser].state.warning.is_none());
    assert!(back.workshop().revision > e.workshop().revision);
    invariants::check(back.workshop()).expect("consistent");
}

#[test]
pub(super) fn a_finished_print_becomes_a_part_item_beside_the_printer() {
    let mut e = engine();
    let parcel = order(&mut e, "pr", "printer_corexy_250", 1);
    let opened = e
        .apply(&batch("pr-open", vec![Command::UnpackParcel { item_id: parcel[0].clone() }]), None)
        .expect("unpack");
    let printer = opened
        .changed
        .iter()
        .find(|i| e.workshop().items[*i].catalogue_id == "printer_corexy_250")
        .cloned()
        .expect("printer");
    let add = |size_mm| Command::AddPrint {
        machine: printer.clone(),
        size_mm,
        corner_mm: [100.0, 100.0, 0.0],
        material: "pla".into(),
    };
    assert!(
        e.apply(&batch("empty", vec![add([0.0, 1.0, 1.0])]), None).is_err(),
        "an empty plate gives no part"
    );
    let made = e.apply(&batch("made", vec![add([40.0, 1.0, 0.3])]), None).expect("part");
    let part = &e.workshop().items[&made.changed[0]];
    assert_eq!((part.name.as_str(), part.size_mm), ("Printed PLA part", Some([40.0, 1.0, 0.3])));
    assert!(matches!(part.location, Location::Surface { .. }));
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
pub(super) fn a_pick_and_place_takes_its_own_nozzle_and_a_board() {
    use bench_workshop::model::MachineMount;
    let mut e = engine();
    let wanted = ["pick_place_scara", "pnp_nozzle_nozzle_503", "pnp_board_bare_board_100_x_80"];
    let ids: Vec<String> = wanted
        .iter()
        .map(|w| bench_workshop::catalogue::entries().iter().find(|x| x.id == *w).expect(w).id.clone())
        .collect();
    let lines: Vec<OrderLine> =
        ids.iter().map(|id| OrderLine { catalogue_id: id.clone(), quantity: 1 }).collect();
    let out = e.apply(&batch("pp", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let opened = e
        .apply(&batch("pp-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
        .expect("unpack");
    let by = |id: &str| {
        opened.changed.iter().find(|i| e.workshop().items[*i].catalogue_id == id).cloned().expect("item")
    };
    let (machine, nozzle, board) = (by(&ids[0]), by(&ids[1]), by(&ids[2]));
    let on = |item: &ItemId, mount: MachineMount, tag: &str| {
        batch(
            tag,
            vec![Command::MoveItem {
                item_id: item.clone(),
                to: Location::OnMachine { machine: machine.clone(), mount },
            }],
        )
    };
    e.apply(&on(&nozzle, MachineMount::ToolMount, "n"), None).expect("nozzle on the head");
    e.apply(&on(&board, MachineMount::WorkArea { x_mm: 100.0, y_mm: 80.0, yaw_deg: 0.0 }, "b"), None)
        .expect("board on the table");
}

#[test]
pub(super) fn sorting_puts_loose_tools_away_and_leaves_machines_and_undoes() {
    let mut e = engine();
    let tools = order(&mut e, "t", "caliper_150", 3);
    let machine = order(&mut e, "m", "mill_desktop_3axis", 1);
    let slot_id = e.workshop().slots[0].slot_id.clone();
    let before = e.workshop().items[&machine[0]].location.clone();
    let out = e.apply(&batch("sort", vec![Command::SortIntoStorage { slot_id }]), None).expect("sort");
    for tool in &tools {
        assert!(out.changed.contains(tool));
        assert!(matches!(e.workshop().items[tool].location, Location::Wall { .. } | Location::Drawer { .. }));
    }
    assert_eq!(e.workshop().items[&machine[0]].location, before);
    invariants::check(e.workshop()).expect("consistent");
    e.undo().expect("undo");
    assert!(tools.iter().all(|tool| matches!(e.workshop().items[tool].location, Location::Surface { .. })));
}

#[test]
pub(super) fn a_wizard_design_is_delivered_with_its_definition_and_only_once() {
    let mut engine = engine();
    let mut n = 0;
    let mut one = |engine: &mut WorkshopEngine, command: Command| {
        n += 1;
        engine.apply(&batch(&format!("d{n}"), vec![command]), None)
    };
    let order = |machine: &str, size| Command::OrderDesign {
        machine_id: machine.into(),
        name: "My mill".into(),
        family: DesignFamily::Mill,
        footprint_mm: size,
        slot_id: None,
    };
    let parcel = one(&mut engine, order("mine", [450.0, 450.0, 300.0])).expect("ordered").changed[0].clone();
    assert!(one(&mut engine, order("mine", [450.0, 450.0, 300.0])).is_err(), "a design arrives once");
    assert!(one(&mut engine, order("huge", [3000.0, 1000.0, 300.0])).is_err());
    let unpacked = one(&mut engine, Command::UnpackParcel { item_id: parcel }).expect("unpacked").changed;
    let item = &engine.workshop().items[&unpacked[0]];
    assert_eq!(item.name, "My mill");
    assert!(matches!(&item.kind, ItemKind::Machine { machine_id: Some(id), .. } if id == "mine"));
    let big = one(&mut engine, order("big", [1500.0, 1000.0, 300.0])).expect("ordered").changed[0].clone();
    let unpacked = one(&mut engine, Command::UnpackParcel { item_id: big }).expect("unpacked").changed;
    assert!(engine.workshop().slots.iter().any(|slot| matches!(&slot.kind, SlotKind::MachineStand { machine_item, .. } if machine_item == &unpacked[0])), "a big design gets a table");
}
