//! Replay of a recording through the decoder (spec 02 section 2.13.3).
use crate::bytes::get64;
use crate::decoder::{DecodeOutput, Decoder};
use crate::event::{BenchEvent, EventPosition};
use crate::record_kind;
use crate::sbrec::{entry, Recording};
use bench_types::warning::Warning;
use std::collections::{BTreeMap, VecDeque};

/// How fast a replay runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReplayMode {
    /// No pacing.
    AsFastAsPossible,
    /// Paced by simulated time at `speed` (0.1 to 100).
    Realtime {
        /// Speed multiple.
        speed: f64,
    },
    /// Stop after a simulated time or an event count.
    Stepped {
        /// Stop once an event is at or past this time.
        until_us: Option<u64>,
        /// Stop after this many events.
        events: Option<u64>,
    },
}

/// Result of a replay.
#[derive(Debug)]
pub struct ReplayResult {
    /// Decoded events in order.
    pub events: Vec<BenchEvent>,
    /// Warnings raised.
    pub warnings: Vec<Warning>,
    /// The recording ended inside an entry.
    pub truncated: bool,
    /// Bench-direction `Input` records, in file order.
    pub recorded_returns: Vec<RecordedInput>,
    /// Final release batches in send order, including their application status.
    pub input_drains: Vec<RecordedInputDrain>,
    /// Counters per board and generation, in order of first appearance.
    pub counters: Vec<(u8, u32, crate::decoder::DecoderCounters)>,
}

/// A recorded write to a board input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct RecordedInput {
    /// Count of firmware events decoded before this record.
    pub position: u64,
    /// Simulator-consumed event that caused this write, captured independently of packet ordering.
    pub source_event: Option<EventPosition>,
    /// Simulator-consumed held report that confirmed this write could be delivered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held_event: Option<EventPosition>,
    /// Destination board slot.
    pub board: u8,
    /// Destination board generation.
    pub generation: u32,
    /// Physical pin index.
    pub pin: u8,
    /// Low, high, or release (0, 1, or 2).
    pub level: u8,
    /// Effective model time, in microseconds.
    pub at_us: u64,
}

/// The recorded lifecycle control that terminates the board's input overrides.
#[derive(Debug)]
pub struct RecordedInputDrain {
    /// Destination board slot.
    pub board: u8,
    /// Destination board generation.
    pub generation: u32,
    /// Matching receipt token.
    pub token: u64,
    /// Expected number of final releases.
    pub release_count: u16,
    /// Indices of the tagged final releases in `ReplayResult::recorded_returns`.
    pub release_indices: Vec<usize>,
    /// The firmware echoed the fence after those writes.
    pub applied: bool,
}

/// Why a recording cannot be a determinism reference.
#[derive(Debug, PartialEq, Eq)]
pub struct LossyReference;

/// Refuses lossy recordings as references.
///
/// # Errors
/// [`LossyReference`] when the recorder dropped entries.
pub fn open_as_reference(recording: &Recording) -> Result<(), LossyReference> {
    if recording.lossy {
        Err(LossyReference)
    } else {
        Ok(())
    }
}

/// Replays `recording`; `Realtime` sleeps between packets according to simulated time.
#[must_use]
pub fn replay(recording: &Recording, mode: ReplayMode) -> ReplayResult {
    replay_with_packets(recording, mode, |_, _, _, _| {})
}

