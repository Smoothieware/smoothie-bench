//! The recording tee (spec 02 section 2.13.2): entries go through a bounded queue to a writer thread, so a slow
//! disk never delays live data. A full queue drops recording entries and marks the file lossy.
use crate::event::{BoardSlot, Generation};
use crate::sbrec::{self, entry, Meta, Writer};
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const QUEUE: usize = 4096;
const BUFFER: usize = 1 << 20;
const FLUSH_EVERY: Duration = Duration::from_millis(250);
const SYNC_EVERY: Duration = Duration::from_secs(5);

/// What has been written so far, readable while recording.
#[derive(Debug, Default)]
pub struct RecordingStats {
    records: AtomicU64,
    bytes: AtomicU64,
    lossy: AtomicBool,
    failed: AtomicBool,
}

impl RecordingStats {
    /// Firmware records in the packets written.
    #[must_use]
    pub fn records(&self) -> u64 {
        self.records.load(Ordering::Relaxed)
    }

    /// File bytes written (without the footer).
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// Whether entries were dropped.
    #[must_use]
    pub fn is_lossy(&self) -> bool {
        self.lossy.load(Ordering::Relaxed)
    }

    /// Whether writing failed (the file ends where it failed).
    #[must_use]
    pub fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

/// What a closed recording holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed {
    /// Entries written.
    pub entries: u32,
    /// File bytes before the footer.
    pub bytes: u64,
    /// Whether entries were dropped.
    pub lossy: bool,
}

struct Queued {
    kind: u8,
    board: BoardSlot,
    generation: Generation,
    wall_offset_us: u64,
    body: Vec<u8>,
}

/// An open recording. Dropping it closes the file; [`Recorder::close`] also reports the result.
#[derive(Debug)]
pub struct Recorder {
    queue: Option<Arc<SyncSender<Queued>>>,
    stats: Arc<RecordingStats>,
    started: Instant,
    thread: Option<JoinHandle<io::Result<Closed>>>,
}

pub(crate) struct RecorderTap {
    queue: Weak<SyncSender<Queued>>,
    stats: Arc<RecordingStats>,
    started: Instant,
}

impl RecorderTap {
    pub(crate) fn append(&self, kind: u8, board: BoardSlot, generation: Generation, body: &[u8]) {
        if let Some(queue) = self.queue.upgrade() {
            enqueue(&queue, &self.stats, self.started, kind, board, generation, body);
        }
    }
}

fn enqueue(
    queue: &SyncSender<Queued>,
    stats: &RecordingStats,
    started: Instant,
    kind: u8,
    board: BoardSlot,
    generation: Generation,
    body: &[u8],
) {
    let wall_offset_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    let queued = Queued { kind, board, generation, wall_offset_us, body: body.to_vec() };
    if queue.try_send(queued).is_err() {
        stats.lossy.store(true, Ordering::Relaxed);
    }
}

impl std::fmt::Debug for Queued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "entry kind {} of board{}", self.kind, self.board)
    }
}

impl Recorder {
    /// Creates `path` (which must not exist) and writes the header.
    ///
    /// # Errors
    /// I/O errors, including an existing file.
    pub fn create(path: &Path, meta: &Meta) -> io::Result<Self> {
        Self::create_slowed(path, meta, Duration::ZERO)
    }

    /// Test hook: [`Recorder::create`] with a writer thread that waits `delay` before each entry.
    ///
    /// # Errors
    /// As [`Recorder::create`].
    #[doc(hidden)]
    pub fn create_slowed(path: &Path, meta: &Meta, delay: Duration) -> io::Result<Self> {
        let file = File::create_new(path)?;
        let mut writer = Writer::new(BufWriter::with_capacity(BUFFER, file), meta)?;
        // The header is on disk at once, so even a recording cut short can be read.
        writer.flush()?;
        let stats = Arc::new(RecordingStats::default());
        stats.bytes.store(writer.bytes(), Ordering::Relaxed);
        let (queue, entries) = sync_channel(QUEUE);
        let shared = Arc::clone(&stats);
        let thread = std::thread::Builder::new().name("recorder".into()).spawn(move || {
            let result = write_entries(writer, &entries, &shared, delay);
            if result.is_err() {
                shared.failed.store(true, Ordering::Relaxed);
            }
            result
        })?;
        Ok(Self { queue: Some(Arc::new(queue)), stats, started: Instant::now(), thread: Some(thread) })
    }

    /// Counters shared with the writer thread.
    #[must_use]
    pub fn stats(&self) -> Arc<RecordingStats> {
        Arc::clone(&self.stats)
    }

    /// Queues one entry without blocking.
    pub fn append(&self, kind: u8, board: BoardSlot, generation: Generation, body: &[u8]) {
        if let Some(queue) = &self.queue {
            enqueue(queue, &self.stats, self.started, kind, board, generation, body);
        }
    }

    pub(crate) fn tap(&self) -> Option<RecorderTap> {
        Some(RecorderTap {
            queue: Arc::downgrade(self.queue.as_ref()?),
            stats: Arc::clone(&self.stats),
            started: self.started,
        })
    }

    /// Writes what is queued and the footer.
    ///
    /// # Errors
    /// The first write error.
    pub fn close(mut self) -> io::Result<Closed> {
        self.finish().unwrap_or_else(|| Err(io::Error::other("the recorder thread ended early")))
    }

    fn finish(&mut self) -> Option<io::Result<Closed>> {
        drop(self.queue.take());
        self.thread.take()?.join().ok()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn write_entries(
    mut writer: Writer<BufWriter<File>>,
    entries: &Receiver<Queued>,
    stats: &RecordingStats,
    delay: Duration,
) -> io::Result<Closed> {
    let (mut flushed, mut synced) = (Instant::now(), Instant::now());
    let mut noted_loss = false;
    loop {
        match entries.recv_timeout(FLUSH_EVERY) {
            Ok(e) => {
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
                let from_firmware = e.kind == entry::FROM_FIRMWARE;
                let time = from_firmware.then(|| sbrec::packet_time(&e.body)).flatten();
                writer.append(e.kind, e.board, e.generation, e.wall_offset_us, time, &e.body)?;
                if from_firmware {
                    let count = bench_wire::parse_records(&e.body).map_or(0, |r| r.len() as u64);
                    stats.records.fetch_add(count, Ordering::Relaxed);
                }
                if !noted_loss && stats.is_lossy() {
                    noted_loss = true;
                    let note = b"entries were dropped: the recorder queue was full";
                    writer.append(entry::NOTE, e.board, e.generation, e.wall_offset_us, None, note)?;
                }
                stats.bytes.store(writer.bytes(), Ordering::Relaxed);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if flushed.elapsed() >= FLUSH_EVERY {
            writer.flush()?;
            flushed = Instant::now();
            if synced.elapsed() >= SYNC_EVERY {
                writer.get_ref().get_ref().sync_data()?;
                synced = flushed;
            }
        }
    }
    writer.lossy = stats.is_lossy();
    let closed = Closed { entries: writer.entries(), bytes: writer.bytes(), lossy: writer.lossy };
    writer.finish()?.into_inner().map_err(io::IntoInnerError::into_error)?.sync_all()?;
    Ok(closed)
}
