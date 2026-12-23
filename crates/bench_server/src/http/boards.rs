//! Board definitions and ports (spec 06 sections 6.6.1 to 6.6.3).
use super::definition_writes::merge;
use super::definitions::library_error;
use super::error::ApiError;
use super::Shared;
use crate::board_store::{etag, StoreError};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_boards::ports::{default_port_map, is_lan_bind, validate_ports, PortContext};
use bench_config::board_api::{
    BoardState, BoardStatus, BoardUrl, BoardView, CreateBoardRequest, InitialFiles, PortSeverity,
    PortValidation, SetPortsRequest, ValidatePortsRequest,
};
use bench_config::smoothie::{generate_config, generate_simulation_ini, makera_tool_slots, utc_fields};
use bench_config::{BoardDefinition, PortMap, SdBacking};
use bench_types::snapshot::BoardDeclarationsView;
use bench_types::BoardId;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::SystemTime;

pub(super) fn store_error(error: &StoreError) -> ApiError {
    match error {
        StoreError::NotFound(_) => ApiError::not_found("board_not_found", error.to_string()),
        StoreError::Exists(_) => ApiError::new(StatusCode::CONFLICT, "board_exists", error.to_string()),
        StoreError::Full => ApiError::new(StatusCode::CONFLICT, "limit_reached", error.to_string()),
        StoreError::Io(_) => ApiError::internal(error.to_string()),
    }
}

pub(super) fn parse(id: &str) -> Result<BoardId, ApiError> {
    BoardId::parse(id).ok_or_else(|| ApiError::invalid_id(id))
}

/// The live session of the board's machine.
fn session_of(state: &Shared, definition: &BoardDefinition) -> Option<String> {
    let machine = definition.machine_id.as_str();
    state.sessions.list().into_iter().find(|s| s.machine_id == machine).map(|s| s.id)
}

pub(super) fn is_active(state: &Shared, board: &BoardId) -> bool {
    matches!(state.runtime.status(board).state, Some(found) if found != BoardState::Failed)
}

pub(super) fn require_stopped(state: &Shared, board: &BoardId) -> Result<(), ApiError> {
    if is_active(state, board) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "board_running",
            format!("{} is running", board.as_str()),
        ));
    }
    Ok(())
}

fn urls(ports: &PortMap) -> Vec<BoardUrl> {
    let is_lan = is_lan_bind(&ports.bind);
    ports
        .redirects
        .iter()
        .map(|r| {
            let scheme = if r.name == "ws" { "ws" } else { "http" };
            // The loopback form, which also reaches a listener on every interface.
            let host = if ports.bind == "0.0.0.0" { "127.0.0.1" } else { ports.bind.as_str() };
            BoardUrl { name: r.name.clone(), url: format!("{scheme}://{host}:{}/", r.host_port), is_lan }
        })
        .collect()
}

fn status_of(state: &Shared, definition: &BoardDefinition) -> BoardStatus {
    let run = state.runtime.status(&definition.board_id);
    BoardStatus {
        board_id: definition.board_id.clone(),
        state: run.state.unwrap_or(BoardState::Stopped),
        pid: run.pid,
        started_at: run.started_at,
        restarts: run.restarts,
        last_exit: run.last_exit,
        ports: definition.ports.clone(),
        emulation: run.emulation,
    }
}

pub(super) fn view(state: &Shared, definition: BoardDefinition) -> BoardView {
    BoardView {
        status: status_of(state, &definition),
        urls: urls(&definition.ports),
        is_lan_exposed: is_lan_bind(&definition.ports.bind),
        session_id: session_of(state, &definition),
        definition,
    }
}

fn tagged(state: &Shared, definition: BoardDefinition, status: StatusCode) -> Result<Response, ApiError> {
    let tag = etag(&definition).map_err(|e| store_error(&e))?;
    let location = format!("/api/v1/boards/{}", definition.board_id.as_str());
    let mut response = (status, Json(view(state, definition))).into_response();
    let headers = response.headers_mut();
    let value = |text: String| HeaderValue::from_str(&text).map_err(|e| ApiError::internal(e.to_string()));
    headers.insert(header::ETAG, value(format!("\"{tag}\""))?);
    if status == StatusCode::CREATED {
        headers.insert(header::LOCATION, value(location)?);
    }
    Ok(response)
}

fn context(state: &Shared, board: Option<&BoardId>) -> Result<PortContext, ApiError> {
    let mut context = PortContext { api_port: state.config.api_port, ..PortContext::default() };
    for other in state.boards.list().map_err(|e| store_error(&e))? {
        if Some(&other.board_id) != board {
            context.others.push((other.board_id, other.ports));
        } else if is_active(state, &other.board_id) {
            context.own_listening = other.ports.redirects.iter().map(|r| r.host_port).collect();
        }
    }
    Ok(context)
}

