//! Orders, deliveries, tidying and the public engine entry points.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

pub(super) fn place_order(
    shop: &mut Workshop,
    lines: &[OrderLine],
    slot_id: Option<&SlotId>,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    if lines.is_empty() || lines.iter().any(|l| l.quantity == 0) {
        return Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "An order needs at least one item of each line.",
        ));
    }
    let slot = match slot_id {
        Some(id) => shop.slot(id).map(|s| s.slot_id.clone()),
        None => shop.slots.first().map(|s| s.slot_id.clone()),
    }
    .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "There is no bench to deliver to."))?;
    let mut contents = Vec::new();
    let mut entries: Vec<&'static catalogue::ShopEntry> = Vec::new();
    for line in lines {
        let entry = catalogue::entry(&line.catalogue_id).ok_or_else(|| {
            Refusal::new(RefusalCode::UnknownId, format!("{} is not in the catalogue.", line.catalogue_id))
        })?;
        if !entry.for_sale {
            return Err(Refusal::new(
                RefusalCode::InvalidCommand,
                format!("{} is not for sale yet.", entry.name),
            ));
        }
        // A kit is ordered as its parts (plan 24.19): each bundle line becomes real items.
        let parts: Vec<(&'static catalogue::ShopEntry, u32)> = if entry.bundle.is_empty() {
            vec![(entry, 1)]
        } else {
            entry
                .bundle
                .iter()
                .map(|part| {
                    catalogue::entry(&part.id).map(|e| (e, part.quantity)).ok_or_else(|| {
                        Refusal::new(
                            RefusalCode::UnknownId,
                            format!("Kit {} names {} which is not in the catalogue.", entry.name, part.id),
                        )
                    })
                })
                .collect::<Result<_, _>>()?
        };
        for (part, each) in parts {
            let count = (each * line.quantity) as usize;
            entries.extend(std::iter::repeat_n(part, count));
            contents.extend(std::iter::repeat_n(part.id.clone(), count));
        }
    }
    let mut parcel = new_item(shop, parcel_for(&entries), Location::Trash)?;
    let floor_ok = catalogue::entry(&parcel.catalogue_id).is_some_and(|e| e.allowed.floor);
    let on_floor = || Location::Floor {
        x_mm: 600.0
            * shop.items.values().filter(|i| matches!(i.location, Location::Floor { .. })).count() as f64,
    };
    parcel.location = match find_free_surface(shop, &parcel, &slot) {
        Some(place) => place,
        None if floor_ok => on_floor(),
        None => {
            return Err(Refusal::new(RefusalCode::NoRoom, "There is no room on the bench for the parcel."))
        }
    };
    parcel.state.sealed = true;
    parcel.state.parcel_contents = contents;
    let order_id = shop.new_order_id();
    changed.push(parcel.item_id.clone());
    shop.orders.push(Order { order_id, lines: lines.to_vec(), parcel: parcel.item_id.clone() });
    shop.items.insert(parcel.item_id.clone(), parcel);
    Ok(())
}

