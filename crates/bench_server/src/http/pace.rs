//! Session pacing status and the load-only duration-limited grant override.
use super::error::ApiError;
use super::session::{session, SessionHandle};
use super::{resolution, Shared};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bench_config::smoothie::utc_fields;
use bench_types::resolution::{FlowCause, FlowStateKind, ResolutionCommand};
use bench_types::snapshot::SessionState;
use serde_json::{json, Value};
use std::time::{Duration, UNIX_EPOCH};

pub(super) async fn get(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(status(&session(&state, &id)?)?))
}

fn status(handle: &SessionHandle) -> Result<Value, ApiError> {
    let snapshot = handle.latest().ok_or_else(|| ApiError::simulator_unavailable("no snapshot yet"))?;
    let flow = &snapshot.flow;
    let resolution = snapshot.resolution.as_ref();
    let recovering = matches!(snapshot.session.state, SessionState::Recovering);
    let primary = if recovering { Some(FlowCause::SimulatorRecovering) } else { flow.flow.primary };
    let since = UNIX_EPOCH + Duration::from_millis(flow.since_unix_ms);
    let (year, month, day, hour, minute, second) = utc_fields(since);
    let since = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z");
    let streams = handle.process.stream_samples();
    let mut causes = Vec::new();
    let mut boards = Vec::new();
    let state = if handle.is_replay {
        "not_live"
    } else {
        for cause in primary.iter().chain(&flow.flow.others) {
            causes.push(json!({"cause": cause, "since": since}));
        }
        for board in &snapshot.session.boards {
            let received = streams
                .current
                .iter()
                .find(|sample| {
                    sample.board_id == board.board_id && Some(sample.board_generation) == board.generation
                })
                .and_then(|sample| sample.input.as_ref())
                .and_then(|input| input.last_record_sim_time_us)
                .unwrap_or(0);
            boards.push(json!({
                "board_id": board.board_id,
                "sim_time_us": board.sim_time_us.max(received),
                "paced_limit_us": board.granted_us,
                "processed_sim_time_us": board.sim_time_us,
                "generation": board.generation,
                "dropped_records": board.dropped,
            }));
        }
        if recovering || flow.flow.state == FlowStateKind::Held {
            "held"
        } else if primary == Some(FlowCause::ProbePending) {
            "lockstep"
        } else {
            "running"
        }
    };
    Ok(json!({
        "session_id": handle.id,
        "state": state,
        "primary_cause": if handle.is_replay { None } else { primary },
        "causes": causes,
        "speed": snapshot.session.playback_speed,
        "window_us": if handle.is_replay || recovering { 0 } else { flow.flow.window_us },
        "boards": boards,
        "numbers": {
            "records_in_per_s": flow.records_in_per_s,
            "events_processed_per_s": flow.processed_per_s,
            "backlog_us": (flow.backlog_ms * 1000.0).round() as u64,
            "queue_fill": flow.queue_fill,
            "workpiece_memory_bytes": resolution.map_or(0, |stats| stats.memory_bytes),
            "memory_budget_bytes": resolution.map_or(0, |stats| stats.budget_bytes),
            "refine_queue": resolution.map_or(0, |stats| stats.refine_queue),
        },
        "suggestions": if handle.is_replay { &[] } else { flow.suggestions.as_slice() },
        "is_auto_resume": flow.resume_automatically,
        "recent": { "held_count_60s": flow.held_entries_last_minute },
    }))
}

pub(super) async fn resume_now(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    resolution::send(&handle, &ResolutionCommand::ResumeNow).await?;
    Ok(StatusCode::ACCEPTED)
}
