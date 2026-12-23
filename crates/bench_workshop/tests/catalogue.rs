//! The shop catalogue files load and every entry is complete (plan 22.1 validation).
#![allow(clippy::float_cmp)] // Catalogue values are exact.

use bench_workshop::catalogue::{self, EntryKind, Support};
use std::collections::BTreeSet;

#[test]
fn files_load_without_duplicates() {
    let entries = catalogue::load().expect("catalogue loads");
    assert!(entries.len() > 600, "only {} entries", entries.len());
}

#[test]
fn legacy_ids_keep_their_sizes() {
    for (id, size, mass) in [
        ("laptop", [330.0, 230.0, 25.0], 1800),
        ("parcel_small", [300.0, 250.0, 200.0], 2000),
        ("parcel_machine", [600.0, 500.0, 500.0], 25000),
        ("mill_desktop_3axis", [563.0, 696.0, 748.0], 18000),
        ("caliper_150", [250.0, 60.0, 15.0], 150),
        ("endmill_3mm", [30.0, 30.0, 50.0], 30),
        ("stock_wood_100", [100.0, 100.0, 20.0], 150),
    ] {
        let e = catalogue::entry(id).unwrap_or_else(|| panic!("{id} missing"));
        assert_eq!(e.size_mm, size, "{id}");
        assert_eq!(e.mass_g, mass, "{id}");
    }
}

#[test]
fn every_entry_is_complete_and_places_somewhere() {
    let ids: BTreeSet<_> = catalogue::entries().iter().map(|e| e.id.clone()).collect();
    for e in catalogue::entries() {
        assert!(e.size_mm.iter().all(|v| *v > 0.0), "{} has a zero size", e.id);
        assert!(e.mass_g > 0, "{} has no mass", e.id);
        let a = e.allowed;
        assert!(a.surface || a.wall || a.drawer || a.floor || a.machine, "{} has no place", e.id);
        assert!(e.visual.color.starts_with('#') && e.visual.color.len() == 7, "{} colour", e.id);
        assert!(!e.name.is_empty() && !e.category.is_empty(), "{}", e.id);
        if e.kind == EntryKind::Machine {
            assert!(e.machine.is_some(), "{} is a machine without a template", e.id);
        }
        if e.support == Support::Planned {
            assert!(!e.for_sale, "{} is planned but for sale", e.id);
        }
        for line in &e.bundle {
            assert!(ids.contains(&line.id), "kit {} names unknown {}", e.id, line.id);
        }
    }
}

#[test]
fn machine_templates_exist() {
    let known = [
        "mill_3axis_300",
        "lathe_desktop",
        "lathe_bench",
        "corexy_printer_250",
        "delta_printer_r120",
        "router_1300",
        "delta_spindle",
        "laser_corexy_400",
        "mill_5axis_trunnion",
        "mill_5axis_head",
        "hybrid_mill_extruder",
        "pick_place_scara",
        "plotter_corexy_400",
        "plotter_a3",
        "bedslinger_220",
        "laser_co2_600",
        "mill_atc_300",
        "pick_place_gantry",
        "signstech_1060",
        "shopbot_prsalpha",
        "onefinity_journeyman",
        "shapeoko_5_pro",
        "tormach_pcnc_1100",
        "haas_mini_mill",
        "haas_vf2",
        "trotec_speedy_400",
        "universal_vls660",
        "epilog_zing_24",
        "glowforge_pro",
        "ultimaker_s5",
        "prusa_core_one",
        "prusa_mk4s",
        "makera_carvera",
        "makera_carvera_air",
        "makera_z1",
        "makera_z1_pro",
        "makera_a1s",
        "makera_a1s_atc",
    ];
    for e in catalogue::entries().iter().filter_map(|e| e.machine.as_ref()) {
        assert!(known.contains(&e.template.as_str()), "unknown template {}", e.template);
    }
}

