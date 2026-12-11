//! Per-board measurements from the simulator's periodic progress reports.
use super::error::ApiError;
use super::session::session;
use super::Shared;
use axum::extract::{Path, State};
use axum::Json;
use bench_wire::ipc::BoardTimeEntry;
use serde_json::{json, Value};

pub(super) async fn get(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let handle = session(&state, &id)?;
    let samples = handle.process.stream_samples();
    let items: Vec<_> = samples
        .current
        .iter()
        .map(|board| {
            let previous = samples.previous.iter().find(|old| {
                old.board_id == board.board_id
                    && old.board_generation == board.board_generation
                    && old.stream_epoch == board.stream_epoch
            });
            item(board, previous)
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

fn item(board: &BoardTimeEntry, previous: Option<&BoardTimeEntry>) -> Value {
    let rate = |start: u64, end: u64| {
        let elapsed = board.sampled_at_us.checked_sub(previous?.sampled_at_us)?;
        let count = end.checked_sub(start)?;
        (elapsed > 0).then(|| count as f64 * 1_000_000.0 / elapsed as f64)
    };
    let input = board.input.as_ref();
    let input_rate = |field: fn(&bench_wire::ipc::BoardStreamInput) -> u64| {
        let end = field(input?);
        let start = field(previous?.input.as_ref()?);
        rate(start, end)
    };
    let events_per_s = if input.is_some() {
        input_rate(|sample| sample.events)
    } else {
        previous.and_then(|sample| rate(sample.records, board.records))
    };
    json!({
        "board_id": board.board_id,
        "generation": board.board_generation,
        "records_per_s": input_rate(|sample| sample.records),
        "events_per_s": events_per_s,
        "bytes_per_s": input_rate(|sample| sample.bytes),
        "records_total": input.map(|sample| sample.records),
        "dropped_records": board.dropped,
        "last_record_sim_time_us": input.and_then(|sample| sample.last_record_sim_time_us).or(Some(board.sim_time_us)),
        "last_full_state_sim_time_us": input.and_then(|sample| sample.last_full_state_sim_time_us).or(board.last_applied_full_state_us),
        "declared_actuators": board.declared_actuators,
        "declared_pins": board.declared_pins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_wire::ipc::BoardStreamInput;

    #[test]
    fn rate_is_per_wall_second_of_the_same_generation() {
        let sample = |sampled_at_us, records| BoardTimeEntry {
            board_id: "board2".into(),
            board_generation: 3,
            stream_epoch: 0,
            sim_time_us: 55,
            paced_limit_us: 100,
            records,
            dropped: 1,
            input: Some(BoardStreamInput {
                records,
                events: records * 2,
                bytes: records * 20,
                last_record_sim_time_us: Some(60),
                last_full_state_sim_time_us: Some(37),
            }),
            sampled_at_us,
            last_applied_full_state_us: Some(36),
            declared_actuators: 4,
            declared_pins: 15,
        };
        let old = sample(200_000, 10);
        let new = sample(450_000, 60);
        let status = item(&new, Some(&old));
        assert_eq!(status["records_total"], 60);
        assert_eq!(status["records_per_s"], 200.0);
        assert_eq!(status["events_per_s"], 400.0);
        assert_eq!(status["bytes_per_s"], 4000.0);
        assert_eq!(status["last_record_sim_time_us"], 60);
        assert_eq!(status["last_full_state_sim_time_us"], 37);
        assert!(item(&new, None)["records_per_s"].is_null());
    }
}