/// A design arrives like any order, but its item keeps the definition the wizard already made.
pub(super) fn order_design(
    shop: &mut Workshop,
    machine_id: &str,
    name: &str,
    family: DesignFamily,
    footprint_mm: [f64; 3],
    slot_id: Option<&SlotId>,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    let [width, depth, height] = footprint_mm;
    if !footprint_mm.iter().all(|v| v.is_finite() && *v > 0.0)
        || name.trim().is_empty()
        || machine_id.is_empty()
    {
        return Err(Refusal::new(
            RefusalCode::InvalidCommand,
            "A design needs a definition, a name and a size.",
        ));
    }
    let owned = shop.items.values().any(|item| {
        matches!(&item.kind, ItemKind::Machine { machine_id: Some(id), .. } if id == machine_id)
            || item.state.parcel_design.as_ref().is_some_and(|design| design.machine_id == machine_id)
    });
    if owned {
        return Err(Refusal::new(RefusalCode::InvalidCommand, format!("{name} is already in the workshop.")));
    }
    let class = if width <= 550.0 && depth <= 550.0 && height <= 700.0 {
        "desktop"
    } else if width <= 2000.0 && depth <= 1500.0 {
        "standalone"
    } else {
        return Err(Refusal::new(
            RefusalCode::NoRoom,
            format!("{name} is larger than 2000 x 1500 mm, the biggest machine this workshop holds."),
        ));
    };
    let family = match family {
        DesignFamily::Mill => "mill",
        DesignFamily::Printer => "printer",
        DesignFamily::Laser => "laser",
        DesignFamily::Plotter => "plotter",
        DesignFamily::Pnp => "pnp",
    };
    let id = format!("design_{family}_{class}");
    let slot = slot_id
        .cloned()
        .or_else(|| {
            shop.slots.iter().find(|s| matches!(s.kind, SlotKind::Workbench(_))).map(|s| s.slot_id.clone())
        })
        .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "There is no bench to deliver to."))?;
    let entry = catalogue::entry(&id)
        .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, format!("{id} is not in the catalogue.")))?;
    let mut parcel = new_item(shop, parcel_for(&[entry]), Location::Trash)?;
    parcel.location = match find_free_surface(shop, &parcel, &slot) {
        Some(place) => place,
        None if catalogue::entry(&parcel.catalogue_id).is_some_and(|e| e.allowed.floor) => {
            Location::Floor { x_mm: 0.0 }
        }
        None => {
            return Err(Refusal::new(RefusalCode::NoRoom, "There is no room on the bench for the parcel."))
        }
    };
    parcel.state.sealed = true;
    parcel.state.parcel_contents = vec![id.clone()];
    parcel.state.parcel_design =
        Some(ParcelDesign { machine_id: machine_id.to_string(), name: name.trim().to_string() });
    let order_id = shop.new_order_id();
    changed.push(parcel.item_id.clone());
    shop.orders.push(Order {
        order_id,
        lines: vec![OrderLine { catalogue_id: id, quantity: 1 }],
        parcel: parcel.item_id.clone(),
    });
    shop.items.insert(parcel.item_id.clone(), parcel);
    Ok(())
}

pub(super) fn sort_into_storage(
    shop: &mut Workshop,
    slot_id: &SlotId,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    if !shop.slots.iter().any(|slot| &slot.slot_id == slot_id && matches!(slot.kind, SlotKind::Workbench(_)))
    {
        return Err(Refusal::new(RefusalCode::UnknownId, "There is no such bench."));
    }
    // Machines, computers, parcels and containers stay where they stand; the map's id order keeps the result repeatable.
    let loose: Vec<ItemId> = shop
        .items
        .values()
        .filter(|item| matches!(&item.location, Location::Surface { slot, .. } if slot == slot_id))
        .filter(|item| {
            matches!(
                item.kind,
                ItemKind::Tool
                    | ItemKind::Consumable
                    | ItemKind::Stock
                    | ItemKind::Workholding
                    | ItemKind::Pendant
                    | ItemKind::FinishedPart
            )
        })
        .map(|item| item.item_id.clone())
        .collect();
    for item_id in loose {
        // A pinned home comes first; what has nowhere free to go simply stays on the bench.
        let _stays = put_away(shop, &item_id, changed);
    }
    Ok(())
}

