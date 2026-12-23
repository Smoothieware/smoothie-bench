//! The server moves stock in a simulator when the workshop nudges it on a table (plan 20 section 23.1), and puts
//! a nudged stock back where it was left when the simulator creates it again.
use super::error::ApiError;
use super::session::{run, SessionHandle};
use super::Shared;
use bench_types::snapshot::ControlCommand;
use bench_types::workpiece::WorkpieceSummary;
use bench_workshop::command::{Command, CommandBatch};
use bench_workshop::model::{ItemId, Location, Workshop};
use bench_workshop::table_place::TablePlacement;
use std::time::Duration;

/// Nudges are applied one at a time, so that each one starts from where the last one left the stock.
pub(super) static ORDER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn showing(state: &Shared, workpiece_id: &str) -> Option<(SessionHandle, WorkpieceSummary)> {
    state.sessions.list().into_iter().find_map(|handle| {
        let piece = handle.latest().and_then(|s| s.workpiece.clone()).filter(|w| w.id == workpiece_id)?;
        Some((handle, piece))
    })
}

/// Moves the corner by `shift` and, when `turn` is given, sets the turn about Z; returns once a snapshot shows it.
async fn place(
    handle: &SessionHandle,
    piece: &WorkpieceSummary,
    shift: [f64; 2],
    turn: Option<f64>,
) -> Result<(), ApiError> {
    let [x, y, z] = piece.origin_in_machine_mm;
    let origin = [x + shift[0], y + shift[1], z];
    let mut patch = serde_json::json!({ "origin_in_machine_mm": origin });
    if let Some(turn) = turn {
        patch["orientation_deg"] = serde_json::json!([0.0, 0.0, turn]);
    }
    let command = ControlCommand::UpdateWorkpiece { id: piece.id.clone(), patch: patch.to_string() };
    run(handle, command).await?;
    for _ in 0..100 {
        let latest = handle.latest().and_then(|s| s.workpiece.clone()).filter(|w| w.id == piece.id);
        let has_arrived = latest.is_some_and(|w| {
            (w.origin_in_machine_mm[0] - origin[0]).abs() < 1e-9
                && (w.origin_in_machine_mm[1] - origin[1]).abs() < 1e-9
                && (turn.is_none() || w.epoch != piece.epoch)
        });
        if has_arrived {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(ApiError::simulator_unavailable("the stock was moved but no snapshot described it in time"))
}

fn placement_of(shop: &Workshop, item_id: &ItemId) -> TablePlacement {
    shop.items.get(item_id).and_then(|item| item.state.table_placement).unwrap_or_default()
}

/// Gives the running simulators every nudge that happened between `before` and `after`.
///
/// # Errors
/// The simulator's refusal, for example for stock that was already machined and cannot be turned.
pub(super) async fn follow(state: &Shared, before: &Workshop, after: &Workshop) -> Result<(), ApiError> {
    for (item_id, item) in &after.items {
        if !matches!(item.location, Location::OnMachine { .. }) || !before.items.contains_key(item_id) {
            continue;
        }
        let (old, new) = (placement_of(before, item_id), placement_of(after, item_id));
        if old == new {
            continue;
        }
        let Some((handle, piece)) = showing(state, &format!("wk_{}", item_id.0)) else { continue };
        let shift = [new.shift_x_mm - old.shift_x_mm, new.shift_y_mm - old.shift_y_mm];
        #[allow(clippy::float_cmp)] // Only an actually different turn rebuilds the stock.
        let turn = (old.turn_deg != new.turn_deg).then_some(new.turn_deg);
        place(&handle, &piece, shift, turn).await?;
    }
    super::workshop_rack::follow(state, before, after)
}

/// Applies the remembered nudge to stock a simulator has just created at the corner the machine gives it.
/// A restored shape already carries its turn, so only the shift is applied and the remembered turn starts again
/// from the saved shape.
pub(super) async fn put_back(state: &Shared, workpiece_id: &str, is_restored_shape: bool) {
    let Some(item_id) = workpiece_id.strip_prefix("wk_").map(|id| ItemId(id.to_owned())) else { return };
    let shops = state.workshops.list().unwrap_or_default();
    let remembered = shops.into_iter().find_map(|id| {
        let shop = state.workshops.get(&id).ok()?;
        let wanted = shop.items.get(&item_id)?.state.table_placement?;
        Some((id, shop.revision, wanted))
    });
    let (Some((shop_id, revision, wanted)), Some((handle, piece))) =
        (remembered, showing(state, workpiece_id))
    else {
        return;
    };
    let turn = (!is_restored_shape && wanted.turn_deg != 0.0).then_some(wanted.turn_deg);
    if let Err(error) = place(&handle, &piece, [wanted.shift_x_mm, wanted.shift_y_mm], turn).await {
        eprintln!("{workpiece_id} was not put back where it was left: {error:?}");
    }
    if is_restored_shape && wanted.turn_deg != 0.0 {
        let step = TablePlacement { turn_deg: -wanted.turn_deg, ..TablePlacement::default() };
        let batch = CommandBatch {
            command_id: format!("turn-saved-{}-{revision}", item_id.0),
            commands: vec![Command::NudgeOnTable { item_id, step }],
        };
        if let Err(error) = state.workshops.apply(&shop_id, &batch, None) {
            eprintln!("the turn of {workpiece_id} could not be reset: {error}");
        }
    }
}
