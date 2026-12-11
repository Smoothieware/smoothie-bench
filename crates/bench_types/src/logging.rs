//! Typed log events and logger implementations (sinks live in `bench_server`).
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use ts_rs::TS;

/// A named scope that nests log events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogScope(pub String);

/// A typed log event (spec 01 section 1.11); phases add variants as they need them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
#[allow(missing_docs)] // variant fields are self-describing; each variant carries a doc line
pub enum LogEvent {
    /// The server starts.
    ServerStarting { version: String },
    /// Configuration loaded.
    ConfigLoaded { path: String, api: String, data_dir: String, pitch_mm: f64 },
    /// A listener is bound.
    ListenerBound { kind: String, address: String },
    /// The server is ready.
    ServerReady { startup_ms: u64 },
    /// Shutdown requested.
    ShutdownRequested { reason: String },
    /// Shutdown complete.
    ShutdownComplete { uptime_s: u64 },
    /// Unrecoverable failure.
    Fatal { component: String, message: String },
    /// The firmware executable was checked against the lock.
    FirmwareChecked { executable: String, commit: String, matches_lock: bool },
    /// A board is starting.
    BoardStarting { board_id: String, generation: u32, ports: Vec<String> },
    /// A board is running.
    BoardRunning { board_id: String, pid: u32, startup_ms: u64 },
    /// A board exited.
    BoardExited { board_id: String, status: String, requested: bool },
    /// A board was restarted.
    BoardRestarted { board_id: String, generation: u32, reason: String },
    /// A line printed by the firmware.
    FirmwareLine { board_id: String, level: String, text: String },
    /// A port redirect was added.
    PortRedirectAdded { board_id: String, name: String, host: String, guest_port: u16 },
    /// An SD image write-back happened.
    SdWriteBack { board_id: String, bytes: u64, ms: u64 },
    /// A managed process was spawned.
    ProcessSpawned { role: String, id: String, pid: u32 },
    /// A managed process exited.
    ProcessExited { role: String, id: String, status: String, requested: bool },
    /// A record channel was handed to a simulator.
    RecordChannelHandedOff { board_id: String, machine_id: String, generation: u32 },
    /// A state machine changed state.
    SessionStateChanged { from: String, to: String, reason: String },
    /// Records were dropped.
    RecordsDropped { board_id: String, count: u64 },
    /// A pace grant was sent.
    PaceGranted { board_id: String, limit_us: u64, window_us: u64 },
    /// A decision was taken automatically.
    Decision { topic: String, chosen: String, because: String },
    /// A warning was raised.
    ProcessWarning { code: String, subject: Option<String>, message: String },
    /// A board channel was attached to the ingest layer.
    IngestBoardAttached { board: u8, generation: u32, format: u16, rcvbuf_bytes: u64 },
    /// A board generation ended.
    IngestGenerationEnded { board: u8, generation: u32, reason: String },
    /// A keyframe was checked against the decoder's own totals (debug level).
    IngestKeyframe { board: u8, generation: u32, verified: u64, uncertain: u64 },
    /// A packet was refused (rate limited by the caller).
    IngestPacketRejected { board: u8, reason: String, bytes: u64 },
    /// Once per second while ingest runs.
    IngestSummary { events_per_second: u64, packets: u64, warnings: u64, watermark_us: Option<u64> },
    /// A recording was opened for writing.
    RecorderOpened { path: String },
    /// A recording was closed.
    RecorderClosed { entries: u64, bytes: u64, lossy: bool },
    /// A replay started.
    ReplayStarted { path: String, mode: String },
    /// Replay progress.
    ReplayProgress { events: u64, sim_time_us: u64 },
    /// A replay finished.
    ReplayFinished { events: u64, warnings: u64, truncated: bool, hash: String },
    /// The pipeline stopped.
    PipelineStopped { events: u64, packets: u64, warnings: u64 },
    /// A simulator built its machine from the definition main sent.
    SimulationStarted { machine_id: String, generation: u32, axes: u32, boards: u32 },
    /// A simulator refused a definition (validation errors or unreadable JSON); it stays in passthrough.
    SimulationRefused { machine_id: String, reason: String },
    /// A board's declarations completed; initial overrides were written before its first grant.
    BoardDeclared {
        board_id: String,
        generation: u32,
        actuators: u32,
        pins: u32,
        overrides: u32,
        buffered: u64,
    },
    /// A session command was handled.
    CommandHandled { command: String, outcome: String },
    /// A WebSocket client connected.
    WsClientConnected { connection_id: String, peer: String },
    /// A WebSocket client disconnected.
    WsClientDisconnected { connection_id: String, peer: String, reason: String, sent: u64 },
    /// The HTTP API listens.
    ApiListening { address: String, data_dir: String },
    /// A cell of a workpiece changed level (spec 12.6; `class` is the planner job class, 255 when unknown).
    ResolutionLevelChanged {
        workpiece_id: String,
        cell: [i32; 3],
        from: i8,
        to: i8,
        class: u8,
        elapsed_us: u64,
    },
    /// The resolution planner started level changes.
    ResolutionPlanned { refine: u32, coarsen: u32, estimated_bytes: u64, over_budget: bool },
    /// The flow controller changed state (spec 12.11).
    FlowStateChanged { from: String, to: String, primary: String, window_us: u64 },
}

