//! Machine state (spec 06 section 6.9): `GET /sessions/{id}/state` returns the latest published `Snapshot`.
//! The handler reads the snapshot channel only; it never waits on the simulator.
use super::error::ApiError;
use super::session::{command_error, run, session, wait_within, SessionHandle};
use super::Shared;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_config::KinematicTreeDefinition;
use bench_types::api::{ForceInputRequest, ProbePacing, ProbeResults, ProbeSource};
use bench_types::snapshot::{ControlCommand, MachineStateView};
use bench_types::{BoardId, PinIndex};
use bench_wire::ipc::SimQuery;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::fmt::Write as _;

const MACHINE_FIELDS: &[&str] = &[
    "sim_time_us",
    "epoch",
    "axes",
    "actuators",
    "joint_values",
    "tool",
    "tool_pose",
    "tool_tip_mm",
    "pose_valid",
    "endstops",
    "probes",
    "inputs",
    "peripherals",
    "last_check",
];

/// Optional projection of the machine members in the current snapshot.
#[derive(Deserialize)]
pub struct StateQuery {
    fields: Option<String>,
}

fn projection(value: Option<&str>) -> Result<Option<Vec<&str>>, ApiError> {
    let Some(value) = value else { return Ok(None) };
    let mut selected = Vec::new();
    for name in value.split(',').map(str::trim) {
        if !MACHINE_FIELDS.contains(&name) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_field",
                format!("unknown machine field {name:?}"),
            ));
        }
        if !selected.contains(&name) {
            selected.push(name);
        }
    }
    Ok(Some(selected))
}

fn project(machine: &MachineStateView, fields: &[&str]) -> Result<Value, ApiError> {
    let mut source = serde_json::to_value(machine).map_err(|error| ApiError::internal(error.to_string()))?;
    let members =
        source.as_object_mut().ok_or_else(|| ApiError::internal("machine state is not an object"))?;
    let mut out = Map::new();
    for &name in fields {
        let value = match name {
            "tool_pose" => json!({
                "position_mm": machine.tool.tip_mm,
                "orientation": { "kind": "axis_direction", "direction": machine.tool.axis }
            }),
            "tool_tip_mm" => json!(machine.tool.tip_mm),
            _ => members
                .remove(name)
                .ok_or_else(|| ApiError::internal(format!("machine state omitted {name}")))?,
        };
        out.insert(name.to_owned(), value);
    }
    Ok(Value::Object(out))
}

/// A session whose simulator is still starting has no snapshot for a moment: wait for the first one instead of
/// answering 503, which browsers log as an error even when the caller retries.
async fn first_snapshot(handle: &SessionHandle) -> Option<std::sync::Arc<bench_types::snapshot::Snapshot>> {
    let mut snapshots = handle.snapshots.clone();
    let seen = tokio::time::timeout(std::time::Duration::from_secs(8), snapshots.wait_for(Option::is_some)).await;
    let seen = seen.ok()?.ok()?;
    seen.clone()
}

/// `GET /sessions/{id}/state`.
pub async fn state(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<StateQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let first = match handle.latest() {
        Some(snapshot) => Some(snapshot),
        None => first_snapshot(&handle).await,
    };
    let snapshot =
        first.ok_or_else(|| ApiError::simulator_unavailable("the simulator has not published a snapshot yet"))?;
    let mut response = if let Some(fields) = projection(query.fields.as_deref())? {
        let machine = snapshot.machine.as_ref().map(|machine| project(machine, &fields)).transpose()?;
        let mut value =
            serde_json::to_value(snapshot.as_ref()).map_err(|error| ApiError::internal(error.to_string()))?;
        value["machine"] = machine.unwrap_or(Value::Null);
        Json(value).into_response()
    } else {
        // Serialises by reference: no deep copy of the whole snapshot.
        Json(snapshot.as_ref()).into_response()
    };
    if let Ok(value) = HeaderValue::from_str(&snapshot.snapshot_id.to_string()) {
        response.headers_mut().insert("x-snapshot-id", value);
    }
    if let Ok(value) = HeaderValue::from_str(&snapshot.sim_time_us.to_string()) {
        response.headers_mut().insert("x-sim-time-us", value);
    }
    Ok(response)
}

#[derive(Deserialize)]
pub(super) struct HistoryQuery {
    from_us: Option<u64>,
    to_us: Option<u64>,
    every_us: Option<u64>,
    fields: Option<String>,
}

