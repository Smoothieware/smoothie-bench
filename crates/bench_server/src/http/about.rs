//! `GET /version` and `GET /metrics` (spec 06 section 6.4).
use super::error::ApiError;
use super::Shared;
use crate::firmware_status::{firmware_status, pinned_revision};
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_types::api::API_VERSION;
use bench_types::ids::BoardId;
use bench_types::system::{BuildInfo, GpuInfo, VersionFirmware, VersionInfo};
use serde::Deserialize;
use std::collections::BTreeMap;

const FEATURES: [&str; 5] = ["boards", "sd_images", "workpiece_tridexel", "adaptive_resolution", "recording"];

/// `GET /version`.
pub async fn version(State(state): State<Shared>) -> Result<Json<VersionInfo>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let matches_lock = state
            .runtime
            .options()
            .is_some_and(|o| firmware_status(&o.firmware, o.is_unpinned_allowed).matches_lock);
        let renderer_gpu = state.renderer_gpu.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let renderer =
            renderer_gpu.values().find(|info| info.available).or_else(|| renderer_gpu.values().next());
        Json(VersionInfo {
            product: "smoothie-bench".into(),
            server_version: crate::VERSION.into(),
            api_version: API_VERSION,
            build: BuildInfo {
                commit: option_env!("SMOOTHIE_BENCH_COMMIT").map(str::to_owned),
                profile: if cfg!(debug_assertions) { "debug" } else { "release" }.into(),
            },
            firmware: VersionFirmware { revision: pinned_revision(), matches_lock },
            features: FEATURES
                .into_iter()
                .chain(renderer.map(|_| "camera_rendering"))
                .map(str::to_owned)
                .collect(),
            gpu: renderer.cloned().unwrap_or(GpuInfo {
                available: false,
                adapter: None,
                backend: None,
                software_fallback: false,
            }),
            is_api_lan_exposed: false,
        })
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))
}

fn gather(state: &Shared) -> Result<BTreeMap<String, f64>, ApiError> {
    #[allow(clippy::cast_precision_loss)]
    let number = |count: u64| count as f64;
    let mut values = state.counters.values();
    for process in super::system::processes(state)? {
        let kind = serde_json::to_value(process.kind).ok().and_then(|v| v.as_str().map(str::to_owned));
        let kind = kind.unwrap_or_default();
        *values.entry(format!("bench_process_restarts_total{{kind=\"{kind}\"}}")).or_default() +=
            f64::from(process.restarts);
        if let (Some(board), true) = (&process.subject, kind == "firmware") {
            let state_name =
                serde_json::to_value(process.state).ok().and_then(|v| v.as_str().map(str::to_owned));
            let state_name = state_name.unwrap_or_default();
            *values.entry(format!("bench_boards{{state=\"{state_name}\"}}")).or_default() += 1.0;
            let name = format!("bench_board_restarts_total{{board=\"{board}\"}}");
            values.insert(name, f64::from(process.restarts));
        }
    }
    let (boards, sessions) = state.sessions.metric_inputs();
    for (family, counts) in
        [("bench_records_total", boards.records), ("bench_records_dropped_total", boards.dropped)]
    {
        for (slot, count) in counts {
            let board = BoardId::from_index(slot);
            let name = format!("{family}{{board=\"{}\"}}", board.as_str());
            values.insert(name, number(count));
        }
    }
    for session in sessions {
        let id = &session.id;
        {
            let observed = session.process.metrics();
            for (&cause, duration) in &observed.held_ms {
                values.insert(
                    format!("bench_pace_held_seconds_total{{session=\"{id}\",cause=\"{}\"}}", cause.as_str()),
                    number(duration.total) / 1000.0,
                );
            }
        }
        let Some(snapshot) = session.latest() else { continue };
        let mut put = |name: &str, value: f64| {
            values.insert(format!("{name}{{session=\"{id}\"}}"), value);
        };
        put("bench_snapshots_total", number(snapshot.snapshot_id));
        put("bench_sim_lag_us", snapshot.flow.backlog_ms * 1000.0);
        put("bench_records_dropped_total", number(snapshot.flow.dropped_records));
        put("bench_events_total", number(snapshot.counters.events));
        if let Some(resolution) = &snapshot.resolution {
            put("bench_budget_bytes", number(resolution.budget_bytes));
            let refine_jobs = u64::from(resolution.refine_queue) + u64::from(resolution.refine_running);
            put("bench_refine_jobs", number(refine_jobs));
        }
        if let Some(counts) =
            snapshot.workpiece.as_ref().and_then(|stock| session.tiles.level_counts(stock.epoch))
        {
            for (level, count) in counts {
                values.insert(
                    format!("bench_tiles_by_level{{session=\"{id}\",level=\"{level}\"}}"),
                    number(count),
                );
            }
        }
        for cause in &snapshot.session.hold_causes {
            values.insert(format!("bench_pace_held{{session=\"{id}\",cause=\"{cause}\"}}"), 1.0);
        }
    }
    Ok(values)
}

/// `?format=prometheus`.
#[derive(Debug, Deserialize)]
pub struct MetricsQuery {
    format: Option<String>,
}

fn prometheus(values: &BTreeMap<String, f64>) -> String {
    let lines: Vec<String> = values.iter().map(|(name, value)| format!("{name} {value}\n")).collect();
    lines.concat()
}

/// `GET /metrics`: one object of named values, or the Prometheus text format.
pub async fn metrics(
    State(state): State<Shared>,
    Query(query): Query<MetricsQuery>,
) -> Result<Response, ApiError> {
    let values = tokio::task::spawn_blocking(move || gather(&state))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))??;
    Ok(match query.format.as_deref() {
        None | Some("json") => Json(values).into_response(),
        Some("prometheus") => {
            ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], prometheus(&values)).into_response()
        }
        Some(other) => {
            return Err(ApiError::new(
                axum::http::StatusCode::BAD_REQUEST,
                "invalid_request",
                format!("unknown format {other:?}"),
            ))
        }
    })
}
