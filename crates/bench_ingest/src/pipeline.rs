//! `Pipeline` (plan 02 step 2.8): reader threads (from [`BoardChannelSource`]) feed one decode thread that owns the
//! decoders, records packets, requests a `Hello` after drops, merges boards by time and emits [`PipelineItem`]s.
use crate::channel::{BoardChannelSource, SourceResult};
use crate::decoder::{Checkpoint, DecodeOutput, Decoder};
use crate::event::{BenchEvent, BoardSlot, Generation, GenerationEndReason};
use crate::recorder::{Closed, Recorder, RecorderTap, RecordingStats};
use crate::recording_control::{open_recorder, RecordingRequest, REPLY_WITHIN};
use crate::return_writer::{FlushResult, ReleaseDrain, ReturnWriter};
use crate::sbrec::{entry, BoardContext, HoldUpdate, Meta};
use bench_types::logging::{BenchLogger, LogEvent};
use bench_types::warning::Warning;
use std::collections::{hash_map::RandomState, BTreeMap};
use std::hash::BuildHasher;
use std::os::fd::RawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
mod part;

/// Pipeline settings.
#[derive(Clone)]
pub struct PipelineConfig {
    /// Capacity of the reader to decoder queue.
    pub packet_queue: usize,
    /// Capacity of the output channel in items.
    pub output_queue: usize,
    /// Optional `.sbrec` path written as packets arrive.
    pub record_to: Option<std::path::PathBuf>,
    /// Header metadata for the recording.
    pub meta: Meta,
    /// Delay used to exercise recording queue overflow in tests.
    #[doc(hidden)]
    pub recording_writer_delay: Duration,
    /// Optional nonblocking notification after an item enters the output queue.
    pub output_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Where log events go.
    pub logger: Arc<dyn BenchLogger>,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            packet_queue: 4096,
            output_queue: 256,
            record_to: None,
            meta: Meta::default(),
            recording_writer_delay: Duration::ZERO,
            output_ready: None,
            logger: Arc::new(bench_types::logging::NullLogger),
        }
    }
}

/// What the pipeline hands to the simulation thread.
#[derive(Debug)]
pub enum PipelineItem {
    /// Ordered events.
    Events(Vec<BenchEvent>),
    /// A warning.
    Warning(Warning),
    /// A generation started or ended.
    Generation {
        /// Board slot.
        board: BoardSlot,
        /// Generation.
        generation: Generation,
        /// `None` when it started, the reason when it ended.
        ended: Option<GenerationEndReason>,
    },
    /// State needed to resume decoding after a simulator restart.
    Checkpoint(Checkpoint),
    /// The pipeline stopped.
    EndOfStream,
}

/// Cumulative input totals for one firmware generation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardStreamTotals {
    /// Firmware generation.
    pub generation: Generation,
    /// Wire records decoded by the ingest thread.
    pub records: u64,
    /// Wire records decoded for this slot across attachments in this pipeline.
    pub lifetime_records: u64,
    /// Events produced by the decoder, including synthetic events.
    pub events: u64,
    /// Bytes of input packets, including rejected packets.
    pub bytes: u64,
    /// Simulated time of the most recent decoded event.
    pub last_event_us: Option<u64>,
    /// Simulated time of the most recent decoded full state.
    pub last_full_state_us: Option<u64>,
}

/// Counters readable while running.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct IngestCounters {
    /// Packets decoded.
    pub packets: u64,
    /// Events emitted.
    pub events: u64,
    /// Warnings emitted.
    pub warnings: u64,
    /// Maximum number of packets queued between the readers and decoder.
    pub reader_queue_max_depth: usize,
    boards: BTreeMap<BoardSlot, BoardStreamTotals>,
}

type Writers = Arc<Mutex<BTreeMap<BoardSlot, (Generation, ReturnWriter)>>>;
type ReturnRecording = Arc<Mutex<Option<RecorderTap>>>;

pub(crate) fn flush_return(
    writer: &mut ReturnWriter,
    recording: &ReturnRecording,
    board: BoardSlot,
    generation: Generation,
) -> FlushResult {
    writer.flush_with(|bytes, positions| {
        if let Ok(recording) = recording.lock() {
            if let Some(recording) = &*recording {
                if positions
                    .iter()
                    .any(|row| !matches!(row, bench_wire::event::InputPosition::Source(_, None)))
                {
                    if let Ok(body) = serde_json::to_vec(positions) {
                        recording.append(entry::INPUT_POSITIONS, board, generation, &body);
                    }
                }
                recording.append(entry::TO_FIRMWARE, board, generation, bytes);
            }
        }
    })
}

