//! Things resting on things: no crossing, piles carried along, falls when the support leaves.
use bench_workshop::command::Command;
use bench_workshop::gravity::base_mm;
use bench_workshop::invariants;
use bench_workshop::model::{ItemId, Location, SlotId};
use bench_workshop::refusal::RefusalCode;
use bench_workshop::WorkshopEngine;

use super::{batch, engine, order};

fn surface(slot: &SlotId, x_mm: f64, y_mm: f64, on: Option<&ItemId>) -> Location {
    Location::Surface { slot: slot.clone(), x_mm, y_mm, yaw_deg: 0.0, stacked_on: on.cloned() }
}

fn place(e: &mut WorkshopEngine, name: &str, id: &ItemId, to: Location) -> Result<(), RefusalCode> {
    let command = Command::MoveItem { item_id: id.clone(), to };
    e.apply(&batch(name, vec![command]), None).map(|_| ()).map_err(|refusal| refusal.code)
}

fn at(e: &WorkshopEngine, id: &ItemId) -> (f64, f64, Option<ItemId>) {
    match &e.workshop().items[id].location {
        Location::Surface { x_mm, y_mm, stacked_on, .. } => (*x_mm, *y_mm, stacked_on.clone()),
        other => panic!("on the bench, not {other:?}"),
    }
}

/// Two calipers, the second lying on the first at the left of an otherwise clear bench top.
fn pile() -> (WorkshopEngine, SlotId, ItemId, ItemId) {
    let mut e = engine();
    let ids = order(&mut e, "o1", "caliper_150", 2);
    let slot = e.workshop().slots[0].slot_id.clone();
    let (base, top) = (ids[0].clone(), ids[1].clone());
    // The starter laptop is in the way of the places used here.
    let laptop =
        e.workshop().items.values().find(|i| i.catalogue_id == "laptop").expect("laptop").item_id.clone();
    e.apply(&batch("lap", vec![Command::DeleteItem { item_id: laptop }]), None).expect("laptop away");
    place(&mut e, "b", &base, surface(&slot, 200.0, 150.0, None)).expect("base");
    place(&mut e, "t", &top, surface(&slot, 210.0, 150.0, Some(&base))).expect("on it");
    (e, slot, base, top)
}

#[test]
fn a_thing_may_lie_on_another_but_never_cross_it() {
    let (mut e, slot, base, top) = pile();
    assert!(base_mm(e.workshop(), &top) > 0.0);
    assert_eq!(place(&mut e, "x", &top, surface(&slot, 210.0, 150.0, None)), Err(RefusalCode::NoRoom));
    // Nothing under the footprint, so it cannot lie on it.
    let far = surface(&slot, 700.0, 150.0, Some(&base));
    assert_eq!(place(&mut e, "y", &top, far), Err(RefusalCode::NoRoom));
    // The base cannot go onto its own rider.
    let loop_to = surface(&slot, 200.0, 150.0, Some(&top));
    assert_eq!(place(&mut e, "z", &base, loop_to), Err(RefusalCode::NoRoom));
    invariants::check(e.workshop()).expect("consistent");
}

#[test]
fn a_moved_base_takes_its_pile_along() {
    let (mut e, slot, base, top) = pile();
    place(&mut e, "m", &base, surface(&slot, 450.0, 300.0, None)).expect("moved");
    assert_eq!(at(&e, &top), (460.0, 300.0, Some(base.clone())));
    // A quarter turn of the base swings what lies on it from its right to its front.
    let turn = Command::RotateItem { item_id: base.clone(), yaw_deg: 90.0 };
    e.apply(&batch("r", vec![turn]), None).expect("turned");
    let (x, y, _) = at(&e, &top);
    assert!((x - 450.0).abs() < 1e-6 && (y - 290.0).abs() < 1e-6, "{x} {y}");
}

#[test]
fn a_thing_falls_when_its_support_leaves() {
    let (mut e, slot, base, top) = pile();
    e.apply(&batch("d", vec![Command::DeleteItem { item_id: base.clone() }]), None).expect("deleted");
    assert_eq!(at(&e, &top), (210.0, 150.0, None));
    e.undo().expect("undo");
    assert_eq!(at(&e, &top).2, Some(base.clone()));
    let drawer = Location::Drawer { slot, drawer: 0, x_mm: 150.0, y_mm: 150.0, yaw_deg: 0.0 };
    place(&mut e, "w", &base, drawer).expect("put in a drawer");
    assert_eq!(at(&e, &top), (210.0, 150.0, None));
}