pub(super) fn unpack_parcel(
    shop: &mut Workshop,
    item_id: &ItemId,
    changed: &mut Vec<ItemId>,
) -> Result<(), Refusal> {
    let parcel = shop.items.get(item_id).ok_or_else(|| unknown_item(item_id))?;
    let slot = match parcel.location.clone() {
        Location::Surface { slot, .. } => slot,
        // A crate or pallet in the aisle is opened at the right-most bench.
        Location::Floor { .. } => shop
            .slots
            .iter()
            .rev()
            .find(|s| matches!(s.kind, SlotKind::Workbench(_)))
            .map(|s| s.slot_id.clone())
            .ok_or_else(|| Refusal::new(RefusalCode::UnknownId, "There is no bench."))?,
        _ => {
            return Err(Refusal::new(
                RefusalCode::InvalidCommand,
                "A parcel is opened on a bench or in the aisle.",
            )
            .with_items([item_id.clone()]))
        }
    };
    if !matches!(parcel.kind, ItemKind::Parcel) || !parcel.state.sealed {
        return Err(Refusal::new(RefusalCode::InvalidCommand, "That is not a sealed parcel.")
            .with_items([item_id.clone()]));
    }
    let near = match &parcel.location {
        Location::Surface { x_mm, y_mm, .. } => Some((*x_mm, *y_mm)),
        _ => None,
    };
    let mut contents = parcel.state.parcel_contents.clone();
    let parcel_design = parcel.state.parcel_design.clone();
    // Heaviest first, so the big things get the good places near the parcel.
    contents.sort_by_key(|id| std::cmp::Reverse(catalogue::entry(id).map_or(0, |e| e.mass_g)));
    shop.items.remove(item_id);
    for (index, catalogue_id) in contents.iter().enumerate() {
        let mut item = new_item(shop, catalogue_id, Location::Trash)?;
        if let (Some(design), ItemKind::Machine { machine_id, .. }) = (&parcel_design, &mut item.kind) {
            *machine_id = Some(design.machine_id.clone());
            item.name.clone_from(&design.name);
        }
        let entry = catalogue::entry(catalogue_id);
        if let Some(standalone) =
            entry.filter(|e| e.machine.as_ref().is_some_and(|m| m.class == MachineClass::Standalone))
        {
            // A machine too big for a bench gets its own table in the row, right of the bench it arrived at.
            let bench_height = shop
                .slot(&slot)
                .and_then(|s| match &s.kind {
                    SlotKind::Workbench(spec) => Some(f64::from(spec.height_mm)),
                    SlotKind::MachineStand { .. } => None,
                })
                .unwrap_or(900.0);
            // The work surface of a machine of this class sits about a third of the way up its body (estimate, see plan 25).
            let work_surface = (standalone.size_mm[2] * 0.35).round();
            let stand = stand_for(
                standalone.mass_g,
                [standalone.size_mm[0], standalone.size_mm[1]],
                work_surface,
                bench_height,
            );
            let centre = (stand.top_mm[0] / 2.0, stand.top_mm[1] / 2.0);
            let slot_id = shop.new_slot_id();
            let label = format!("{} table", standalone.name);
            let at = shop.slots.iter().position(|s| s.slot_id == slot).map_or(shop.slots.len(), |i| i + 1);
            shop.slots.insert(
                at,
                Slot {
                    slot_id: slot_id.clone(),
                    kind: SlotKind::MachineStand { machine_item: item.item_id.clone(), stand },
                    label,
                },
            );
            item.location = Location::Surface {
                slot: slot_id,
                x_mm: centre.0,
                y_mm: centre.1,
                yaw_deg: 0.0,
                stacked_on: None,
            };
            changed.push(item.item_id.clone());
            shop.items.insert(item.item_id.clone(), item);
            continue;
        }
        let benches: Vec<SlotId> = std::iter::once(slot.clone())
            .chain(
                shop.slots
                    .iter()
                    .filter(|s| s.slot_id != slot && matches!(s.kind, SlotKind::Workbench(_)))
                    .map(|s| s.slot_id.clone()),
            )
            .collect();
        item.location = match benches
            .iter()
            .enumerate()
            .find_map(|(n, bench)| find_free_place(shop, &item, bench, if n == 0 { near } else { None }))
        {
            Some(place) => place,
            None if entry.is_some_and(|e| e.allowed.floor) => Location::Floor { x_mm: 400.0 * index as f64 },
            None => {
                let name = entry.map_or(catalogue_id.as_str(), |e| e.name.as_str());
                return Err(Refusal::new(
                    RefusalCode::NoRoom,
                    format!("There is no room for {name}; clear some space and try again."),
                ));
            }
        };
        changed.push(item.item_id.clone());
        shop.items.insert(item.item_id.clone(), item);
    }
    Ok(())
}

impl WorkshopEngine {
    /// Wraps a workshop with an empty journal.
    #[must_use]
    pub fn new(shop: Workshop) -> Self {
        Self { shop, undo: Vec::new(), redo: Vec::new(), seen: VecDeque::new() }
    }

    /// Switches every machine off, for a workshop just read back from disk: nothing is running then, and
    /// the room must not show a machine as on while its board is stopped. The revision moves when anything changed.
    pub fn power_off_after_restart(&mut self) {
        let mut changed = false;
        for item in self
            .shop
            .items
            .values_mut()
            .filter(|item| item.state.powered && matches!(item.kind, ItemKind::Machine { .. }))
        {
            item.state.powered = false;
            item.state.warning = None;
            changed = true;
        }
        if changed {
            self.shop.revision += 1;
        }
    }

    /// The current state.
    #[must_use]
    pub fn workshop(&self) -> &Workshop {
        &self.shop
    }

