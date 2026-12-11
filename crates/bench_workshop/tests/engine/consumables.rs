//! Engine tests for things that are used up.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::fittings::one;
use super::*;

#[test]
pub(super) fn glue_is_used_up_and_then_refused() {
    use bench_workshop::{
        catalogue,
        model::{Hold, MachineMount},
    };
    let stock = catalogue::entries()
        .iter()
        .find(|x| x.kind == catalogue::EntryKind::Stock && x.for_sale && x.size_mm[0] <= 120.0)
        .expect("stock")
        .id
        .clone();
    let mut e = engine();
    let mut ids = Vec::new();
    for (n, what) in [stock.as_str(), "adhesive_glue_stick", "mill_desktop_3axis", "solvent_release_solvent"]
        .into_iter()
        .enumerate()
    {
        let lines = vec![OrderLine { catalogue_id: what.into(), quantity: 1 }];
        let ordered = e
            .apply(&batch(&format!("o{n}"), vec![Command::PlaceOrder { lines, slot_id: None }]), None)
            .expect("order");
        let opened = e
            .apply(
                &batch(&format!("u{n}"), vec![Command::UnpackParcel { item_id: ordered.changed[0].clone() }]),
                None,
            )
            .expect("unpack");
        ids.push(opened.changed[0].clone());
    }
    let to = Location::OnMachine {
        machine: ids[2].clone(),
        mount: MachineMount::WorkArea { x_mm: 0.0, y_mm: 0.0, yaw_deg: 0.0 },
    };
    e.apply(&batch("s", vec![Command::MoveItem { item_id: ids[0].clone(), to }]), None).expect("on the mill");
    // Landing glued takes one application from the owned tube.
    assert_eq!(e.workshop().items[&ids[1]].state.remaining, Some(19.0));
    // The default setting glues stock as it lands, so start from a released part.
    e.apply(&batch("f", vec![Command::SetHold { item_id: ids[0].clone(), hold: Hold::Resting }]), None)
        .expect("released");
    // Releasing a glued part takes one application of solvent.
    assert_eq!(e.workshop().items[&ids[3]].state.remaining, Some(29.0));
    let hold = |e: &mut WorkshopEngine, n: String, hold: Hold| {
        e.apply(&batch(&n, vec![Command::SetHold { item_id: ids[0].clone(), hold }]), None)
    };
    for n in 0..19 {
        hold(&mut e, format!("g{n}"), Hold::Glued).expect("glued");
        hold(&mut e, format!("r{n}"), Hold::Resting).expect("released");
    }
    assert_eq!(e.workshop().items[&ids[1]].state.remaining, Some(0.0));
    assert!(hold(&mut e, "last".into(), Hold::Glued).expect_err("empty").message.contains("used up"));
}

#[test]
fn a_tightened_item_comes_loose_when_it_is_moved() {
    let mut e = engine();
    let lines = vec![OrderLine { catalogue_id: "mill_desktop_3axis".into(), quantity: 1 }];
    let ordered =
        e.apply(&batch("o", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
    let item = e
        .apply(&batch("u", vec![Command::UnpackParcel { item_id: ordered.changed[0].clone() }]), None)
        .expect("unpack")
        .changed[0]
        .clone();
    e.apply(&batch("t", vec![Command::SetTight { item_id: item.clone(), tight: true }]), None)
        .expect("tighten");
    assert!(e.workshop().items[&item].state.tight);
    let to = e.workshop().items[&item].location.clone();
    e.apply(&batch("m", vec![Command::MoveItem { item_id: item.clone(), to }]), None).expect("move");
    assert!(!e.workshop().items[&item].state.tight);
}

#[test]
fn a_coolant_tank_is_filled_from_an_owned_concentrate() {
    let mut e = engine();
    let tank = one(&mut e, "t", "coolant_gear_flood_coolant_tank_and_pump");
    let fill = |e: &mut WorkshopEngine, n: &str, id: &bench_workshop::model::ItemId| {
        e.apply(&batch(n, vec![Command::FillCoolant { item_id: id.clone() }]), None)
    };
    assert!(fill(&mut e, "no", &tank).expect_err("no bottle").message.contains("concentrate"));
    let bottle = one(&mut e, "b", "fluids_coolant_concentrate");
    fill(&mut e, "yes", &tank).expect("filled");
    assert_eq!(e.workshop().items[&tank].state.remaining, Some(100.0));
    assert_eq!(e.workshop().items[&bottle].state.remaining, Some(4.0));
    assert!(fill(&mut e, "bottle", &bottle).expect_err("not a tank").message.contains("tank"));
}
