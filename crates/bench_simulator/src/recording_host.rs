//! Recording commands of the live pipeline (spec 02 section 2.13): the pipeline owns the file; this keeps the
//! status the snapshots report.
use crate::run::Simulation;
use bench_ingest::pipeline::Pipeline;
use bench_ingest::recorder::RecordingStats;
use bench_ingest::sbrec::{BoardContext, InitialInput, Meta};
use bench_types::snapshot::{CommandError, ControlCommand, RecordingStatus};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug)]
struct Active {
    name: String,
    stats: Arc<RecordingStats>,
    started_sim_time_us: u64,
}

/// The active recording, if any.
#[derive(Debug, Default)]
pub struct RecordingHost(Option<Active>);

fn conflict(message: String) -> CommandError {
    CommandError::new("command.state_conflict", message)
}

fn parsed<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, CommandError> {
    serde_json::from_str(json).map_err(|e| CommandError::new("command.invalid_argument", e.to_string()))
}

impl RecordingHost {
    /// Handles `command` when it is a recording command; `None` otherwise. `is_replay`: the session is fed a
    /// recording, so there is no board stream to record.
    pub fn command(
        &mut self,
        command: &ControlCommand,
        pipeline: &Pipeline,
        sim: &mut Simulation,
        is_replay: bool,
        wall_us: u64,
    ) -> Option<Result<(), CommandError>> {
        match command {
            ControlCommand::StartRecording { path, meta, boards } => {
                if is_replay {
                    return Some(Err(conflict("a replay session cannot be recorded".into())));
                }
                Some(self.start(Path::new(path), meta, boards, pipeline, sim))
            }
            ControlCommand::StopRecording => {
                let result = pipeline
                    .stop_recording_with_holds(sim.recording_hold_cutoff(wall_us).collect())
                    .map_err(conflict);
                if let Ok(closed) = &result {
                    if let Some(mut status) = self.status() {
                        status.is_lossy |= closed.lossy;
                        sim.set_recording(Some(status));
                    }
                    self.0 = None;
                }
                Some(result.map(|_| ()))
            }
            ControlCommand::MarkRecording { label } => {
                let time = sim.board_times().first().map_or(0, |track| track.sim_time_us);
                let marked = self.0.is_some() && pipeline.record_marker(label, time);
                Some(if marked { Ok(()) } else { Err(conflict("nothing is being recorded".into())) })
            }
            _ => None,
        }
    }

