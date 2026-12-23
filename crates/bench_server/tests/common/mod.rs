//! Shared fixtures of the HTTP and WebSocket API tests (plan 03 step 3.12): a fake session whose snapshots the
//! test publishes and whose commands it records, and a throwaway data directory.
#![allow(dead_code)]
pub mod api;

use bench_server::http::session::{CommandSink, SessionHandle};
use bench_server::http::{ApiConfig, AppState, Shared};
use bench_types::snapshot::{
    CommandError, ControlCommand, SessionState, SessionSummary, Snapshot, SnapshotCounters,
};
use bench_types::warning::{SessionWarning, WarningJournal};
use bench_types::{BenchLogger, RecordingLogger, WarningSeverity};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::{oneshot, watch};

/// Records commands; answers with `answer` (Ok when `None`).
#[derive(Default)]
pub struct FakeSink {
    pub commands: Mutex<Vec<ControlCommand>>,
    pub answer: Mutex<Option<CommandError>>,
    pub input_updates: Mutex<std::collections::BTreeMap<u64, bench_wire::ipc::InputUpdates>>,
    pub warning_history: Mutex<Vec<SessionWarning>>,
    /// Inspection queries received, in order.
    pub inspect_seen: Mutex<Vec<bench_wire::ipc::InspectQuery>>,
    /// The answer to the next inspection query (none: the reply never comes).
    pub inspect_answer: Mutex<Option<Result<String, CommandError>>>,
}

impl CommandSink for FakeSink {
    fn send(&self, command: ControlCommand) -> oneshot::Receiver<Result<(), CommandError>> {
        self.commands.lock().unwrap().push(command);
        let (tx, rx) = oneshot::channel();
        let answer = self.answer.lock().unwrap().clone();
        let _ = tx.send(answer.map_or(Ok(()), Err));
        rx
    }

    fn query(&self, query: bench_wire::ipc::SimQuery) -> oneshot::Receiver<Result<String, CommandError>> {
        let (tx, rx) = oneshot::channel();
        match query {
            bench_wire::ipc::SimQuery::InputUpdates { after_revision } => {
                if let Some(page) = self.input_updates.lock().unwrap().remove(&after_revision) {
                    let _ = tx.send(Ok(serde_json::to_string(&page).unwrap()));
                }
            }
            bench_wire::ipc::SimQuery::WarningHistory { from_index, .. } => {
                let warnings = self.warning_history.lock().unwrap();
                let page = WarningJournal {
                    generation: 1,
                    dropped: 0,
                    next_index: warnings.len() as u64,
                    end_index: warnings.len() as u64,
                    items: warnings.iter().skip(from_index as usize).cloned().collect(),
                };
                let _ = tx.send(Ok(serde_json::to_string(&page).unwrap()));
            }
            bench_wire::ipc::SimQuery::Inspect(inspect) => {
                self.inspect_seen.lock().unwrap().push(inspect);
                if let Some(answer) = self.inspect_answer.lock().unwrap().take() {
                    let _ = tx.send(answer);
                }
            }
            _ => {}
        }
        rx
    }
}

/// A snapshot with `id` and `warnings` synthetic warnings of `message_len` characters.
pub fn snapshot(id: u64, warnings: usize, message_len: usize) -> Snapshot {
    Snapshot {
        recording: None,
        snapshot_id: id,
        generation: 1,
        machine_id: "mill".into(),
        sim_time_us: id * 1000,
        wall_time_ms: 0,
        session: SessionSummary {
            machine_revision: None,
            state: SessionState::Running,
            is_paused: false,
            playback_speed: 1.0,
            is_unpaced: false,
            is_answer_required: false,
            can_step: false,
            can_seek: false,
            max_sim_time_us: id * 1000,
            wall_to_sim_ratio: 0.0,
            hold_causes: Vec::new(),
            boards: Vec::new(),
        },
        machine: None,
        counters: SnapshotCounters::default(),
        warnings: (0..warnings)
            .map(|i| SessionWarning {
                warning_id: format!("synthetic-w-{i}"),
                sim_time_us: id * 1000,
                code: "test.synthetic".into(),
                severity: WarningSeverity::Caution,
                subject: Some(format!("s{i}")),
                message: "x".repeat(message_len),
                context: bench_types::warning::WarningContext::default(),
                is_unsupported_notice: false,
            })
            .collect(),
        warning_history_cursor: warnings as u64,
        workpiece: None,
        flow: bench_types::resolution::FlowStatus::default(),
        resolution: None,
        extruders: Vec::new(),
        consumables: Vec::new(),
        driven_inputs: Vec::new(),
        input_history_epoch: 0,
        input_revision: 0,
        probe_result_cursor: 0,
        probe_evidence_revision: 0,
    }
}

/// The API state with one fake session `live_mill`, its snapshot sender and its sink.
pub struct Fixture {
    pub state: Shared,
    pub snapshots: watch::Sender<Option<Arc<Snapshot>>>,
    pub sink: Arc<FakeSink>,
    pub logger: Arc<RecordingLogger>,
    pub data_dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

/// A fixture; `tweak` adjusts the configuration (data dir already set).
pub fn fixture(name: &str, tweak: impl FnOnce(&mut ApiConfig)) -> Fixture {
    let data_dir = std::env::temp_dir().join(format!("bench-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let mut config = ApiConfig { data_dir: data_dir.clone(), ..ApiConfig::default() };
    tweak(&mut config);
    let logger = Arc::new(RecordingLogger::default());
    let state = AppState::new(config, Arc::clone(&logger) as Arc<dyn BenchLogger>);
    let (snapshots, rx) = watch::channel(None);
    let sink = Arc::new(FakeSink::default());
    state.sessions.insert(SessionHandle {
        process: std::sync::Arc::default(),
        id: "live_mill".into(),
        machine_id: "mill".into(),
        board_ids: vec!["board0".into()],
        is_replay: false,
        pid: Some(42),
        snapshots: rx,
        commands: Arc::clone(&sink) as Arc<dyn CommandSink>,
        closing: None,
        tiles: Arc::default(),
    });
    Fixture { state, snapshots, sink, logger, data_dir }
}