    /// Return the history from the same locked read as the model revision.
    #[must_use]
    pub fn snapshot(&self) -> Workshop {
        let mut result = self.shop.clone();
        result.history = Some([
            self.undo.last().map(|(_, action)| action.label()),
            self.redo.last().map(|(_, action)| action.label()),
        ]);
        result
    }

    /// Checks the snapshot the player acted on before consuming a history entry.
    ///
    /// # Errors
    /// Returns a conflict for a stale snapshot.
    pub fn require_revision(&self, expected_revision: Option<u64>) -> Result<(), Refusal> {
        if expected_revision.is_some_and(|r| r != self.shop.revision) {
            return Err(Refusal::new(
                RefusalCode::RevisionConflict,
                "The workshop changed; reload and try again.",
            ));
        }
        Ok(())
    }

    /// Applies a batch atomically. `expected_revision` is the `If-Match` value when the client sent one.
    ///
    /// # Errors
    /// `RevisionConflict` for a stale revision, otherwise the first refusal in the batch; nothing changes then.
    pub fn apply(&mut self, batch: &CommandBatch, expected_revision: Option<u64>) -> Reply {
        if let Some((_, reply)) = self.seen.iter().find(|(id, _)| id == &batch.command_id) {
            return reply.clone();
        }
        self.require_revision(expected_revision)?;
        let mut working = self.shop.clone();
        let mut changed = Vec::new();
        let result = batch.commands.iter().try_for_each(|c| apply_one(&mut working, c, &mut changed));
        let reply = result.map(|()| {
            // Only committed batches can leave items unsupported.
            crate::gravity::settle(&mut working, &mut changed);
            working.revision = self.shop.revision + 1;
            let before = std::mem::replace(&mut self.shop, working);
            // Physical changes invalidate history. Battery updates leave it alone.
            if batch.commands.iter().any(Command::is_physical) {
                self.undo.clear();
                self.redo.clear();
            } else if !batch.commands.iter().all(|c| matches!(c, Command::SetBattery { .. })) {
                let action = HistoryAction::accepted(batch, &before);
                self.undo.push((before.into(), action));
                if self.undo.len() > JOURNAL_LIMIT {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            changed.sort();
            changed.dedup();
            CommandOutcome { revision: self.shop.revision, changed }
        });
        self.seen.push_back((batch.command_id.clone(), reply.clone()));
        if self.seen.len() > SEEN_LIMIT {
            self.seen.pop_front();
        }
        reply
    }

    /// Dry run: whether the batch would be accepted, without changing anything or remembering its id.
    ///
    /// # Errors
    /// The refusal the batch would get.
    pub fn check(&self, batch: &CommandBatch) -> Result<(), Refusal> {
        let mut working = self.shop.clone();
        let mut changed = Vec::new();
        batch.commands.iter().try_for_each(|c| apply_one(&mut working, c, &mut changed))
    }

    /// Undoes the last accepted batch. The revision still increases.
    ///
    /// # Errors
    /// `NotUndoable` when the journal is empty (nothing happened yet, or a physical command cleared it).
    pub fn undo(&mut self) -> Reply {
        let (previous, action) = self
            .undo
            .pop()
            .ok_or_else(|| Refusal::new(RefusalCode::NotUndoable, "There is nothing to undo."))?;
        let mut previous = std::sync::Arc::unwrap_or_clone(previous);
        previous.revision = self.shop.revision + 1;
        self.redo.push((std::mem::replace(&mut self.shop, previous).into(), action));
        Ok(CommandOutcome {
            revision: self.shop.revision,
            changed: self.shop.items.keys().cloned().collect(),
        })
    }

    /// Redoes the last undone batch.
    ///
    /// # Errors
    /// `NotUndoable` when there is nothing to redo.
    pub fn redo(&mut self) -> Reply {
        let (next, action) = self
            .redo
            .pop()
            .ok_or_else(|| Refusal::new(RefusalCode::NotUndoable, "There is nothing to redo."))?;
        let mut next = std::sync::Arc::unwrap_or_clone(next);
        next.revision = self.shop.revision + 1;
        self.undo.push((std::mem::replace(&mut self.shop, next).into(), action));
        Ok(CommandOutcome {
            revision: self.shop.revision,
            changed: self.shop.items.keys().cloned().collect(),
        })
    }
}