    fn start(
        &mut self,
        path: &Path,
        meta: &str,
        boards: &str,
        pipeline: &Pipeline,
        sim: &Simulation,
    ) -> Result<(), CommandError> {
        let mut meta: Meta = parsed(meta)?;
        meta.probe_pacing = Some(sim.probe_pacing_mode());
        meta.ordered_inputs = true;
        meta.initial_state = sim.motion_baseline().and_then(|b| serde_json::to_value(b).ok());
        let contexts: Vec<BoardContext> = parsed(boards)?;
        let tracks = sim.board_times();
        meta.initial_inputs = Some(
            sim.machine_state()
                .into_iter()
                .flat_map(|state| &state.inputs)
                .filter(|input| {
                    input.written_at.is_some()
                        && input.authority != bench_machine::state::InputAuthority::FirmwareIdle
                })
                .filter_map(|input| {
                    let board = input.board.index();
                    let generation =
                        tracks.iter().find(|track| track.board_id == input.board.as_str())?.board_generation;
                    Some(InitialInput { board, generation, pin: input.pin?.0, level: input.level })
                })
                .collect(),
        );
        let by_slot: BTreeMap<_, _> =
            contexts.into_iter().filter_map(|c| Some((crate::boards::slot_of(&c.board_id)?.1, c))).collect();
        let started_sim_time_us = tracks.first().map_or(0, |t| t.sim_time_us);
        let stats = pipeline.start_recording(path, meta, by_slot).map_err(conflict)?;
        for update in sim.recording_hold_starts() {
            pipeline.record_hold(update);
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.0 = Some(Active { name, stats, started_sim_time_us });
        Ok(())
    }

    /// The status for the next snapshot.
    #[must_use]
    pub fn status(&self) -> Option<RecordingStatus> {
        self.0.as_ref().map(|a| RecordingStatus {
            name: a.name.clone(),
            bytes: a.stats.bytes(),
            records: a.stats.records(),
            started_sim_time_us: a.started_sim_time_us,
            is_lossy: a.stats.is_lossy(),
            is_failed: a.stats.is_failed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_ingest::pipeline::{PipelineConfig, PipelineItem};
    use bench_ingest::sbrec::{entry, HoldUpdate};
    use bench_types::resolution::FlowCause;
    use std::time::{Duration, Instant};

    #[test]
    fn closing_a_slow_capture_warns_once_and_leaves_live_ingest_running() {
        let path = std::env::temp_dir().join(format!("bench-lossy-recording-{}.sbrec", std::process::id()));
        let config =
            PipelineConfig { recording_writer_delay: Duration::from_micros(60), ..PipelineConfig::default() };
        let (pipeline, rx) = Pipeline::start(&config).unwrap();
        let mut sim = Simulation::new("test", 0, Arc::new(bench_types::logging::NullLogger));
        let mut host = RecordingHost::default();
        let start = ControlCommand::StartRecording {
            path: path.display().to_string(),
            meta: serde_json::to_string(&Meta::default()).unwrap(),
            boards: "[]".into(),
        };
        host.command(&start, &pipeline, &mut sim, false, 0).unwrap().unwrap();
        for serial in 0..10_000 {
            pipeline.record_hold(HoldUpdate {
                serial,
                cause: FlowCause::UserPause,
                sim_time_us: 0,
                end: None,
            });
        }
        assert!(host.status().unwrap().is_lossy);
        let mut fds = [-1; 2];
        // SAFETY: socketpair writes two owned descriptors into this array.
        assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
        let raw = include_bytes!("../../../fixtures/streams/fw_square_full.rawrec.fixture");
        let packet = bench_ingest::rawrec::records(raw)
            .unwrap()
            .into_iter()
            .find(|row| row[0] == bench_wire::record_kind::HELLO)
            .unwrap();
        let generation = u32::from_le_bytes(packet[18..22].try_into().unwrap());
        pipeline.attach(0, generation, fds[0], None);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(1)), Ok(PipelineItem::Generation { .. })));
        // SAFETY: the owned peer is live, and the fixture packet stays readable during the send.
        assert_eq!(
            unsafe { libc::send(fds[1], packet.as_ptr().cast(), packet.len(), 0) },
            packet.len() as isize
        );
        assert!(matches!(rx.recv_timeout(Duration::from_secs(1)),
            Ok(PipelineItem::Events(events)) if matches!(events[0].kind, bench_ingest::BenchEventKind::Hello { .. })));
        let mark = ControlCommand::MarkRecording { label: "first cut".into() };
        host.command(&mark, &pipeline, &mut sim, false, 0).unwrap().unwrap();
        host.command(&ControlCommand::StopRecording, &pipeline, &mut sim, false, 0).unwrap().unwrap();
        assert!(host.command(&mark, &pipeline, &mut sim, false, 0).unwrap().is_err());
        sim.set_recording(host.status());
        assert_eq!(
            sim.snapshot(Instant::now())
                .warnings
                .iter()
                .filter(|w| w.code == bench_types::warning::RECORDING_LOSSY)
                .count(),
            1
        );
        let data = std::fs::read(&path).unwrap();
        let recording = bench_ingest::sbrec::read(data.as_slice()).unwrap();
        assert!(recording.lossy);
        assert_eq!(recording.entries.iter().filter(|row| row.kind == entry::NOTE).count(), 1);
        pipeline.stop();
        // SAFETY: the pipeline owns the first descriptor and the test still owns the peer.
        unsafe {
            libc::close(fds[1]);
        }
        std::fs::remove_file(path).unwrap();
    }
}
