//! A recording replayed by the simulator process in place of a board (plan 03 step 3.14, spec 13.3: records never
//! traverse main, so a replay runs where a live board's records would be read). Main starts the simulator with
//! `--replay=<file>`; the recording (`.sbrec`, or the `.rawrec.fixture` record log of `fixtures/streams/`) is
//! decoded once and fed to the [`Simulation`] as board0 in chunks, as fast as the loop takes them, or paced to
//! a multiple of the recorded time (`--replay-speed=<x>`). `.sbrec.zst` files are decompressed first.
use crate::run::Simulation;
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay_with_packets, ReplayMode};
use bench_ingest::sbrec::{self, Meta};
use bench_machine::Baseline;
use bench_types::snapshot::{CommandError, ControlCommand};
use bench_wire::ipc::BoardStreamInput;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Events handed to the simulation per item.
pub const CHUNK: usize = 256;

#[derive(Debug, Clone, Copy)]
enum StepLimit {
    Events(u64),
    Through(u64),
}

#[derive(Debug)]
struct PacketProgress {
    after_events: usize,
    board: u8,
    generation: u32,
    input: BoardStreamInput,
}

/// A decoded recording waiting to be fed.
#[derive(Debug)]
pub struct ReplaySource {
    path: PathBuf,
    events: VecDeque<BenchEvent>,
    generation: u32,
    holds: Vec<sbrec::HoldUpdate>,
    board: u8,
    attached: bool,
    finished: bool,
    total: usize,
    packets: VecDeque<PacketProgress>,
    stream: BTreeMap<(u8, u32), BoardStreamInput>,
    /// Simulated seconds fed per wall second (`None`: as fast as possible).
    speed: Option<f64>,
    /// Where the machine was when a mid-generation recording started.
    initial: Option<Baseline>,
    /// Wall instant and recorded time of the first paced event.
    clock: Option<(Instant, u64)>,
    last_time: Option<u64>,
    step: Option<StepLimit>,
}

