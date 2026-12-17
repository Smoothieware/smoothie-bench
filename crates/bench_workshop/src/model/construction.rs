//! The starter workshop, id allocation and the standard workbench.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

impl Workshop {
    /// The starter workshop (plan 20 section 20.3): one empty bench with a laptop at its left.
    #[must_use]
    pub fn starter(workshop_id: WorkshopId) -> Self {
        let mut shop = Self {
            workshop_id,
            name: "My workshop".into(),
            revision: 0,
            history: None,
            slots: Vec::new(),
            items: BTreeMap::new(),
            orders: Vec::new(),
            next_ids: Counters::default(),
            basket: Vec::new(),
            wishlist: Vec::new(),
            links: Vec::new(),
            settings: WorkshopSettings::default(),
            plates_given: true,
        };
        let slot = shop.new_slot_id();
        shop.slots.push(Slot {
            slot_id: slot.clone(),
            kind: SlotKind::Workbench(WorkbenchSpec::standard()),
            label: "Bench 1".into(),
        });
        crate::plates::give_plate(&mut shop, &slot, "Bench 1");
        let item_id = shop.new_item_id();
        shop.items.insert(
            item_id.clone(),
            Item {
                item_id,
                catalogue_id: "laptop".into(),
                kind: ItemKind::Computer,
                name: "Laptop".into(),
                location: Location::Surface {
                    slot,
                    x_mm: 200.0,
                    y_mm: 250.0,
                    yaw_deg: 0.0,
                    stacked_on: None,
                },
                trashed_from: None,
                state: ItemState::default(),
                size_mm: None,
                params: BTreeMap::new(),
                home: None,
            },
        );
        shop
    }

    /// Allocates a slot id.
    pub fn new_slot_id(&mut self) -> SlotId {
        self.next_ids.slot += 1;
        SlotId(format!("slot_{}", self.next_ids.slot))
    }

    /// Allocates an item id.
    pub fn new_item_id(&mut self) -> ItemId {
        self.next_ids.item += 1;
        ItemId(format!("item_{}", self.next_ids.item))
    }

    /// Allocates an order id.
    pub fn new_order_id(&mut self) -> OrderId {
        self.next_ids.order += 1;
        OrderId(format!("order_{}", self.next_ids.order))
    }

    /// The slot with this id.
    #[must_use]
    pub fn slot(&self, slot_id: &SlotId) -> Option<&Slot> {
        self.slots.iter().find(|s| &s.slot_id == slot_id)
    }
}

impl WorkbenchSpec {
    /// The standard wooden bench (2250 x 1050 mm) with five full-width drawers: thin ones up high, taller ones near the bottom.
    #[must_use]
    pub fn standard() -> Self {
        let drawer = |inner_z_mm| DrawerSpec { inner_x_mm: 2200, inner_y_mm: 900, inner_z_mm, mass_limit_g: 30_000 };
        Self {
            model: "bench_wood_1500".into(),
            width_mm: 2250,
            depth_mm: 1050,
            height_mm: 900,
            wall_columns: 112,
            wall_rows: 50,
            drawers: vec![drawer(60), drawer(60), drawer(90), drawer(160), drawer(220)],
        }
    }
}
