//! Engine tests for what a machine needs fitted before it switches on.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;
use bench_workshop::model::MachineMount;

#[test]
pub(super) fn machines_warn_when_nothing_is_fitted() {
    for (machine, code) in [
        ("plotter_corexy_400", "WKS_NO_PEN"),
        ("printer_delta_r120", "WKS_NO_FILAMENT"),
        ("mill_desktop_3axis", "WKS_NO_TOOL"),
    ] {
        let mut e = engine();
        let lines = vec![OrderLine { catalogue_id: machine.into(), quantity: 1 }];
        let out =
            e.apply(&batch("mw", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
        let opened = e
            .apply(&batch("mw-open", vec![Command::UnpackParcel { item_id: out.changed[0].clone() }]), None)
            .expect("unpack");
        let item = opened
            .changed
            .iter()
            .find(|i| e.workshop().items[*i].catalogue_id == machine)
            .cloned()
            .expect("machine");
        e.apply(&batch("mw-on", vec![Command::SetPower { item_id: item.clone(), on: true }]), None)
            .expect("on");
        assert!(
            e.workshop().items[&item].state.warning.as_deref().is_some_and(|w| w.contains(code)),
            "{machine} warns {code}"
        );
        e.apply(&batch("mw-off", vec![Command::SetPower { item_id: item.clone(), on: false }]), None)
            .expect("off");
        assert!(e.workshop().items[&item].state.warning.is_none());
    }
}

/// Orders one thing and returns its item id.
pub(super) fn one(e: &mut WorkshopEngine, id: &str, catalogue_id: &str) -> ItemId {
    let changed = order(e, id, catalogue_id, 1);
    changed.iter().find(|i| e.workshop().items[*i].catalogue_id == catalogue_id).cloned().expect("item")
}

fn warning_of(e: &WorkshopEngine, item: &ItemId) -> Option<String> {
    e.workshop().items[item].state.warning.clone()
}

/// Fits `fit` on a machine that is already switched on and returns whether the move was accepted.
fn fit_on(e: &mut WorkshopEngine, id: &str, fit: &ItemId, machine: &ItemId, mount: MachineMount) -> bool {
    let to = Location::OnMachine { machine: machine.clone(), mount };
    e.apply(&batch(id, vec![Command::MoveItem { item_id: fit.clone(), to }]), None).is_ok()
}

#[test]
pub(super) fn fitting_what_is_missing_clears_the_warning_even_after_switch_on() {
    use bench_workshop::catalogue::{self, EntryKind};
    let sold = |wanted: &dyn Fn(&catalogue::ShopEntry) -> bool| -> Vec<String> {
        catalogue::entries().iter().filter(|x| x.for_sale && wanted(x)).map(|x| x.id.clone()).collect()
    };
    let tagged = |x: &catalogue::ShopEntry, tag: &str| x.tags.iter().any(|t| t == tag);
    let pens = sold(&|x| x.kind == EntryKind::Consumable && tagged(x, "pen"));
    let spools = sold(&|x| tagged(x, "spool"));
    let tools = sold(&|x| x.kind == EntryKind::Tool);
    assert!(!pens.is_empty() && !spools.is_empty() && !tools.is_empty());
    let cases: [(&str, &str, Vec<String>, MachineMount, &str); 3] = [
        ("plotter_corexy_400", "WKS_NO_PEN", pens, MachineMount::ToolMount, "pen"),
        ("printer_delta_r120", "WKS_NO_FILAMENT", spools, MachineMount::Spool, "spool"),
        ("mill_desktop_3axis", "WKS_NO_TOOL", tools, MachineMount::ToolMount, "tool"),
    ];
    for (machine_id, code, fits, mount, what) in cases {
        let mut accepted = 0;
        for (n, fit_id) in fits.iter().enumerate() {
            let mut e = engine();
            let machine = one(&mut e, "m", machine_id);
            let fit = one(&mut e, "f", fit_id);
            e.apply(&batch("on", vec![Command::SetPower { item_id: machine.clone(), on: true }]), None)
                .expect("on");
            assert!(
                warning_of(&e, &machine).is_some_and(|w| w.contains(code)),
                "{machine_id} warns before the {what}"
            );
            if !fit_on(&mut e, &format!("fit{n}"), &fit, &machine, mount.clone()) {
                continue; // The mount rules refuse this one (wrong diameter, wrong machine): nothing to clear.
            }
            accepted += 1;
            assert!(!warning_of(&e, &machine).is_some_and(|w| w.contains(code)), "{fit_id} clears {code}");
        }
        assert!(accepted > 0, "at least one {what} fits {machine_id}");
    }
}

#[test]
pub(super) fn taking_the_pen_off_a_switched_on_plotter_brings_the_warning_back() {
    use bench_workshop::catalogue::{self, EntryKind};
    let pen_id = catalogue::entries()
        .iter()
        .find(|x| x.for_sale && x.kind == EntryKind::Consumable && x.tags.iter().any(|t| t == "pen"))
        .expect("pen")
        .id
        .clone();
    let mut e = engine();
    let plotter = one(&mut e, "m", "plotter_corexy_400");
    let pen = one(&mut e, "f", &pen_id);
    assert!(fit_on(&mut e, "in", &pen, &plotter, MachineMount::ToolMount));
    e.apply(&batch("on", vec![Command::SetPower { item_id: plotter.clone(), on: true }]), None).expect("on");
    assert!(warning_of(&e, &plotter).is_none());
    let slot = e.workshop().slots[0].slot_id.clone();
    let to = Location::Drawer { slot, drawer: 0, x_mm: 100.0, y_mm: 100.0, yaw_deg: 0.0 };
    e.apply(&batch("out", vec![Command::MoveItem { item_id: pen.clone(), to }]), None)
        .expect("pen into a drawer");
    assert!(warning_of(&e, &plotter).is_some_and(|w| w.contains("WKS_NO_PEN")));
}

#[test]
pub(super) fn a_laser_warns_about_air_until_a_pump_is_owned() {
    use bench_workshop::catalogue;
    let id_of = |wanted: &dyn Fn(&catalogue::ShopEntry) -> bool| {
        catalogue::entries().iter().find(|x| x.for_sale && wanted(x)).expect("entry").id.clone()
    };
    let laser_id = id_of(&|x| x.kind == catalogue::EntryKind::Machine && x.tags.iter().any(|t| t == "laser"));
    let pump_id = id_of(&|x| x.name == "Air-assist pump");
    let mut e = engine();
    let laser = one(&mut e, "m", &laser_id);
    e.apply(&batch("on", vec![Command::SetPower { item_id: laser.clone(), on: true }]), None).expect("on");
    assert!(warning_of(&e, &laser).is_some_and(|w| w.contains("WKS_NO_AIR")));
    e.apply(&batch("off", vec![Command::SetPower { item_id: laser.clone(), on: false }]), None).expect("off");
    one(&mut e, "p", &pump_id);
    e.apply(&batch("on2", vec![Command::SetPower { item_id: laser.clone(), on: true }]), None)
        .expect("on again");
    assert!(!warning_of(&e, &laser).is_some_and(|w| w.contains("WKS_NO_AIR")));
}

#[test]
pub(super) fn a_laser_warns_without_a_key_switch_or_a_lid_interlock() {
    use bench_workshop::catalogue;
    let id_of = |wanted: &dyn Fn(&catalogue::ShopEntry) -> bool| {
        catalogue::entries().iter().find(|x| x.for_sale && wanted(x)).expect("entry").id.clone()
    };
    let laser_id = id_of(&|x| x.kind == catalogue::EntryKind::Machine && x.tags.iter().any(|t| t == "laser"));
    let key_id = id_of(&|x| x.name == "Key switch");
    let box_id = id_of(&|x| x.name == "Enclosure");
    let lock_id = id_of(&|x| x.name == "Interlock switch");
    let power = |e: &mut WorkshopEngine, k: &str, laser: &bench_workshop::model::ItemId, on: bool| {
        e.apply(&batch(k, vec![Command::SetPower { item_id: laser.clone(), on }]), None).expect("power");
    };
    let mut e = engine();
    let laser = one(&mut e, "m", &laser_id);
    power(&mut e, "on", &laser, true);
    assert!(warning_of(&e, &laser).is_some_and(|w| w.contains("WKS_NO_KEY") && !w.contains("WKS_NO_INTERLOCK")));
    power(&mut e, "off", &laser, false);
    one(&mut e, "k", &key_id);
    one(&mut e, "b", &box_id);
    power(&mut e, "on2", &laser, true);
    assert!(warning_of(&e, &laser).is_some_and(|w| !w.contains("WKS_NO_KEY") && w.contains("WKS_NO_INTERLOCK")));
    power(&mut e, "off2", &laser, false);
    one(&mut e, "l", &lock_id);
    power(&mut e, "on3", &laser, true);
    assert!(!warning_of(&e, &laser).is_some_and(|w| w.contains("WKS_NO_KEY") || w.contains("WKS_NO_INTERLOCK")));
}

#[test]
pub(super) fn rack_fitting_uses_physical_pockets_and_rejects_the_setter() {
    for (model, last, dedicated) in [
        ("mill_atc_300", 6, false),
        ("haas_mini_mill", 10, false),
        ("haas_vf2", 20, false),
        ("makera_carvera", 7, true),
        ("makera_a1s_atc", 13, true),
    ] {
        let mut e = engine();
        let machine = order(&mut e, "host", model, 1)
            .into_iter()
            .find(|id| e.workshop().items[id].catalogue_id == model)
            .expect("purchased machine");
        let cutter = order(&mut e, "bit", "endmill_3mm", 1)[0].clone();
        let probe = order(&mut e, "probe", "probe_wireless", 1)[0].clone();
        let setter = order(&mut e, "pad", "tool_height_sensor", 1)[0].clone();
        let pocket = |n| MachineMount::ChangerSlot { n };
        assert!(!fit_on(&mut e, "outside", &cutter, &machine, pocket(last + 1)), "{model}");
        assert!(!fit_on(&mut e, "pad-in", &setter, &machine, pocket(last)), "{model}");
        if dedicated {
            assert!(!fit_on(&mut e, "wrong", &cutter, &machine, pocket(1)), "{model}");
            assert!(!fit_on(&mut e, "wrong-probe", &probe, &machine, pocket(last)), "{model}");
        }
        assert!(fit_on(&mut e, "probe-in", &probe, &machine, pocket(1)), "{model}");
        assert!(fit_on(&mut e, "last", &cutter, &machine, pocket(last)), "{model}");
        invariants::check(e.workshop()).expect("consistent inventory");
    }
}