impl LogEvent {
    /// One human-readable line for the terminal sink.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn render(&self) -> String {
        match self {
            Self::IngestBoardAttached { board, generation, format, rcvbuf_bytes } => {
                format!("Ingest attached board{board} generation={generation} format={format} rcvbuf={rcvbuf_bytes}B")
            }
            Self::IngestGenerationEnded { board, generation, reason } => {
                format!("Ingest generation ended board{board} generation={generation} reason={reason}")
            }
            Self::IngestKeyframe { board, generation, verified, uncertain } => {
                format!(
                    "Keyframe board{board} generation={generation} verified={verified} uncertain={uncertain}"
                )
            }
            Self::IngestPacketRejected { board, reason, bytes } => {
                format!("Packet rejected board{board} reason={reason} bytes={bytes}")
            }
            Self::IngestSummary { events_per_second, packets, warnings, watermark_us } => format!(
                "Ingest {events_per_second} events/s packets={packets} warnings={warnings} watermark={}",
                watermark_us.map_or_else(|| "none".to_owned(), |w| format!("{w}us"))
            ),
            Self::RecorderOpened { path } => format!("Recorder opened {path}"),
            Self::RecorderClosed { entries, bytes, lossy } => {
                format!("Recorder closed entries={entries} bytes={bytes} lossy={lossy}")
            }
            Self::ReplayStarted { path, mode } => format!("Replay started {path} mode={mode}"),
            Self::ReplayProgress { events, sim_time_us } => {
                format!("Replay progress events={events} at={sim_time_us}us")
            }
            Self::ReplayFinished { events, warnings, truncated, hash } => {
                format!(
                    "Replay finished events={events} warnings={warnings} truncated={truncated} hash={hash}"
                )
            }
            Self::PipelineStopped { events, packets, warnings } => {
                format!("Pipeline stopped events={events} packets={packets} warnings={warnings}")
            }
            Self::SimulationStarted { machine_id, generation, axes, boards } => {
                format!("Simulation started {machine_id} generation={generation} axes={axes} boards={boards}")
            }
            Self::SimulationRefused { machine_id, reason } => {
                format!("Simulation refused {machine_id}: {reason}")
            }
            Self::BoardDeclared { board_id, generation, actuators, pins, overrides, buffered } => format!(
                "Board declared {board_id} generation={generation} actuators={actuators} pins={pins} \
                 overrides={overrides} buffered={buffered}"
            ),
            Self::CommandHandled { command, outcome } => format!("Command {command}: {outcome}"),
            Self::WsClientConnected { connection_id, peer } => {
                format!("WebSocket {connection_id} connected from {peer}")
            }
            Self::WsClientDisconnected { connection_id, peer, reason, sent } => {
                format!("WebSocket {connection_id} from {peer} disconnected: {reason} sent={sent}")
            }
            Self::ResolutionLevelChanged { workpiece_id, cell, from, to, class, elapsed_us } => format!(
                "Resolution {workpiece_id} cell {},{},{} level {from} -> {to} class={class} took={elapsed_us}us",
                cell[0], cell[1], cell[2]
            ),
            Self::ResolutionPlanned { refine, coarsen, estimated_bytes, over_budget } => format!(
                "Resolution plan refine={refine} coarsen={coarsen} estimate={estimated_bytes}B over_budget={over_budget}"
            ),
            Self::FlowStateChanged { from, to, primary, window_us } => {
                format!("Flow {from} -> {to} cause={primary} window={window_us}us")
            }
            Self::ApiListening { address, data_dir } => {
                format!("API listening on http://{address} data_dir={data_dir}")
            }
            Self::Decision { topic, chosen, because } => format!("Decision {topic}: {chosen} - {because}"),
            Self::ProcessWarning { code, subject, message } => {
                format!(
                    "Warning {code} {}{message}",
                    subject.as_ref().map_or_else(String::new, |s| format!("[{s}] "))
                )
            }
            other => format!("{other:?}"),
        }
    }
}