/// What the decode thread has handed to the output queue, readable without locks by the consumer (flow
/// control: the backlog is items sent minus items received, the lag is the last sent event time minus the
/// processed simulated time; spec 12 section 12.11).
#[derive(Debug, Default)]
pub struct IngestProgress {
    items_sent: AtomicU64,
    last_event_us: AtomicU64,
    received_records: AtomicU64,
}

impl IngestProgress {
    /// Items placed on the output queue so far.
    #[must_use]
    pub fn items_sent(&self) -> u64 {
        self.items_sent.load(Ordering::Relaxed)
    }

    /// Decoded wire records received since the pipeline started, across board generations.
    #[must_use]
    pub fn received_records(&self) -> u64 {
        self.received_records.load(Ordering::Relaxed)
    }

    /// Simulated time (µs) of the last event placed on the output queue (0 before any).
    #[must_use]
    pub fn last_event_us(&self) -> u64 {
        self.last_event_us.load(Ordering::Relaxed)
    }
}

/// The running pipeline.
pub struct Pipeline {
    source: Arc<Mutex<BoardChannelSource>>,
    writers: Writers,
    restore: Arc<Mutex<BTreeMap<BoardSlot, Checkpoint>>>,
    counters: Arc<Mutex<IngestCounters>>,
    stop: Arc<AtomicBool>,
    /// Control calls (attach, detach, stop) waiting for the source lock: the decode thread steps aside for them,
    /// because it takes the lock again right after releasing it and a plain mutex is not fair.
    control_waiting: Arc<AtomicUsize>,
    progress: Arc<IngestProgress>,
    output_queue: usize,
    recording: Sender<RecordingRequest>,
    return_recording: ReturnRecording,
    thread: Option<JoinHandle<()>>,
}