/// Refuses a map with errors, and a non-loopback bind without the opt-in.
fn require_ports(
    state: &Shared,
    board: &BoardId,
    ports: &PortMap,
    acknowledged: bool,
) -> Result<(), ApiError> {
    let issues = validate_ports(ports, &context(state, Some(board))?);
    if issues.iter().any(|i| i.severity == PortSeverity::Error) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "the port map cannot be used",
        )
        .with_details(json!({ "issues": issues })));
    }
    if is_lan_bind(&ports.bind) && !acknowledged {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "lan_bind_not_acknowledged",
            "a bind address other than loopback needs acknowledge_lan_exposure",
        ));
    }
    Ok(())
}

/// `GET /boards`.
pub async fn list(State(state): State<Shared>) -> Result<Json<Value>, ApiError> {
    let boards = state.boards.list().map_err(|e| store_error(&e))?;
    let items: Vec<BoardView> = boards.into_iter().map(|b| view(&state, b)).collect();
    Ok(Json(json!({ "items": items })))
}

/// `GET /boards/{id}`.
pub async fn get_board(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let definition = state.boards.read(&parse(&id)?).map_err(|e| store_error(&e))?;
    tagged(&state, definition, StatusCode::OK)
}

/// `GET /boards/{id}/status`.
pub async fn status(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<BoardStatus>, ApiError> {
    let definition = state.boards.read(&parse(&id)?).map_err(|e| store_error(&e))?;
    Ok(Json(status_of(&state, &definition)))
}

/// `GET /boards/{id}/declarations`: what the running firmware declared; empty while the board does not run.
pub async fn declarations(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<BoardDeclarationsView>, ApiError> {
    let board = parse(&id)?;
    state.boards.read(&board).map_err(|e| store_error(&e))?;
    Ok(Json(state.runtime.declarations(&board).unwrap_or_default()))
}

/// `POST /boards`.
pub async fn create(
    State(state): State<Shared>,
    Json(request): Json<CreateBoardRequest>,
) -> Result<Response, ApiError> {
    let definition = add_board(&state, request)?;
    tagged(&state, definition, StatusCode::CREATED)
}

/// Stores a new board and prepares its card.
pub(super) fn add_board(state: &Shared, request: CreateBoardRequest) -> Result<BoardDefinition, ApiError> {
    let machine = state.library.read(request.machine_id.as_str()).map_err(library_error)?.definition;
    let _lock = state.boards.lock();
    let board_id = match request.board_id {
        Some(id) if state.boards.folder(&id).exists() => {
            return Err(store_error(&StoreError::Exists(id.as_str().into())))
        }
        Some(id) => id,
        None => state.boards.free_id().map_err(|e| store_error(&e))?,
    };
    let ports = request.ports.unwrap_or_else(|| default_port_map(&board_id, state.config.board_port_base));
    require_ports(state, &board_id, &ports, request.acknowledge_lan_exposure)?;
    // Generated before anything is written, so a refusal leaves no half board.
    let files = match request.initial_files {
        InitialFiles::None => None,
        InitialFiles::Generate => Some((
            generate_config(&machine, &board_id)
                .map_err(|e| ApiError::validation("/initial_files", "generator", e.to_string()))?,
            generate_simulation_ini(&machine, &board_id),
        )),
    };
    let definition = BoardDefinition {
        board_id,
        machine_id: request.machine_id,
        name: request.name,
        sd: request.sd.unwrap_or(SdBacking::Folder),
        ports,
        mac: None,
        autostart: request.autostart,
    };
    // An image card is built after its files exist.
    let image = match definition.sd {
        SdBacking::Image { size_mib } => Some(size_mib),
        SdBacking::Folder => None,
    };
    state.boards.write(&definition).map_err(|e| store_error(&e))?;
    if let Some((config, simulation)) = files {
        let card = state.boards.folder(&definition.board_id).join("sd");
        let write = |name: &str, text: &str| {
            std::fs::write(card.join(name), text).map_err(|e| ApiError::internal(format!("{name}: {e}")))
        };
        write("config.ini", &config)?;
        if let Some(slots) = makera_tool_slots(&machine) {
            write("custom_tool_slots.txt", &slots)?;
        }
        if let Some(simulation) = simulation {
            write("simulation.ini", &simulation)?;
        }
    }
    if let Some(size_mib) = image {
        let folder = state.boards.folder(&definition.board_id);
        if let Err(error) = bench_boards::card_images::create(&folder, size_mib) {
            // The board folder was created by this request: setting it aside leaves no half board.
            let _ = state.boards.remove(&definition.board_id, true, "");
            return Err(ApiError::validation("/sd", "image", error.to_string()));
        }
    }
    Ok(definition)
}

fn require_match(headers: &HeaderMap, current: &BoardDefinition) -> Result<(), ApiError> {
    let tag = etag(current).map_err(|e| store_error(&e))?;
    let given = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()).map(|v| v.trim_matches('"'));
    if given != Some(tag.as_str()) {
        return Err(ApiError::new(
            StatusCode::PRECONDITION_FAILED,
            "stale_revision",
            "If-Match must name the current ETag of the board",
        )
        .with_details(json!({ "current_etag": tag })));
    }
    Ok(())
}

/// Checks and stores `next` in place of `current`.
fn store_change(
    state: &Shared,
    current: &BoardDefinition,
    next: BoardDefinition,
    acknowledged: bool,
) -> Result<Response, ApiError> {
    if next.board_id != current.board_id {
        return Err(ApiError::validation("/board_id", "immutable", "the board id cannot change"));
    }
    if next.sd != current.sd {
        return Err(ApiError::validation("/sd", "immutable", "change the backing with the sd/image routes"));
    }
    if next.machine_id != current.machine_id {
        require_stopped(state, &current.board_id)?;
        state.library.read(next.machine_id.as_str()).map_err(library_error)?;
    }
    if next.ports != current.ports {
        // An address already acknowledged stays acknowledged.
        let acknowledged = acknowledged || next.ports.bind == current.ports.bind;
        require_ports(state, &current.board_id, &next.ports, acknowledged)?;
    }
    state.boards.write(&next).map_err(|e| store_error(&e))?;
    tagged(state, next, StatusCode::OK)
}

/// `PUT /boards/{id}`.
pub async fn replace(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(next): Json<BoardDefinition>,
) -> Result<Response, ApiError> {
    let board = parse(&id)?;
    let _lock = state.boards.lock();
    let current = state.boards.read(&board).map_err(|e| store_error(&e))?;
    require_match(&headers, &current)?;
    store_change(&state, &current, next, false)
}

/// `PATCH /boards/{id}`: a merge patch on `name`, `autostart` and `ports`.
pub async fn patch(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(change): Json<Value>,
) -> Result<Response, ApiError> {
    let board = parse(&id)?;
    let fields = change.as_object().ok_or_else(|| ApiError::validation("", "type", "an object"))?;
    if let Some(other) = fields.keys().find(|k| !["name", "autostart", "ports"].contains(&k.as_str())) {
        let pointer = format!("/{other}");
        return Err(ApiError::validation(&pointer, "immutable", "only name, autostart and ports"));
    }
    let _lock = state.boards.lock();
    let current = state.boards.read(&board).map_err(|e| store_error(&e))?;
    require_match(&headers, &current)?;
    let mut value = serde_json::to_value(&current).map_err(|e| ApiError::internal(e.to_string()))?;
    merge(&mut value, change);
    let next =
        serde_json::from_value(value).map_err(|e| ApiError::validation("", "invalid", e.to_string()))?;
    store_change(&state, &current, next, false)
}

/// Query of `DELETE /boards/{id}`.
#[derive(Debug, Deserialize)]
pub struct RemoveQuery {
    /// Delete the folder instead of keeping it.
    #[serde(default)]
    purge: bool,
}

/// `DELETE /boards/{id}`.
pub async fn remove(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<RemoveQuery>,
) -> Result<StatusCode, ApiError> {
    let board = parse(&id)?;
    let _lock = state.boards.lock();
    state.boards.read(&board).map_err(|e| store_error(&e))?;
    require_stopped(&state, &board)?;
    let (year, month, day, hour, minute, second) = utc_fields(SystemTime::now());
    let stamp = format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}");
    state.boards.remove(&board, query.purge, &stamp).map_err(|e| store_error(&e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /boards/{id}/ports`.
pub async fn ports(State(state): State<Shared>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let definition = state.boards.read(&parse(&id)?).map_err(|e| store_error(&e))?;
    Ok(Json(json!({ "ports": definition.ports, "urls": urls(&definition.ports) })))
}

/// Query of `PUT /boards/{id}/ports`.
#[derive(Debug, Deserialize)]
pub struct ApplyQuery {
    /// `restart`: restart a running board at once.
    #[serde(default)]
    apply: Option<String>,
}

/// `PUT /boards/{id}/ports`: applies at the next start, or at once with `?apply=restart`.
pub async fn set_ports(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<ApplyQuery>,
    Json(request): Json<SetPortsRequest>,
) -> Result<Response, ApiError> {
    let board = parse(&id)?;
    let restart = match query.apply.as_deref() {
        None => false,
        Some("restart") => true,
        Some(other) => return Err(ApiError::validation("/apply", "value", format!("unknown {other:?}"))),
    };
    let response = {
        let _lock = state.boards.lock();
        let current = state.boards.read(&board).map_err(|e| store_error(&e))?;
        let next = BoardDefinition { ports: request.ports, ..current.clone() };
        store_change(&state, &current, next, request.acknowledge_lan_exposure)?
    };
    if restart && is_active(&state, &board) {
        return super::board_lifecycle::restart(State(state), Path(id)).await;
    }
    Ok(response)
}

/// `POST /boards/validate_ports`.
pub async fn validate(
    State(state): State<Shared>,
    Json(request): Json<ValidatePortsRequest>,
) -> Result<Json<PortValidation>, ApiError> {
    let issues = validate_ports(&request.ports, &context(&state, request.board_id.as_ref())?);
    let is_ok = issues.iter().all(|i| i.severity != PortSeverity::Error);
    Ok(Json(PortValidation { is_ok, issues }))
}