pub(super) async fn history(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<Value>, ApiError> {
    let handle = session(&state, &id)?;
    tokio::task::spawn_blocking(move || history_response(&handle, &query))
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?
}

fn history_response(handle: &SessionHandle, query: &HistoryQuery) -> Result<Json<Value>, ApiError> {
    let fields = projection(query.fields.as_deref())?;
    let every_us = query.every_us.unwrap_or(33_333);
    if every_us == 0 {
        return Err(ApiError::validation(
            "/every_us",
            "invalid_interval",
            "the sampling interval must be positive",
        ));
    }
    if query.from_us.zip(query.to_us).is_some_and(|(from, to)| from > to) {
        return Err(ApiError::validation("/from_us", "invalid_range", "from_us must be at or before to_us"));
    }
    let history = handle.process.history();
    let bounds = history.bounds();
    let unavailable = || {
        ApiError::new(
            StatusCode::RANGE_NOT_SATISFIABLE,
            "range_not_available",
            "the requested simulated time range is not retained",
        )
        .with_details(json!({
            "available_from_us": bounds.map(|(from, _)| from),
            "available_to_us": bounds.map(|(_, to)| to),
        }))
    };
    let (oldest, newest) = bounds.ok_or_else(unavailable)?;
    let from_us = query.from_us.unwrap_or(oldest);
    let to_us = query.to_us.unwrap_or(newest);
    if !(oldest..=newest).contains(&from_us) || !(oldest..=newest).contains(&to_us) {
        return Err(unavailable());
    }
    let samples = history.select(from_us, to_us, every_us);
    drop(history);
    let items = samples
        .into_iter()
        .map(|sample| {
            let machine = fields.as_deref().map_or_else(
                || {
                    serde_json::to_value(sample.machine.as_ref())
                        .map_err(|error| ApiError::internal(error.to_string()))
                },
                |fields| project(&sample.machine, fields),
            )?;
            Ok::<_, ApiError>(json!({
                "sim_time_us": sample.sim_time_us,
                "generation": sample.generation,
                "snapshot_id": sample.snapshot_id,
                "machine": machine,
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({ "items": items, "from_us": from_us, "to_us": to_us })))
}

pub(super) async fn kinematic_tree(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<KinematicTreeDefinition>, ApiError> {
    let result = query_sim(&session(&state, &id)?, SimQuery::KinematicTree).await?;
    serde_json::from_str(&result).map(Json).map_err(|error| ApiError::internal(error.to_string()))
}

pub(super) async fn machine_definition(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let result = query_sim(&session(&state, &id)?, SimQuery::MachineDefinition).await?;
    Ok(json_response(result))
}

#[derive(Deserialize)]
pub(super) struct PathQuery {
    from_us: Option<u64>,
    to_us: Option<u64>,
    max_points: Option<u16>,
}

pub(super) async fn tool_path(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Result<Response, ApiError> {
    let from_us = query.from_us.unwrap_or(0);
    let to_us = query.to_us.unwrap_or(u64::MAX);
    let max_points = query.max_points.unwrap_or(20_000);
    if from_us > to_us {
        return Err(ApiError::validation("/from_us", "invalid_range", "from_us must be at or before to_us"));
    }
    if !(1..=20_000).contains(&max_points) {
        return Err(ApiError::validation("/max_points", "invalid_limit", "max_points must be in 1..=20000"));
    }
    let result = query_sim(&session(&state, &id)?, SimQuery::ToolPath { from_us, to_us, max_points }).await?;
    Ok(json_response(result))
}

fn json_response(body: String) -> Response {
    ([(axum::http::header::CONTENT_TYPE, "application/json")], body).into_response()
}

#[derive(Deserialize)]
pub(super) struct WarningQuery {
    generation: Option<u32>,
    from_index: Option<u64>,
}

/// Retained occurrences after a lost or interrupted warning subscription.
pub(super) async fn warning_history(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<WarningQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let result = query_sim(
        &handle,
        SimQuery::WarningHistory { generation: query.generation, from_index: query.from_index.unwrap_or(0) },
    )
    .await?;
    Ok(json_response(result))
}

#[derive(Deserialize)]
pub(super) struct DensityQuery {
    from_us: Option<u64>,
    to_us: Option<u64>,
    bins: Option<u16>,
}

pub(super) async fn playback_density(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<DensityQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let from_us = query.from_us.unwrap_or(0);
    let to_us = query.to_us.unwrap_or_else(|| handle.latest().map_or(0, |s| s.session.max_sim_time_us));
    let bins = query.bins.unwrap_or(200);
    if from_us > to_us {
        return Err(ApiError::validation("/from_us", "invalid_range", "from_us must be at or before to_us"));
    }
    if !(1..=2000).contains(&bins) {
        return Err(ApiError::validation("/bins", "invalid_limit", "bins must be in 1..=2000"));
    }
    let result = query_sim(&handle, SimQuery::PlaybackDensity { from_us, to_us, bins }).await?;
    Ok(json_response(result))
}

/// `GET /sessions/{id}/inputs`.
pub async fn driven_inputs(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    Ok(json_response(query_sim(&handle, SimQuery::DrivenInputs).await?))
}

/// `PUT /sessions/{id}/inputs/{board}/{pin}`.
pub async fn force_input(
    State(state): State<Shared>,
    Path((id, board, pin)): Path<(String, String, String)>,
    Json(request): Json<ForceInputRequest>,
) -> Result<StatusCode, ApiError> {
    if request.level > 1 {
        return Err(ApiError::validation("/level", "invalid_level", "level must be 0 or 1"));
    }
    change_input(&state, &id, &board, &pin, |board, pin| ControlCommand::SetInputOverride {
        board,
        pin,
        level: Some(request.level == 1),
    })
    .await
}

/// `DELETE /sessions/{id}/inputs/{board}/{pin}`.
pub async fn release_input(
    State(state): State<Shared>,
    Path((id, board, pin)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    change_input(&state, &id, &board, &pin, |board, pin| ControlCommand::SetInputOverride {
        board,
        pin,
        level: None,
    })
    .await
}

/// `PUT /sessions/{id}/inputs/{board}/{pin}/firmware_idle`.
pub async fn firmware_idle_input(
    State(state): State<Shared>,
    Path((id, board, pin)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    change_input(&state, &id, &board, &pin, |board, pin| ControlCommand::SetInputFirmwareIdle { board, pin })
        .await
}

async fn change_input(
    state: &Shared,
    id: &str,
    board: &str,
    pin: &str,
    command: impl FnOnce(BoardId, PinIndex) -> ControlCommand,
) -> Result<StatusCode, ApiError> {
    let handle = session(state, id)?;
    if handle.is_replay {
        return Err(ApiError::new(StatusCode::CONFLICT, "not_live", "replay inputs cannot be overridden"));
    }
    let missing = || {
        ApiError::not_found("input_not_found", format!("{board}:{pin} is not a bench-driven firmware input"))
    };
    let board = BoardId::parse(board).ok_or_else(missing)?;
    let pin = PinIndex::from_name(pin)
        .or_else(|| pin.parse::<u8>().ok().filter(|number| *number < PinIndex::COUNT).map(PinIndex))
        .ok_or_else(missing)?;
    run(&handle, command(board, pin)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Inclusive cursor of the first retained probe result to return.
#[derive(Deserialize)]
pub struct ProbeResultsQuery {
    #[serde(default)]
    since_index: u64,
}

/// `GET /sessions/{id}/probe_results`.
pub async fn probe_results(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<ProbeResultsQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    Ok(json_response(query_sim(&handle, SimQuery::ProbeResults { since_index: query.since_index }).await?))
}

/// `GET /sessions/{id}/probe_results/summary?since_index=`: derived grid and edge-find analyses.
pub async fn probe_summary(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<ProbeResultsQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let json = query_sim(&handle, SimQuery::ProbeResults { since_index: query.since_index }).await?;
    let results: ProbeResults =
        serde_json::from_str(&json).map_err(|error| ApiError::internal(error.to_string()))?;
    let summary = serde_json::to_string(&crate::probe_summary::summarise(&results.items))
        .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(json_response(summary))
}

/// `GET /sessions/{id}/probe_results.csv`.
pub async fn probe_results_csv(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<ProbeResultsQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    let json = query_sim(&handle, SimQuery::ProbeResults { since_index: query.since_index }).await?;
    let results: ProbeResults =
        serde_json::from_str(&json).map_err(|error| ApiError::internal(error.to_string()))?;
    let mut csv = String::from(
        "index,sim_time_us,x_mm,y_mm,z_mm,is_contact,source,probe_id,expected_surface_mm,deviation_mm,body_id,pacing_mode,applied_from_us,applied_until_us,lateness_us,error_mm,error_budget_mm,normal_x,normal_y,normal_z,material,tool_id,tool_length_mm,effective_resolution_um,applied_at_us,first_read_at_us,contact_tolerance_um,display_normal_x,display_normal_y,display_normal_z\r\n",
    );
    let quote = |value: &str| format!("\"{}\"", value.replace('"', "\"\""));
    let number = |value: Option<f64>| value.map(|number| number.to_string()).unwrap_or_default();
    let timestamp = |value: Option<u64>| value.map(|number| number.to_string()).unwrap_or_default();
    for row in results.items {
        let [x, y, z] = row.position_mm;
        let source = match row.source {
            ProbeSource::Probe => "probe",
            ProbeSource::Endstop => "endstop",
            ProbeSource::ToolSetter => "tool_setter",
        };
        let _ = write!(
            csv,
            "{},{},{x},{y},{z},{},{source},{},{},{},{}",
            row.index,
            row.sim_time_us,
            row.is_contact,
            quote(&row.probe_id),
            number(row.expected_surface_mm),
            number(row.deviation_mm),
            row.body_id.as_deref().map(&quote).unwrap_or_default(),
        );
        if let Some(timing) = &row.timing {
            let mode = match timing.pacing_mode {
                ProbePacing::Lockstep => "lockstep",
                ProbePacing::Lookahead => "lookahead",
            };
            let _ = write!(
                csv,
                ",{mode},{},{},{},{},{}",
                timing.applied_from_us,
                timing.applied_until_us,
                timing.lateness_us,
                number(timing.error_mm),
                number(timing.error_budget_mm),
            );
        } else {
            csv.push_str(",,,,,,");
        }
        if let Some([nx, ny, nz]) = row.normal {
            let _ = write!(csv, ",{nx},{ny},{nz}");
        } else {
            csv.push_str(",,,");
        }
        csv.push(',');
        if let Some(material) = row.material {
            csv.push_str(&quote(&material));
        }
        if let Some(tool) = row.tool_length {
            let _ = write!(csv, ",{},{}", quote(&tool.tool_id), tool.length_mm);
        } else {
            csv.push_str(",,");
        }
        let applied = row.timing.as_ref().and_then(|timing| timing.applied_at_us);
        let read = row.timing.as_ref().and_then(|timing| timing.first_read_at_us);
        let _ = write!(
            csv,
            ",{},{},{},{}",
            number(row.effective_resolution_um),
            timestamp(applied),
            timestamp(read),
            number(row.contact_tolerance_um),
        );
        if let Some([nx, ny, nz]) = row.display_normal {
            let _ = write!(csv, ",{nx},{ny},{nz}");
        } else {
            csv.push_str(",,,");
        }
        csv.push_str("\r\n");
    }
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response())
}

/// `PUT /sessions/{id}/probe_pacing`. The JSON string selects `lockstep` or `lookahead`.
pub async fn set_probe_pacing(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(mode): Json<ProbePacing>,
) -> Result<Json<ProbePacing>, ApiError> {
    let handle = session(&state, &id)?;
    run(&handle, ControlCommand::SetProbePacing(mode)).await?;
    Ok(Json(mode))
}

/// `DELETE /sessions/{id}/probe_results`.
pub async fn clear_probe_results(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let handle = session(&state, &id)?;
    run(&handle, ControlCommand::ClearProbeResults).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn query_sim(handle: &SessionHandle, query: SimQuery) -> Result<String, ApiError> {
    // A warning journal can sit behind a stock rebuild. Wait for the same
    // request rather than flooding a busy simulator with duplicate reads.
    let limit = if matches!(&query, SimQuery::WarningHistory { .. }) {
        std::time::Duration::from_secs(30)
    } else {
        super::session::COMMAND_TIMEOUT
    };
    match wait_within(handle, async { handle.commands.query(query).await }, limit).await? {
        Ok(Ok(Ok(json))) => Ok(json),
        Ok(Ok(Err(error))) => Err(command_error(&error)),
        Ok(Err(_)) => Err(ApiError::simulator_unavailable("the simulator went away before answering")),
        Err(_) => Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "simulator_stalled",
            "the simulator did not answer the query",
        )),
    }
}