impl Pipeline {
    /// Starts the decode thread; boards are attached afterwards.
    ///
    /// # Errors
    /// A message when the recording file cannot be created.
    pub fn start(config: &PipelineConfig) -> Result<(Self, Receiver<PipelineItem>), String> {
        let source = Arc::new(Mutex::new(BoardChannelSource::new(config.packet_queue)));
        let writers: Writers = Arc::default();
        let restore = Arc::new(Mutex::new(BTreeMap::new()));
        let counters = Arc::new(Mutex::new(IngestCounters::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let control_waiting = Arc::new(AtomicUsize::new(0));
        let progress = Arc::new(IngestProgress::default());
        let recorder = match &config.record_to {
            Some(path) => Some(open_recorder(
                path,
                &config.meta,
                config.logger.as_ref(),
                config.recording_writer_delay,
            )?),
            None => None,
        };
        let return_recording = Arc::new(Mutex::new(recorder.as_ref().and_then(Recorder::tap)));
        let (tx, rx) = sync_channel(config.output_queue);
        let (requests, recording_requests) = channel();
        let state = Decode {
            logger: Arc::clone(&config.logger),
            summary_at: std::time::Instant::now(),
            summary_events: 0,
            rejected: BTreeMap::new(),
            source: Arc::clone(&source),
            writers: Arc::clone(&writers),
            restore: Arc::clone(&restore),
            counters: Arc::clone(&counters),
            stop: Arc::clone(&stop),
            control_waiting: Arc::clone(&control_waiting),
            progress: Arc::clone(&progress),
            tx,
            output_ready: config.output_ready.clone(),
            recorder,
            recording_writer_delay: config.recording_writer_delay,
            return_recording: Arc::clone(&return_recording),
            recording_requests,
            contexts: BTreeMap::new(),
            recording_fallback: BTreeMap::new(),
            decoders: BTreeMap::new(),
            held: BTreeMap::new(),
        };
        let thread = std::thread::Builder::new()
            .name("ingest-decode".into())
            .spawn(move || state.run())
            .map_err(|e| e.to_string())?;
        let output_queue = config.output_queue;
        Ok((
            Self {
                source,
                writers,
                restore,
                counters,
                stop,
                control_waiting,
                progress,
                output_queue,
                recording: requests,
                return_recording,
                thread: Some(thread),
            },
            rx,
        ))
    }

    /// Starts recording to the new file `path`; boards already attached begin with a checkpoint.
    ///
    /// # Errors
    /// A recording is already active, or the file cannot be created.
    pub fn start_recording(
        &self,
        path: &Path,
        meta: Meta,
        boards: BTreeMap<BoardSlot, BoardContext>,
    ) -> Result<Arc<RecordingStats>, String> {
        let (reply, answer) = channel();
        let request = RecordingRequest::Start { path: path.to_owned(), meta: Box::new(meta), boards, reply };
        self.recording.send(request).map_err(|_| "the pipeline stopped".to_owned())?;
        answer.recv_timeout(REPLY_WITHIN).map_err(|_| "the decode thread did not answer".to_owned())?
    }

    /// Closes the active recording.
    ///
    /// # Errors
    /// No recording is active, or the file could not be completed.
    pub fn stop_recording(&self) -> Result<Closed, String> {
        self.stop_recording_with_holds(Vec::new())
    }

    /// Queues a live hold annotation in the active recording, if any.
    pub fn record_hold(&self, update: HoldUpdate) {
        if let Ok(tap) = self.return_recording.lock() {
            if let Some(tap) = tap.as_ref() {
                if let Ok(body) = serde_json::to_vec(&update) {
                    tap.append(entry::HOLD, 0, 0, &body);
                }
            }
        }
    }

    /// Queues an operator marker; `false` when no recording is active.
    pub fn record_marker(&self, label: &str, sim_time_us: u64) -> bool {
        let Ok(tap) = self.return_recording.lock() else { return false };
        let Some(tap) = tap.as_ref() else { return false };
        let body = serde_json::json!({ "label": label, "sim_time_us": sim_time_us }).to_string();
        tap.append(entry::MARKER, 0, 0, body.as_bytes());
        true
    }

    /// Closes the active recording with final observations of any open holds.
    ///
    /// # Errors
    /// No recording is active, or the file could not be completed.
    pub fn stop_recording_with_holds(&self, holds: Vec<HoldUpdate>) -> Result<Closed, String> {
        let (reply, answer) = channel();
        self.recording
            .send(RecordingRequest::Stop { holds, reply })
            .map_err(|_| "the pipeline stopped".to_owned())?;
        answer.recv_timeout(REPLY_WITHIN).map_err(|_| "the decode thread did not answer".to_owned())?
    }

    /// Output queue progress (shared with the decode thread).
    #[must_use]
    pub fn progress(&self) -> Arc<IngestProgress> {
        Arc::clone(&self.progress)
    }

    /// Capacity of the output queue in items.
    #[must_use]
    pub fn output_queue(&self) -> usize {
        self.output_queue
    }

    /// Attaches a board channel; the pipeline owns `fd` (pass a duplicate when the caller keeps its own copy).
    pub fn attach(
        &self,
        board: BoardSlot,
        generation: Generation,
        fd: RawFd,
        checkpoint: Option<Checkpoint>,
    ) {
        self.attach_with_context(board, generation, fd, checkpoint, None);
    }

    /// Attaches a channel with the board files captured at the start of this firmware generation.
    pub fn attach_with_context(
        &self,
        board: BoardSlot,
        generation: Generation,
        fd: RawFd,
        checkpoint: Option<Checkpoint>,
        context: Option<Box<BoardContext>>,
    ) {
        // SAFETY: duplicate of the descriptor for the return writer, closed when the writer map is dropped at stop.
        let writer_fd = unsafe { libc::dup(fd) };
        if let Some(c) = checkpoint {
            if let Ok(mut r) = self.restore.lock() {
                r.insert(board, c);
            }
        }
        if let Ok(mut w) = self.writers.lock() {
            if let Some((old_generation, existing)) = w.get_mut(&board) {
                *old_generation = generation;
                let previous = existing.new_generation(writer_fd);
                existing.set_generation_started(false);
                if previous >= 0 {
                    // SAFETY: the return writer no longer references this pipeline-owned duplicate.
                    unsafe { libc::close(previous) };
                }
            } else {
                let mut writer = ReturnWriter::new(writer_fd);
                writer.set_generation_started(false);
                w.insert(board, (generation, writer));
            }
        }
        self.with_source(|s| s.attach_with_context(board, generation, fd, context));
    }

    /// Stops reading `board` (its generation ends with `Reset`).
    pub fn detach(&self, board: BoardSlot) {
        self.with_source(|s| s.detach(board, GenerationEndReason::Reset));
    }

    /// Runs `f` on the source with priority over the decode thread.
    fn with_source(&self, f: impl FnOnce(&mut BoardChannelSource)) {
        self.control_waiting.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut s) = self.source.lock() {
            f(&mut s);
        }
        self.control_waiting.fetch_sub(1, Ordering::SeqCst);
    }

    /// Runs `f` on the return writer of `board` (override, grant, hello request) and flushes it.
    pub fn with_return<R>(&self, board: BoardSlot, f: impl FnOnce(&mut ReturnWriter) -> R) -> Option<R> {
        let mut writers = self.writers.lock().ok()?;
        let (generation, w) = writers.get_mut(&board)?;
        let r = f(w);
        flush_return(w, &self.return_recording, board, *generation);
        Some(r)
    }

    /// Whether the return channel of `board` exists but can no longer deliver.
    #[must_use]
    pub fn return_closed(&self, board: BoardSlot) -> bool {
        self.writers.lock().is_ok_and(|writers| writers.get(&board).is_some_and(|(_, w)| w.is_closed()))
    }

    /// Sends commands only if the simulator's board generation still owns the channel.
    pub fn with_generation_return<R>(
        &self,
        board: BoardSlot,
        generation: Generation,
        f: impl FnOnce(&mut ReturnWriter) -> R,
    ) -> Option<R> {
        let mut writers = self.writers.lock().ok()?;
        let (current, writer) = writers.get_mut(&board)?;
        if *current != generation {
            return None;
        }
        let result = f(writer);
        flush_return(writer, &self.return_recording, board, generation);
        Some(result)
    }

    /// Drains the generation's pending input writes and releases, then waits for firmware application.
    ///
    /// `receive` must consume normal pipeline output during the wait so a full event queue
    /// cannot keep the decoder from seeing the receipt. Repeating the operation keeps the same fence.
    #[must_use]
    pub fn release_generation_inputs(
        &self,
        board: BoardSlot,
        generation: Generation,
        at_us: u64,
        deadline: Instant,
        mut receive: impl FnMut(Duration),
    ) -> ReleaseDrain {
        if self
            .with_generation_return(board, generation, |writer| {
                writer.queue_final_releases(at_us, RandomState::new().hash_one((board, generation)).max(1));
            })
            .is_none()
        {
            return ReleaseDrain::Closed;
        }

        loop {
            let status = {
                let Ok(mut writers) = self.writers.lock() else { return ReleaseDrain::Closed };
                let Some((current, writer)) = writers.get_mut(&board) else { return ReleaseDrain::Closed };
                if *current != generation {
                    return ReleaseDrain::Closed;
                }
                writer.drain_status()
            };
            if let Some(status) = status {
                return status;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return ReleaseDrain::TimedOut;
            }
            receive(left.min(Duration::from_millis(5)));
        }
    }

    /// Counters so far.
    #[must_use]
    pub fn counters(&self) -> IngestCounters {
        let mut counters = self.counters.lock().map(|c| c.clone()).unwrap_or_default();
        self.with_source(|source| counters.reader_queue_max_depth = source.max_packet_depth());
        counters
    }

    /// Snapshot of the per-board counters without consulting or locking the packet source.
    #[must_use]
    pub fn stream_totals(&self) -> BTreeMap<BoardSlot, BoardStreamTotals> {
        self.counters.lock().map(|c| c.boards.clone()).unwrap_or_default()
    }

    /// Stops the threads; returns within about 500 ms.
    pub fn stop(mut self) -> IngestCounters {
        self.shutdown();
        self.counters()
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.with_source(BoardChannelSource::stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Ok(mut writers) = self.writers.lock() {
            for (_, writer) in writers.values_mut() {
                let fd = writer.disconnect();
                if fd >= 0 {
                    // SAFETY: the pipeline owns the duplicate and has joined the worker.
                    unsafe { libc::close(fd) };
                }
            }
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) struct Decode {
    pub(crate) logger: Arc<dyn BenchLogger>,
    summary_at: std::time::Instant,
    summary_events: u64,
    rejected: BTreeMap<BoardSlot, u64>,
    source: Arc<Mutex<BoardChannelSource>>,
    pub(crate) writers: Writers,
    restore: Arc<Mutex<BTreeMap<BoardSlot, Checkpoint>>>,
    counters: Arc<Mutex<IngestCounters>>,
    stop: Arc<AtomicBool>,
    control_waiting: Arc<AtomicUsize>,
    progress: Arc<IngestProgress>,
    tx: SyncSender<PipelineItem>,
    output_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    pub(crate) recorder: Option<Recorder>,
    pub(crate) recording_writer_delay: Duration,
    pub(crate) return_recording: ReturnRecording,
    pub(crate) recording_requests: Receiver<RecordingRequest>,
    pub(crate) contexts: BTreeMap<BoardSlot, Box<BoardContext>>,
    pub(crate) recording_fallback: BTreeMap<BoardSlot, BoardContext>,
    pub(crate) decoders: BTreeMap<BoardSlot, Decoder>,
    held: BTreeMap<BoardSlot, Vec<BenchEvent>>,
}