/// A workshop file written before the model upgrade (a copy of a real one) still loads, and its items are
/// still in the catalogue.
#[test]
fn a_file_from_before_the_upgrade_still_loads() {
    let text = include_str!("fixtures/live_before_upgrade.toml");
    let shop: bench_workshop::model::Workshop = toml::from_str(text).expect("old workshop parses");
    assert!(!shop.items.is_empty());
    for item in shop.items.values() {
        assert!(catalogue::entry(&item.catalogue_id).is_some(), "{} vanished", item.catalogue_id);
    }
}

/// Names declared as `key = "..."` in another crate's asset file.
fn declared_ids(relative: &str, key: &str) -> BTreeSet<String> {
    let path = format!("{}/../{relative}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(&format!("{key} = \"")).map(str::to_owned))
        .filter_map(|rest| rest.split('"').next().map(str::to_owned))
        .collect()
}

/// Plan 22.1: what an entry creates must exist where the simulator looks for it.
#[test]
fn materials_and_tools_resolve() {
    let materials = declared_ids("bench_workpiece/assets/materials.toml", "name");
    let tools = declared_ids("bench_config/assets/tools.toml", "id");
    assert!(!materials.is_empty() && !tools.is_empty(), "asset files not read");
    let mut unknown = Vec::new();
    for e in catalogue::entries() {
        if let Some(material) = &e.material {
            if !materials.contains(material) {
                unknown.push(format!("{}: material {material}", e.id));
            }
        }
        if let Some(tool) = &e.sim_tool {
            if !tools.contains(tool) {
                unknown.push(format!("{}: tool {tool}", e.id));
            }
        }
    }
    assert!(unknown.is_empty(), "entries naming things the simulator does not have: {unknown:?}");
}

/// Plan 22.1: a partly modelled or cosmetic entry says so with its stable code, and no other entry carries one of those.
#[test]
fn support_levels_carry_their_warning() {
    for e in catalogue::entries() {
        let code = e.support.warning_code();
        match (code, e.warning.as_deref()) {
            (Some(expected), Some(found)) => {
                // A look-only entry may say outright that the process is not simulated (the lathe).
                let ok =
                    expected == found || (e.support == Support::VisualOnly && found == "WKS_NOT_SIMULATED");
                assert!(ok, "{}: {found} at support {:?}", e.id, e.support);
            }
            (Some(expected), None) => panic!("{} is {:?} but has no {expected}", e.id, e.support),
            (None, Some(found)) => assert!(
                ["WKS_NOT_SIMULATED", "WKS_HAZARD_MATERIAL"].contains(&found),
                "{} carries {found} at support {:?}",
                e.id,
                e.support
            ),
            (None, None) => {}
        }
    }
}

#[test]
fn lathe_catalogue_has_two_powered_models_and_all_fittings() {
    let lathe: Vec<_> = catalogue::entries().iter().filter(|e| e.category == "lathe").collect();
    assert_eq!(lathe.len(), 30);
    assert_eq!(lathe.iter().filter(|e| e.machine.is_some()).count(), 2);
    assert_eq!(lathe.iter().filter(|e| e.sim_tool.is_some()).count(), 14);
    for e in lathe {
        assert!(matches!(e.support, Support::Rule | Support::Simulated), "{}", e.id);
    }
}

/// An entry shown as simulated names what the simulator gets from it: a machine, a tool or a material. A printed
/// part carries the shape the simulator measured, and the tool height sensor becomes a tool setter input of the machine
/// it is fitted to.
#[test]
fn simulated_entries_link_to_the_simulator() {
    let unlinked: Vec<&str> = catalogue::entries()
        .iter()
        .filter(|e| e.support == Support::Simulated && !["printed_part", "tool_height_sensor"].contains(&e.id.as_str()))
        .filter(|e| e.machine.is_none() && e.sim_tool.is_none() && e.material.is_none())
        .map(|e| e.id.as_str())
        .collect();
    assert!(unlinked.is_empty(), "claimed simulated without a simulator link: {unlinked:?}");
}