impl ReplaySource {
    /// Reads and decodes `path` (`.sbrec`, otherwise a raw record log).
    ///
    /// # Errors
    /// A message naming the file and the reader's or converter's error.
    pub fn load(path: &Path) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.to_string_lossy();
        let recording = if name.ends_with(".sbrec") || name.ends_with(".sbrec.zst") {
            sbrec::read(data.as_slice()).map_err(|e| format!("{}: {e:?}", path.display()))?
        } else {
            let meta = Meta {
                created: String::new(),
                bench_version: env!("CARGO_PKG_VERSION").into(),
                machine_id: String::new(),
                note: format!("replay of {}", path.display()),
                ..Default::default()
            };
            let converted = bench_ingest::rawrec::convert(&data, Vec::new(), &meta)?;
            sbrec::parse(&converted).map_err(|e| format!("{}: {e:?}", path.display()))?
        };
        let holds = recording
            .entries
            .iter()
            .filter(|entry| entry.kind == sbrec::entry::HOLD)
            .map(|entry| serde_json::from_slice(&entry.body))
            .collect::<Result<_, _>>()
            .map_err(|error| format!("{}: invalid hold annotation: {error}", path.display()))?;
        let initial = recording.meta.initial_state.clone().and_then(|v| serde_json::from_value(v).ok());
        let mut packets = VecDeque::new();
        let mut stream = BTreeMap::<_, BoardStreamInput>::new();
        let events: VecDeque<BenchEvent> = replay_with_packets(
            &recording,
            ReplayMode::AsFastAsPossible,
            |packet, records, after_events, events| {
                let input = stream.entry((packet.board, packet.generation)).or_default();
                input.records += records;
                input.bytes += packet.body.len() as u64;
                input.events += events.len() as u64;
                if let Some(event) = events.last() {
                    input.last_record_sim_time_us = Some(event.time.0);
                }
                for event in events {
                    if matches!(event.kind, BenchEventKind::FullState(_)) {
                        input.last_full_state_sim_time_us = Some(event.time.0);
                    }
                }
                packets.push_back(PacketProgress {
                    after_events,
                    board: packet.board,
                    generation: packet.generation,
                    input: input.clone(),
                });
            },
        )
        .events
        .into();
        let board = events.front().map_or(0, |event| event.board);
        let generation = events.front().map_or(1, |e| e.generation);
        let total = events.len();
        Ok(Self {
            path: path.to_owned(),
            events,
            holds,
            generation,
            board,
            attached: false,
            finished: false,
            total,
            packets,
            stream: BTreeMap::new(),
            speed: None,
            initial,
            clock: None,
            last_time: None,
            step: None,
        })
    }

    /// Paces feeding to `speed` times the recorded time (ignored unless finite and positive).
    #[must_use]
    pub fn with_speed(mut self, speed: Option<f64>) -> Self {
        self.speed = speed.filter(|s| s.is_finite() && *s > 0.0);
        self
    }

    /// Anchors the selected speed at the current recorded position.
    pub fn retime(&mut self, speed: Option<f64>) {
        self.speed = speed;
        self.reanchor();
    }

    /// Drops elapsed wall time since the latest event, for example when resuming a paused recording.
    pub fn reanchor(&mut self) {
        self.clock = self.last_time.map(|time| (Instant::now(), time));
    }

    /// Board id used for the recording, including when recording a board other than board0.
    #[must_use]
    pub fn board_id(&self) -> String {
        format!("board{}", self.board)
    }

    /// Attaches the recorded board once the machine is configured.
    pub fn attach(&mut self, sim: &mut Simulation) -> bool {
        if !self.attached && sim.machine_state().is_some() {
            self.attached = sim.attach(&self.board_id(), self.generation).is_some();
            if self.attached {
                self.apply_initial_motion(sim);
            }
        }
        self.attached
    }

    pub(crate) fn apply_initial_motion(&self, sim: &mut Simulation) {
        if let Some(initial) = &self.initial {
            sim.set_motion_baseline(initial.clone());
        }
    }

    /// Continues after a recovery that replayed `consumed` events of this recording (`flushed`: the end of the
    /// recording was already reached); `attached` tells whether the recovered session already reads board0.
    pub fn resume(&mut self, consumed: usize, flushed: bool, attached: bool) {
        self.last_time =
            self.events.drain(..consumed.min(self.events.len())).next_back().map(|event| event.time.0);
        self.reanchor();
        self.finished = flushed;
        self.attached = attached;
        self.advance_stream();
    }

    /// True once, when every event was fed: the caller then closes the open motion segment.
    pub fn take_finished(&mut self) -> bool {
        if self.attached && self.events.is_empty() && !self.finished {
            self.advance_stream();
            self.finished = true;
            return true;
        }
        false
    }

    /// Whether board0 is attached.
    #[must_use]
    pub fn attached(&self) -> bool {
        self.attached
    }

    /// Record generation of the recording.
    #[must_use]
    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub(crate) fn arm_step(&mut self, command: &ControlCommand, is_paused: bool) -> Result<(), CommandError> {
        if !is_paused || !self.attached || self.step.is_some() {
            return Err(CommandError::new("command.invalid_state", "step requires an idle, paused replay"));
        }
        let limit = match command {
            ControlCommand::StepReplayEvents(events) if *events > 0 => StepLimit::Events(*events),
            ControlCommand::StepReplayTime(duration) if *duration > 0 => {
                let current = self.last_time.unwrap_or(0);
                StepLimit::Through(current.saturating_add(*duration))
            }
            _ => return Err(CommandError::new("command.invalid_argument", "step must be positive")),
        };
        self.step = (!self.events.is_empty()).then_some(limit);
        Ok(())
    }

    pub(crate) fn is_stepping(&self) -> bool {
        self.step.is_some()
    }

    pub(crate) fn can_step(&self, is_paused: bool) -> bool {
        is_paused && self.attached && self.step.is_none() && !self.events.is_empty()
    }

    pub(crate) fn end_time_us(&self) -> u64 {
        self.events.back().map(|event| event.time.0).or(self.last_time).unwrap_or(0)
    }

    pub(crate) fn timeline(&self) -> crate::timeline::Timeline {
        let mut timeline = crate::timeline::Timeline::default();
        for event in &self.events {
            timeline.record(event);
        }
        for &update in &self.holds {
            timeline.restore_hold(update);
        }
        timeline.close_interrupted_holds();
        timeline
    }

    pub(crate) fn seek(&self, sim: &mut Simulation, target_us: u64) -> Result<Self, CommandError> {
        if target_us > self.end_time_us() {
            return Err(CommandError::new(
                "command.invalid_argument",
                "seek position exceeds the end of the recording",
            ));
        }
        let mut source = Self::load(&self.path).map_err(|error| CommandError::new("replay.read", error))?;
        sim.reset_for_replay_seek()?;
        source.attach(sim);
        while let Some(item) = source.step_through(target_us) {
            sim.on_item(item);
        }
        sim.on_idle();
        if source.take_finished() {
            sim.flush_motion();
        }
        sim.discard_pending();
        source.retime(sim.replay_speed());
        Ok(source)
    }

    fn step_through(&mut self, target_us: u64) -> Option<PipelineItem> {
        let count = self.events.iter().take(CHUNK).take_while(|event| event.time.0 <= target_us).count();
        (count != 0).then(|| self.drain(count))
    }

    pub(crate) fn cancel_step(&mut self) {
        self.step = None;
    }

    pub(crate) fn step_item(&mut self) -> Option<PipelineItem> {
        let pending = self.step?;
        let available = CHUNK.min(self.events.len());
        let count = match pending {
            StepLimit::Events(events) => available.min(usize::try_from(events).unwrap_or(usize::MAX)),
            StepLimit::Through(time) => {
                self.events.iter().take(available).take_while(|event| event.time.0 <= time).count()
            }
        };
        if count == 0 {
            self.cancel_step();
            return None;
        }
        let item = self.drain(count);
        self.step = match pending {
            StepLimit::Events(events) if (count as u64) < events && !self.events.is_empty() => {
                Some(StepLimit::Events(events - count as u64))
            }
            StepLimit::Through(time) if self.events.front().is_some_and(|event| event.time.0 <= time) => {
                Some(pending)
            }
            _ => None,
        };
        Some(item)
    }

    /// The next chunk, once attached.
    pub fn next_item(&mut self) -> Option<PipelineItem> {
        if !self.attached || self.events.is_empty() {
            return None;
        }
        let mut n = CHUNK.min(self.events.len());
        if let Some(speed) = self.speed {
            let first = self.events.front().map_or(0, |e| e.time.0);
            let (wall, origin) = *self.clock.get_or_insert((Instant::now(), first));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
            let due = origin.saturating_add((wall.elapsed().as_micros() as f64 * speed) as u64);
            n = self.events.iter().take(n).take_while(|e| e.time.0 <= due).count();
            if n == 0 {
                return None;
            }
        }
        Some(self.drain(n))
    }

    fn drain(&mut self, n: usize) -> PipelineItem {
        let events: Vec<_> = self.events.drain(..n).collect();
        self.last_time = events.last().map(|event| event.time.0);
        self.advance_stream();
        PipelineItem::Events(events)
    }

    fn advance_stream(&mut self) {
        let consumed = self.total - self.events.len();
        while let Some(packet) = self.packets.pop_front_if(|packet| packet.after_events <= consumed) {
            self.stream.insert((packet.board, packet.generation), packet.input);
        }
    }

    pub(crate) fn stream_input(&self, board: u8, generation: u32) -> BoardStreamInput {
        self.stream.get(&(board, generation)).cloned().unwrap_or_default()
    }

    /// Events not fed yet.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.events.len()
    }

    /// Events in the recording.
    #[must_use]
    pub fn total(&self) -> usize {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_wire_counters_follow_the_consumed_cursor_and_recovery() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/streams/fw_square_full.rawrec.fixture");
        let mut source = ReplaySource::load(&path).unwrap();
        let generation = source.generation();
        let board = source.board;
        assert_eq!(source.stream_input(board, generation), BoardStreamInput::default());
        source.drain(CHUNK);
        let partial = source.stream_input(board, generation);
        assert!(partial.records > 0 && partial.bytes > 0);
        let mut recovered = ReplaySource::load(&path).unwrap();
        recovered.resume(CHUNK, false, true);
        assert_eq!(recovered.stream_input(board, generation), partial);
        while let Some(PipelineItem::Events(_)) = recovered.next_item() {}
        let read = std::fs::read(path).unwrap();
        let converted = bench_ingest::rawrec::convert(&read, Vec::new(), &Meta::default()).unwrap();
        let file = sbrec::parse(&converted).unwrap();
        let body_bytes: usize = file
            .entries
            .iter()
            .filter(|entry| entry.kind == sbrec::entry::FROM_FIRMWARE)
            .map(|entry| entry.body.len())
            .sum();
        let decoded = bench_ingest::replay::replay(&file, ReplayMode::AsFastAsPossible);
        let (_, _, counts) = &decoded.counters[0];
        let end = recovered.stream_input(board, generation);
        assert_eq!(
            (end.records, end.bytes, end.events),
            (counts.records, body_bytes as u64, decoded.events.len() as u64,)
        );
    }
}