/// Replays the recording and reports each firmware packet's bytes, decoded records and emitted events.
#[must_use]
pub fn replay_with_packets(
    recording: &Recording,
    mode: ReplayMode,
    mut packet: impl FnMut(&crate::sbrec::Entry, u64, usize, &[BenchEvent]),
) -> ReplayResult {
    let mut decoders: BTreeMap<(u8, u32), Decoder> = BTreeMap::new();
    let mut order: Vec<(u8, u32)> = Vec::new();
    let mut out = DecodeOutput::default();
    let mut returns = Vec::new();
    let mut input_drains = Vec::<RecordedInputDrain>::new();
    let mut drain_indices = BTreeMap::<(u8, u32, u64), usize>::new();
    use crate::event::InputPosition;
    type EventEvidence = (Option<EventPosition>, Option<EventPosition>);
    let mut input_positions = BTreeMap::<(u8, u32), BTreeMap<u8, VecDeque<EventEvidence>>>::new();
    let started = std::time::Instant::now();
    let mut done = false;
    for e in &recording.entries {
        let key = (e.board, e.generation);
        match e.kind {
            entry::FROM_FIRMWARE => {
                if !decoders.contains_key(&key) {
                    order.push(key);
                }
                let d = decoders.entry(key).or_insert_with(|| Decoder::new(e.board, e.generation));
                let before_records = d.counters.records;
                let before_events = out.events.len();
                d.decode_packet(&e.body, &mut out);
                packet(
                    e,
                    d.counters.records - before_records,
                    out.events.len(),
                    &out.events[before_events..],
                );
                for token in out.input_drains.drain(..) {
                    if let Some(index) = drain_indices.remove(&(e.board, e.generation, token)) {
                        input_drains[index].applied = true;
                    }
                }
                if let ReplayMode::Realtime { speed } = mode {
                    if let Some(t) = crate::sbrec::packet_time(&e.body) {
                        let due =
                            std::time::Duration::from_secs_f64(t as f64 / 1e6 / speed.clamp(0.1, 100.0));
                        if let Some(wait) = due.checked_sub(started.elapsed()) {
                            std::thread::sleep(wait);
                        }
                    }
                }
                if let ReplayMode::Stepped { until_us, events } = mode {
                    let last = out.events.last().map(|v| v.time.0);
                    done = until_us.is_some_and(|u| last.is_some_and(|t| t >= u))
                        || events.is_some_and(|n| out.events.len() as u64 >= n);
                }
            }
            entry::CHECKPOINT => {
                if restore(&mut decoders, key, &e.body) {
                    order.push(key);
                }
            }
            entry::INPUT_POSITIONS => {
                if let Ok(positions) = serde_json::from_slice::<Vec<InputPosition>>(&e.body) {
                    let queued = input_positions.entry(key).or_default();
                    for row in positions {
                        let (pin, source, held) = match row {
                            InputPosition::Source(pin, source) => (pin, source, None),
                            InputPosition::Held(pin, source, held) => (pin, source, Some(held)),
                        };
                        queued.entry(pin).or_default().push_back((source, held));
                    }
                }
            }
            entry::TO_FIRMWARE => {
                let mut positions = input_positions.remove(&key).unwrap_or_default();
                if let Some(records) = crate::parse_records(&e.body) {
                    for record in records {
                        if record.kind == record_kind::INPUT && record.payload.len() == 1 {
                            let (source_event, held_event) = positions
                                .get_mut(&record.index)
                                .and_then(VecDeque::pop_front)
                                .unwrap_or_default();
                            returns.push(RecordedInput {
                                position: out.events.len() as u64,
                                source_event,
                                held_event,
                                board: e.board,
                                generation: e.generation,
                                pin: record.index,
                                level: record.payload[0],
                                at_us: record.time_us,
                            });
                        } else if record.kind == record_kind::INPUT_DRAIN && record.payload.len() == 10 {
                            let token = get64(&record.payload);
                            let count = u16::from_le_bytes([record.payload[8], record.payload[9]]);
                            let release_indices = returns
                                .iter()
                                .enumerate()
                                .rev()
                                .filter(|(_, row)| (row.board, row.generation) == key)
                                .take(usize::from(count))
                                .filter_map(|(index, row)| {
                                    (row.level == 2 && row.source_event.is_none()).then_some(index)
                                })
                                .collect();
                            drain_indices.insert((e.board, e.generation, token), input_drains.len());
                            input_drains.push(RecordedInputDrain {
                                board: e.board,
                                generation: e.generation,
                                token,
                                release_count: count,
                                release_indices,
                                applied: false,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
        if done {
            break;
        }
    }
    let counters = order.iter().map(|k| (k.0, k.1, decoders[k].counters.clone())).collect();
    ReplayResult {
        events: out.events,
        warnings: out.warnings,
        truncated: recording.truncated,
        recorded_returns: returns,
        input_drains,
        counters,
    }
}

/// Decodes a recording in file order, handing each packet's events to `sink` until it returns false; for
/// exports that must not hold every event in memory.
pub fn decode_each(recording: &Recording, mut sink: impl FnMut(&[crate::event::BenchEvent]) -> bool) {
    let mut decoders: BTreeMap<(u8, u32), Decoder> = BTreeMap::new();
    let mut out = DecodeOutput::default();
    for e in &recording.entries {
        let key = (e.board, e.generation);
        match e.kind {
            entry::FROM_FIRMWARE => {
                let d = decoders.entry(key).or_insert_with(|| Decoder::new(e.board, e.generation));
                d.decode_packet(&e.body, &mut out);
                out.input_drains.clear();
                if !out.events.is_empty() && !sink(&out.events) {
                    return;
                }
                out.events.clear();
                out.warnings.clear();
            }
            entry::CHECKPOINT => {
                restore(&mut decoders, key, &e.body);
            }
            _ => {}
        }
    }
}

/// A recording started mid-generation (or a later seek point) begins from its checkpoint.
fn restore(decoders: &mut BTreeMap<(u8, u32), Decoder>, key: (u8, u32), body: &[u8]) -> bool {
    if decoders.contains_key(&key) {
        return false;
    }
    let Ok(checkpoint) = serde_json::from_slice(body) else { return false };
    decoders.insert(key, Decoder::restore(&checkpoint));
    true
}

/// Event hash of a replay (what the CLI `hash` command prints).
#[must_use]
pub fn event_hash(result: &ReplayResult) -> String {
    let mut hasher = crate::hash::EventHasher::new();
    for e in &result.events {
        hasher.add(e);
    }
    hasher.finish()
}

/// [`replay`] with log events (start, finish with the event hash) for the CLI and the simulator.
#[must_use]
pub fn replay_logged(
    recording: &Recording,
    mode: ReplayMode,
    path: &str,
    logger: &dyn bench_types::logging::BenchLogger,
) -> ReplayResult {
    use bench_types::logging::LogEvent;
    logger.log(LogEvent::ReplayStarted { path: path.to_owned(), mode: format!("{mode:?}") });
    let result = replay(recording, mode);
    logger.log(LogEvent::ReplayFinished {
        events: result.events.len() as u64,
        warnings: result.warnings.len() as u64,
        truncated: result.truncated,
        hash: event_hash(&result),
    });
    result
}