/// Receives log events.
pub trait BenchLogger: Send + Sync {
    /// Records one event.
    fn log(&self, event: LogEvent);
    /// Enters a nested scope; the returned guard leaves it on drop.
    fn enter(&self, scope: LogScope) -> ScopeGuard<'_>;
    /// Leaves the innermost scope (called by the guard).
    fn exit(&self);
}

/// Leaves its logger's scope on drop.
pub struct ScopeGuard<'a> {
    logger: &'a dyn BenchLogger,
}

impl<'a> ScopeGuard<'a> {
    /// Creates a guard bound to `logger`.
    pub fn new(logger: &'a dyn BenchLogger) -> Self {
        Self { logger }
    }
}

impl Drop for ScopeGuard<'_> {
    fn drop(&mut self) {
        self.logger.exit();
    }
}

/// Drops every event.
#[derive(Debug, Default)]
pub struct NullLogger;

impl BenchLogger for NullLogger {
    fn log(&self, _event: LogEvent) {}
    fn enter(&self, _scope: LogScope) -> ScopeGuard<'_> {
        ScopeGuard::new(self)
    }
    fn exit(&self) {}
}

/// Stores events with their scope depth, for tests.
#[derive(Debug, Default)]
pub struct RecordingLogger {
    depth: AtomicU32,
    events: Mutex<Vec<(u32, LogEvent)>>,
}

impl RecordingLogger {
    /// A copy of the recorded `(depth, event)` pairs.
    pub fn events(&self) -> Vec<(u32, LogEvent)> {
        self.events.lock().map(|guard| guard.clone()).unwrap_or_default()
    }
}

