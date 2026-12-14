//! A saved workshop whose machine became a little bigger than the place it was saved in must still load.
use bench_workshop::catalogue;
use bench_workshop::invariants;
use bench_workshop::model::{Item, ItemId, Location, SlotKind, Workshop, WorkshopId};
use bench_workshop::store::WorkshopStore;

fn first_bench(shop: &Workshop) -> bench_workshop::model::SlotId {
    shop.slots.iter().find(|s| matches!(s.kind, SlotKind::Workbench(_))).expect("a bench").slot_id.clone()
}

fn mill_at(shop: &mut Workshop, x_mm: f64, y_mm: f64) -> ItemId {
    let entry = catalogue::entry("mill_desktop_3axis").expect("the mill is sold");
    let id = shop.new_item_id();
    let slot = first_bench(shop);
    shop.items.insert(
        id.clone(),
        Item {
            item_id: id.clone(),
            catalogue_id: entry.id.clone(),
            kind: entry.item_kind(),
            name: entry.name.clone(),
            location: Location::Surface { slot, x_mm, y_mm, yaw_deg: 0.0, stacked_on: None },
            trashed_from: None,
            state: entry.initial_state(),
            size_mm: None,
            params: std::collections::BTreeMap::new(),
            home: None,
        },
    );
    id
}

fn saved_and_loaded(shop: &Workshop) -> Workshop {
    // Tests of this file run in parallel in one process, so the folder name must be unique per call.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "bench-workshop-repair-{}-{}",
        std::process::id(),
        CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let store = WorkshopStore::new(&folder);
    store.save(shop).expect("saves");
    let loaded = store.load(&shop.workshop_id).expect("a workshop whose item overhangs still loads");
    std::fs::remove_dir_all(&folder).ok();
    loaded
}

#[test]
fn a_machine_hanging_over_the_front_edge_is_pulled_back_onto_its_bench() {
    let mut shop = Workshop::starter(WorkshopId("repair".into()));
    let id = mill_at(&mut shop, 700.0, 5.0);
    let loaded = saved_and_loaded(&shop);
    invariants::check(&loaded).expect("consistent after the repair");
    let Location::Surface { y_mm, x_mm, .. } = &loaded.items[&id].location else {
        panic!("still on the bench")
    };
    let depth = catalogue::entry("mill_desktop_3axis").expect("sold").size_mm[1];
    assert!(*y_mm >= depth / 2.0 - 1e-9, "pulled back from the edge: {y_mm}");
    assert!((*x_mm - 700.0).abs() < 1e-9, "only moved as far as needed");
}

#[test]
fn a_machine_that_cannot_stay_goes_elsewhere_and_is_never_lost() {
    let mut shop = Workshop::starter(WorkshopId("repair".into()));
    let id = mill_at(&mut shop, 5000.0, 5000.0);
    let loaded = saved_and_loaded(&shop);
    invariants::check(&loaded).expect("consistent after the repair");
    assert!(loaded.items.contains_key(&id), "the machine is kept");
}
