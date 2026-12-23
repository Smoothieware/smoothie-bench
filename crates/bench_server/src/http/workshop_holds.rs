//! The server tells a simulator whether the workshop holds the stock it has on its table (plan 20 section 23.1),
//! so that the first cut into loose stock raises `WKS_PART_NOT_HELD` whatever program changed the hold.
use super::session::{run, SessionHandle};
use super::Shared;
use bench_types::snapshot::ControlCommand;
use bench_workshop::model::{Hold, Location, Workshop};

/// The `UpdateWorkpiece` patch for the workpiece a session shows, when it is stock lying on a machine in `shop`.
fn hold_patch(shop: &Workshop, workpiece_id: &str) -> Option<String> {
    let item = shop.items.iter().find(|(id, _)| workpiece_id.strip_prefix("wk_") == Some(id.0.as_str()))?.1;
    if !matches!(item.location, Location::OnMachine { .. }) {
        return None;
    }
    let mut patch = serde_json::json!({ "is_held": item.state.hold != Hold::Resting });
    if let Location::OnMachine { machine, .. } = &item.location {
        if item.catalogue_id.starts_with("lathe_bar_") {
            let fitted: Vec<_> = shop.items.values()
                .filter(|part| matches!(&part.location, Location::OnMachine { machine: m, .. } if m == machine))
                .map(|part| &part.catalogue_id)
                .filter(|id| id.starts_with("rotary_holding_") || id.starts_with("lathe_tooling_"))
                .collect();
            patch["lathe_fittings"] = serde_json::json!(fitted);
        }
    }
    Some(patch.to_string())
}

async fn send(handle: &SessionHandle, workpiece_id: &str, patch: String) {
    let command = ControlCommand::UpdateWorkpiece { id: workpiece_id.to_owned(), patch };
    if let Err(error) = run(handle, command).await {
        eprintln!("the hold of {workpiece_id} did not reach session {}: {error:?}", handle.id);
    }
}

/// Reports the hold of every workshop stock a running session shows; `only` limits it to one workpiece.
pub(super) async fn report(state: &Shared, only: Option<&str>) {
    let mut shops = None;
    for handle in state.sessions.list() {
        let Some(workpiece) = handle.latest().and_then(|s| s.workpiece.as_ref().map(|w| w.id.clone())) else {
            continue;
        };
        if only.is_some_and(|wanted| wanted != workpiece) {
            continue;
        }
        // Most workshop edits happen without a simulator showing workshop stock.
        if !workpiece.starts_with("wk_") {
            continue;
        }
        let shops = shops.get_or_insert_with(|| {
            state
                .workshops
                .list()
                .unwrap_or_default()
                .iter()
                .filter_map(|id| state.workshops.get(id).ok())
                .collect::<Vec<_>>()
        });
        if let Some(patch) = shops.iter().find_map(|shop| hold_patch(shop, &workpiece)) {
            send(&handle, &workpiece, patch).await;
        }
    }
}

/// [`report`] without making the player's click wait for a busy simulator.
pub(super) fn report_later(state: &Shared) {
    let state = state.clone();
    tokio::spawn(async move { report(&state, None).await });
}