impl BenchLogger for RecordingLogger {
    fn log(&self, event: LogEvent) {
        if let Ok(mut guard) = self.events.lock() {
            guard.push((self.depth.load(Ordering::SeqCst), event));
        }
    }
    fn enter(&self, _scope: LogScope) -> ScopeGuard<'_> {
        self.depth.fetch_add(1, Ordering::SeqCst);
        ScopeGuard::new(self)
    }
    fn exit(&self) {
        self.depth.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_logger_depths() {
        let logger = RecordingLogger::default();
        let note = || LogEvent::Decision { topic: "t".into(), chosen: "c".into(), because: "b".into() };
        logger.log(note());
        {
            let _a = logger.enter(LogScope("a".into()));
            logger.log(note());
        }
        logger.log(note());
        let depths: Vec<u32> = logger.events().iter().map(|(d, _)| *d).collect();
        assert_eq!(depths, vec![0, 1, 0]);
    }

    #[test]
    fn ingest_render_golden_lines() {
        let cases = [
            (
                LogEvent::IngestBoardAttached { board: 1, generation: 2, format: 2, rcvbuf_bytes: 212_992 },
                "Ingest attached board1 generation=2 format=2 rcvbuf=212992B",
            ),
            (
                LogEvent::IngestGenerationEnded { board: 0, generation: 1, reason: "eof".into() },
                "Ingest generation ended board0 generation=1 reason=eof",
            ),
            (
                LogEvent::IngestKeyframe { board: 0, generation: 1, verified: 10, uncertain: 1 },
                "Keyframe board0 generation=1 verified=10 uncertain=1",
            ),
            (
                LogEvent::IngestPacketRejected { board: 0, reason: "truncated".into(), bytes: 17 },
                "Packet rejected board0 reason=truncated bytes=17",
            ),
            (
                LogEvent::IngestSummary {
                    events_per_second: 1200,
                    packets: 40,
                    warnings: 0,
                    watermark_us: Some(5000),
                },
                "Ingest 1200 events/s packets=40 warnings=0 watermark=5000us",
            ),
            (
                LogEvent::IngestSummary { events_per_second: 0, packets: 0, warnings: 0, watermark_us: None },
                "Ingest 0 events/s packets=0 warnings=0 watermark=none",
            ),
            (LogEvent::RecorderOpened { path: "/x/a.sbrec".into() }, "Recorder opened /x/a.sbrec"),
            (
                LogEvent::RecorderClosed { entries: 9, bytes: 1024, lossy: false },
                "Recorder closed entries=9 bytes=1024 lossy=false",
            ),
            (
                LogEvent::ReplayStarted { path: "a.sbrec".into(), mode: "fast".into() },
                "Replay started a.sbrec mode=fast",
            ),
            (LogEvent::ReplayProgress { events: 5, sim_time_us: 9 }, "Replay progress events=5 at=9us"),
            (
                LogEvent::ReplayFinished { events: 5, warnings: 0, truncated: true, hash: "ab".into() },
                "Replay finished events=5 warnings=0 truncated=true hash=ab",
            ),
            (
                LogEvent::PipelineStopped { events: 7, packets: 2, warnings: 1 },
                "Pipeline stopped events=7 packets=2 warnings=1",
            ),
            (
                LogEvent::Decision {
                    topic: "hello".into(),
                    chosen: "request".into(),
                    because: "records dropped".into(),
                },
                "Decision hello: request - records dropped",
            ),
        ];
        for (event, line) in cases {
            assert_eq!(event.render(), line);
        }
    }

    #[test]
    fn simulation_and_api_render_golden_lines() {
        let cases = [
            (
                LogEvent::SimulationStarted { machine_id: "m1".into(), generation: 2, axes: 3, boards: 1 },
                "Simulation started m1 generation=2 axes=3 boards=1",
            ),
            (
                LogEvent::SimulationRefused { machine_id: "m1".into(), reason: "2 error findings".into() },
                "Simulation refused m1: 2 error findings",
            ),
            (
                LogEvent::BoardDeclared {
                    board_id: "board0".into(),
                    generation: 1,
                    actuators: 3,
                    pins: 18,
                    overrides: 2,
                    buffered: 5,
                },
                "Board declared board0 generation=1 actuators=3 pins=18 overrides=2 buffered=5",
            ),
            (LogEvent::CommandHandled { command: "pause".into(), outcome: "ok".into() }, "Command pause: ok"),
            (
                LogEvent::WsClientConnected { connection_id: "c1".into(), peer: "127.0.0.1:5000".into() },
                "WebSocket c1 connected from 127.0.0.1:5000",
            ),
            (
                LogEvent::WsClientDisconnected {
                    connection_id: "c1".into(),
                    peer: "127.0.0.1:5000".into(),
                    reason: "slow_consumer".into(),
                    sent: 4,
                },
                "WebSocket c1 from 127.0.0.1:5000 disconnected: slow_consumer sent=4",
            ),
            (
                LogEvent::ApiListening { address: "127.0.0.1:9000".into(), data_dir: "/d".into() },
                "API listening on http://127.0.0.1:9000 data_dir=/d",
            ),
        ];
        for (event, line) in cases {
            assert_eq!(event.render(), line);
        }
    }

    #[test]
    fn board_id_range() {
        assert!(crate::BoardId::parse("board255").is_some());
        assert!(crate::BoardId::parse("board256").is_none());
        assert!(crate::BoardId::parse("board01").is_none());
    }
}
