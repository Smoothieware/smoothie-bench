//! The processes of the product and the first-run status (spec 06 sections 6.4 and 6.7).
use super::error::ApiError;
use super::Shared;
use crate::firmware_status::firmware_status;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bench_config::board_api::BoardState;
use bench_types::api::ListPage;
use bench_types::firmware::FirmwareState;
use bench_types::processes::{
    next_step, ProcessStatus, SetupStatus, SupervisedProcessKind, SupervisedProcessState,
};

fn state_of(board: BoardState) -> SupervisedProcessState {
    match board {
        BoardState::Stopped => SupervisedProcessState::Stopped,
        BoardState::Starting => SupervisedProcessState::Starting,
        BoardState::Running => SupervisedProcessState::Running,
        BoardState::Restarting => SupervisedProcessState::Restarting,
        BoardState::Crashed => SupervisedProcessState::Crashed,
        BoardState::Failed => SupervisedProcessState::Failed,
    }
}

fn entry(process_id: String, kind: SupervisedProcessKind, subject: Option<String>) -> ProcessStatus {
    ProcessStatus {
        process_id,
        kind,
        subject,
        state: SupervisedProcessState::Stopped,
        pid: None,
        started_at: None,
        restarts: 0,
        last_exit: None,
        rss_bytes: 0,
        cpu_percent: 0.0,
    }
}

/// Every process: the server, each board's firmware, each live session's simulator.
pub(super) fn processes(state: &Shared) -> Result<Vec<ProcessStatus>, ApiError> {
    let mut list = vec![ProcessStatus {
        state: SupervisedProcessState::Running,
        pid: Some(std::process::id()),
        ..entry("main".into(), SupervisedProcessKind::Main, None)
    }];
    let boards = state.boards.list().map_err(|e| ApiError::internal(e.to_string()))?;
    for board in boards {
        let id = board.board_id.as_str().to_owned();
        let run = state.runtime.status(&board.board_id);
        list.push(ProcessStatus {
            state: run.state.map_or(SupervisedProcessState::Stopped, state_of),
            pid: run.pid,
            started_at: run.started_at,
            restarts: run.restarts,
            last_exit: run.last_exit,
            ..entry(format!("fw_{id}"), SupervisedProcessKind::Firmware, Some(id))
        });
    }
    for session in state.sessions.list() {
        let seen = session.process.seen();
        let process_state = match (seen.is_failed, seen.pid) {
            (true, _) => SupervisedProcessState::Failed,
            (false, Some(_)) => SupervisedProcessState::Running,
            (false, None) => SupervisedProcessState::Stopped,
        };
        let id = session.process_id();
        list.push(ProcessStatus {
            state: process_state,
            pid: seen.pid,
            restarts: seen.restarts,
            started_at: seen.started_at.map(crate::runtime::time_text),
            last_exit: seen.last_exit,
            ..entry(id, SupervisedProcessKind::Simulator, Some(session.machine_id.clone()))
        });
    }
    list.extend(state.renderer.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().cloned());
    for process in &mut list {
        if let Some(pid) = process.pid {
            (process.rss_bytes, process.cpu_percent) = state.sampler.usage(pid);
        }
    }
    Ok(list)
}

/// Samples processor use every 2 s until the task is stopped.
pub(super) async fn sample_processes(state: Shared) {
    let mut ticks = tokio::time::interval(std::time::Duration::from_secs(2));
    loop {
        ticks.tick().await;
        let worker = std::sync::Arc::clone(&state);
        // Listing reads the stores and `/proc`, so it runs off the request threads.
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(list) = processes(&worker) {
                let pids: Vec<u32> = list.iter().filter_map(|p| p.pid).collect();
                worker.sampler.sample(&pids);
            }
        })
        .await;
    }
}

fn find(state: &Shared, id: &str) -> Result<ProcessStatus, ApiError> {
    processes(state)?
        .into_iter()
        .find(|p| p.process_id == id)
        .ok_or_else(|| ApiError::not_found("process_not_found", format!("no process {id:?}")))
}

/// `GET /processes`.
pub async fn list(State(state): State<Shared>) -> Result<Json<ListPage<ProcessStatus>>, ApiError> {
    Ok(Json(ListPage { items: processes(&state)?, next_cursor: None }))
}

/// `GET /processes/{process_id}`.
pub async fn get(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<ProcessStatus>, ApiError> {
    find(&state, &id).map(Json)
}

/// `POST /processes/{process_id}/restart`: simulator or renderer. Boards have their own route.
pub async fn restart(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    let process = find(&state, &id)?;
    if process.kind == SupervisedProcessKind::Renderer {
        use std::sync::mpsc::TrySendError;
        let restart = state.renderer_restart.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        return match restart.get(&id).map(|sender| sender.try_send(())) {
            Some(Ok(()) | Err(TrySendError::Full(()))) => Ok(StatusCode::ACCEPTED),
            _ => Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "render_unavailable",
                "renderer supervisor is offline",
            )),
        };
    }
    let session = state
        .sessions
        .list()
        .into_iter()
        .find(|s| process.kind == SupervisedProcessKind::Simulator && s.process_id() == id);
    let Some(session) = session else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "not_restartable",
            format!("{id} cannot be restarted"),
        ));
    };
    session.process.ask_restart();
    Ok(StatusCode::ACCEPTED)
}

/// `GET /bind_addresses`: what a board's ports can listen on: this computer only, every interface, and the
/// address of the interface that reaches the network, when there is one. No packet is sent to find it.
pub async fn bind_addresses() -> Json<ListPage<String>> {
    let outward = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    let mut items = vec!["127.0.0.1".to_owned(), "0.0.0.0".to_owned()];
    if let Ok(address) = outward {
        let address = address.ip().to_string();
        if !items.contains(&address) {
            items.push(address);
        }
    }
    Json(ListPage { items, next_cursor: None })
}

/// `GET /setup_status`.
pub async fn setup_status(State(state): State<Shared>) -> Result<Json<SetupStatus>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let firmware_state = state
            .runtime
            .options()
            .map_or(FirmwareState::Missing, |o| firmware_status(&o.firmware, o.is_unpinned_allowed).state);
        let machines = state.library.ids().len();
        let boards = state.boards.list().map_err(|e| ApiError::internal(e.to_string()))?;
        let is_any_running =
            boards.iter().any(|b| state.runtime.status(&b.board_id).state == Some(BoardState::Running));
        let machine_count = u32::try_from(machines).unwrap_or(u32::MAX);
        let board_count = u32::try_from(boards.len()).unwrap_or(u32::MAX);
        let data_dir = state.config.data_dir.display().to_string();
        let data_dir_display = match std::env::var("HOME") {
            Ok(home) if !home.is_empty() && data_dir.starts_with(&format!("{home}/")) => {
                format!("~{}", &data_dir[home.len()..])
            }
            _ => data_dir,
        };
        Ok(Json(SetupStatus {
            is_first_run: machine_count == 0 || board_count == 0,
            machine_count,
            board_count,
            firmware_state,
            api_bind: state.config.api_port.map_or_else(String::new, |port| format!("127.0.0.1:{port}")),
            data_dir_display,
            next_step: next_step(firmware_state, machine_count, board_count, is_any_running),
        }))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
}
