use super::{batch, engine, order, Command, Location, RefusalCode, WorkshopEngine};

#[test]
fn formation_checks_final_occupancy_and_conflicts_do_not_pop_history() {
    let mut e = engine();
    let ids = order(&mut e, "cases", "caliper_150", 3);
    let mut shop = e.workshop().clone();
    let slot = shop.slots[0].slot_id.clone();
    let at =
        |x_mm| Location::Surface { slot: slot.clone(), x_mm, y_mm: 650.0, yaw_deg: 0.0, stacked_on: None };
    for (id, x) in ids.iter().zip([200.0, 500.0, 800.0]) {
        shop.items.get_mut(id).expect("formation fixture").location = at(x);
    }
    shop.revision = 40;
    let mut e = WorkshopEngine::new(shop.clone());
    let command = |last| Command::MoveFormation {
        roots: ids
            .iter()
            .zip([500.0, 800.0, last])
            .map(|(id, x)| (id.clone(), shop.items[id].location.clone(), at(x)))
            .collect(),
    };
    assert!(e.apply(&batch("overlap", vec![command(500.0)]), Some(40)).is_err());
    assert_eq!(e.workshop(), &shop);
    let accepted = batch("group", vec![command(1100.0)]);
    assert_eq!(e.apply(&accepted, Some(40)).expect("formation fixture").revision, 41);
    assert_eq!(e.apply(&accepted, Some(40)).expect("formation fixture").revision, 41);
    let label = e.snapshot().history.expect("formation fixture")[0].clone();
    assert!(label.as_ref().expect("formation fixture").starts_with("move "));
    assert_eq!(e.undo().expect("formation fixture").revision, 42);
    assert_eq!(e.snapshot().history.expect("formation fixture")[1], label);
    assert_eq!(e.workshop().items, shop.items);
    assert_eq!(e.redo().expect("formation fixture").revision, 43);
    assert_eq!(e.undo().expect("formation fixture").revision, 44);
    assert_eq!(
        e.apply(&batch("other", vec![command(200.0)]), Some(44)).expect("formation fixture").revision,
        45
    );
    assert_eq!(e.require_revision(Some(43)).unwrap_err().code, RefusalCode::RevisionConflict);
    assert!(e.redo().is_err());
    assert_eq!(e.undo().expect("formation fixture").revision, 46);
}

#[test]
fn rejects_stale_duplicate_nested_and_nonfinite_roots_before_moving_a_stack() {
    let mut e = engine();
    let ids = order(&mut e, "stack", "caliper_150", 3);
    let mut shop = e.workshop().clone();
    let slot = shop.slots[0].slot_id.clone();
    let at = |x_mm, y_mm, yaw_deg, stacked_on| Location::Surface {
        slot: slot.clone(),
        x_mm,
        y_mm,
        yaw_deg,
        stacked_on,
    };
    let source =
        [at(600., 600., 0., None), at(620., 600., 0., Some(ids[0].clone())), at(1200., 600., 0., None)];
    for (id, loc) in ids.iter().zip(&source) {
        shop.items.get_mut(id).expect("ordered tool").location = loc.clone();
    }
    let mut e = WorkshopEngine::new(shop.clone());
    let first = (ids[0].clone(), source[0].clone(), at(700., 500., 90., None));
    let second = (ids[2].clone(), source[2].clone(), at(700., 850., 90., None));
    for (index, roots) in [
        vec![],
        vec![first.clone(), first.clone()],
        vec![first.clone(), (ids[1].clone(), source[1].clone(), at(900., 500., 90., None))],
        vec![(ids[2].clone(), source[0].clone(), second.2.clone())],
        vec![(ids[2].clone(), source[2].clone(), at(f64::NAN, 500., 0., None))],
        vec![first.clone(), (ids[2].clone(), source[2].clone(), at(700., 950., 90., None))],
    ]
    .into_iter()
    .enumerate()
    {
        let rejected = batch(&format!("bad-{index}"), vec![Command::MoveFormation { roots }]);
        assert!(e.apply(&rejected, None).is_err(), "case {index}");
        assert_eq!(e.workshop(), &shop);
        assert!(e.undo().is_err());
    }
    let turn = batch("turn", vec![Command::MoveFormation { roots: vec![first, second] }]);
    let outcome = e.apply(&turn, None).expect("clear bench");
    assert_eq!(outcome.changed.len(), 3);
    assert_eq!(e.workshop().items[&ids[1]].location, at(700., 480., 90., Some(ids[0].clone())));
    e.undo().expect("restore stack");
    assert_eq!(e.workshop().items, shop.items);
}

#[test]
fn legacy_turned_drawer_pose_is_preserved_but_cannot_be_placed_again() {
    let mut e = engine();
    let id = order(&mut e, "old-drawer", "caliper_150", 1).remove(0);
    let mut shop = e.workshop().clone();
    let at = Location::Drawer {
        slot: shop.slots[0].slot_id.clone(),
        drawer: 0,
        x_mm: 200.,
        y_mm: 60.,
        yaw_deg: 90.,
    };
    shop.items.get_mut(&id).expect("tool").location = at.clone();
    let dir = tempfile::tempdir().expect("isolated workshop");
    let store = super::WorkshopStore::new(dir.path());
    store.save(&shop).expect("old file");
    let loaded = store.load(&shop.workshop_id).expect("read old drawer");
    assert_eq!(loaded.items[&id].location, at);
    let mut e = WorkshopEngine::new(loaded);
    let refused = e.apply(&batch("overhang", vec![Command::MoveItem { item_id: id, to: at }]), None);
    assert_eq!(refused.expect_err("rotated overhang").code, RefusalCode::NoRoom);
}
