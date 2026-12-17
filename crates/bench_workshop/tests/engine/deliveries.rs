//! Engine tests for deliveries: kits, parcels and benches.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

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
