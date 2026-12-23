//! Persist physical pocket changes from the accepted workshop revision. A move
//! can empty one slot and fill another, including through undo and redo.
use super::definitions::library_error;
use super::error::ApiError;
use super::Shared;
use axum::http::StatusCode;
use bench_config::definition::PeripheralDefinition;
use bench_types::ToolId;
use bench_workshop::catalogue;
use bench_workshop::model::{ItemKind, Location, MachineMount, Workshop};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Fitting<'a> {
    item: &'a str,
    catalogue: &'a str,
}

type Seats<'a> = BTreeMap<(&'a str, u8), Fitting<'a>>;

fn seats(shop: &Workshop) -> Seats<'_> {
    let mut fitted = BTreeMap::new();
    for item in shop.items.values() {
        let Location::OnMachine { machine, mount: MachineMount::ChangerSlot { n } } = &item.location else {
            continue;
        };
        let Some(host) = shop.items.get(machine) else { continue };
        let ItemKind::Machine { machine_id: Some(id), .. } = &host.kind else { continue };
        fitted.insert((id.as_str(), *n), Fitting {
            item: &item.item_id.0,
            catalogue: &item.catalogue_id,
        });
    }
    fitted
}

fn conflict(message: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "workshop.rack_conflict", message)
}

fn tool(entry: Option<&Fitting<'_>>) -> Result<Option<ToolId>, ApiError> {
    entry.map(|fitted| {
        catalogue::entry(fitted.catalogue).and_then(|e| e.sim_tool.as_deref()).map(ToolId::new)
            .ok_or_else(|| conflict("The fitted tool has no simulator model."))
    }).transpose()
}

pub(super) fn follow(state: &Shared, before: &Workshop, after: &Workshop) -> Result<(), ApiError> {
    let old = seats(before);
    let new = seats(after);
    let changed: BTreeSet<_> = old.keys().chain(new.keys()).copied()
        .filter(|key| old.get(key) != new.get(key)).collect();
    let mut changes = BTreeMap::new();
    for key @ (id, number) in changed {
        let stored = match changes.entry(id) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let source = state.library.read(id).map_err(library_error)?;
                e.insert((source.definition.clone(), source))
            }
        };
        let mut racks = stored.0.peripherals.iter_mut().filter_map(|device| match device {
            PeripheralDefinition::ToolChanger(rack) => Some(rack),
            _ => None,
        });
        let Some(rack) = racks.next().filter(|_| racks.next().is_none()) else {
            return Err(conflict("The machine needs one unambiguous tool rack."));
        };
        let slot = number.checked_sub(1).and_then(|n| rack.slots.get_mut(usize::from(n)))
            .ok_or_else(|| conflict("This pocket is absent from the saved machine."))?;
        let previous = tool(old.get(&key))?;
        let next = tool(new.get(&key))?;
        if slot.occupied && slot.tool_id != previous && slot.tool_id != next {
            return Err(conflict("The saved machine has a different tool in this pocket."));
        }
        let previous_item = old.get(&key).map(|fit| fit.item);
        let next_item = new.get(&key).map(|fit| fit.item);
        if slot.workshop_item_id.as_deref().is_some_and(|item| {
            Some(item) != previous_item && Some(item) != next_item
        }) {
            return Err(conflict("The saved machine has another copy of this tool in the pocket."));
        }
        slot.workshop_item_id = next_item.map(str::to_owned);
        slot.assembly_id = next_item.map(|item| format!("assembly:{item}"));
        slot.occupied = next.is_some();
        slot.tool_id = next;
    }
    let mut written = Vec::new();
    for (definition, source) in changes.values() {
        if *definition == source.definition {
            continue;
        }
        match state.library.replace(definition, source.revision) {
            Ok(saved) => written.push((&source.definition, saved.revision)),
            Err(error) => {
                for (original, revision) in written.into_iter().rev() {
                    state.library.replace(original, revision).map_err(library_error)?;
                }
                return Err(library_error(error));
            }
        }
    }
    Ok(())
}
