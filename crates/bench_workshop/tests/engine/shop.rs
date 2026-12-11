//! The shop test requirements of plan 22.6.
use super::*;
use bench_workshop::catalogue;

#[test]
pub(super) fn every_entry_on_sale_can_be_ordered_and_unpacked() {
    let mut failures = Vec::new();
    for entry in catalogue::entries().iter().filter(|entry| entry.for_sale) {
        let mut e = engine();
        let lines = vec![OrderLine { catalogue_id: entry.id.clone(), quantity: 1 }];
        let ordered = e.apply(&batch("o", vec![Command::PlaceOrder { lines, slot_id: None }]), None);
        let opened = ordered.and_then(|out| {
            let item_id = out.changed[0].clone();
            e.apply(&batch("u", vec![Command::UnpackParcel { item_id }]), None)
        });
        match opened {
            Ok(_) => assert_eq!(invariants::check(e.workshop()), Ok(()), "{}", entry.id),
            Err(refusal) => failures.push(format!("{}: {}", entry.id, refusal.message)),
        }
    }
    assert!(failures.is_empty(), "{} entries cannot be delivered:\n{}", failures.len(), failures.join("\n"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn packing_never_loses_an_order_line(picks in proptest::collection::vec((0_usize..200, 1_u32..4), 1..5)) {
        let on_sale: Vec<_> = catalogue::entries().iter().filter(|entry| entry.for_sale && entry.bundle.is_empty()).collect();
        let lines: Vec<OrderLine> = picks
            .iter()
            .map(|(index, quantity)| OrderLine { catalogue_id: on_sale[index % on_sale.len()].id.clone(), quantity: *quantity })
            .collect();
        let mut e = engine();
        e.apply(&batch("o", vec![Command::PlaceOrder { lines: lines.clone(), slot_id: None }]), None).expect("order");
        // Every unit ordered is listed in a parcel (kits are covered by their own test).
        let packed: Vec<&String> = e.workshop().items.values().flat_map(|item| &item.state.parcel_contents).collect();
        for line in &lines {
            let wanted: u32 = lines.iter().filter(|other| other.catalogue_id == line.catalogue_id).map(|other| other.quantity).sum();
            let found = packed.iter().filter(|id| ***id == line.catalogue_id).count();
            prop_assert_eq!(found, wanted as usize, "{}", &line.catalogue_id);
        }
    }

    #[test]
    fn unpacking_any_order_leaves_a_legal_workshop(picks in proptest::collection::vec((0_usize..2000, 1_u32..5), 1..6)) {
        let on_sale: Vec<_> = catalogue::entries().iter().filter(|entry| entry.for_sale).collect();
        let lines: Vec<OrderLine> = picks
            .iter()
            .map(|(index, quantity)| OrderLine { catalogue_id: on_sale[index % on_sale.len()].id.clone(), quantity: *quantity })
            .collect();
        let mut e = engine();
        e.apply(&batch("o", vec![Command::PlaceOrder { lines, slot_id: None }]), None).expect("order");
        let parcels: Vec<ItemId> = e.workshop().items.iter()
            .filter(|(_, item)| !item.state.parcel_contents.is_empty())
            .map(|(id, _)| id.clone())
            .collect();
        for (number, item_id) in parcels.into_iter().enumerate() {
            // A full bench may refuse a parcel; the refusal must leave the workshop legal too.
            let _ = e.apply(&batch(&format!("u{number}"), vec![Command::UnpackParcel { item_id }]), None);
            prop_assert_eq!(invariants::check(e.workshop()), Ok(()));
        }
    }
}
