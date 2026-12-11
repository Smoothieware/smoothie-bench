//! The decode thread's side of recording: start and stop requests from [`crate::pipeline::Pipeline`].
use crate::decoder::{Checkpoint, Decoder};
use crate::event::{BoardSlot, Generation};
use crate::pipeline::{flush_return, Decode};
use crate::recorder::{Closed, Recorder, RecordingStats};
use crate::sbrec::{entry, BoardContext, HoldUpdate, Meta};
use bench_types::logging::{BenchLogger, LogEvent};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

/// How long a recording request may wait for the decode thread (it can be blocked on a full output queue).
pub(crate) const REPLY_WITHIN: Duration = Duration::from_secs(2);

pub(crate) enum RecordingRequest {
    Start {
        path: PathBuf,
        meta: Box<Meta>,
        boards: BTreeMap<BoardSlot, BoardContext>,
        reply: Sender<Result<Arc<RecordingStats>, String>>,
    },
    Stop {
        holds: Vec<HoldUpdate>,
        reply: Sender<Result<Closed, String>>,
    },
}

pub(crate) fn open_recorder(
    path: &Path,
    meta: &Meta,
    logger: &dyn BenchLogger,
    delay: Duration,
) -> Result<Recorder, String> {
    let recorder =
        Recorder::create_slowed(path, meta, delay).map_err(|e| format!("{}: {e}", path.display()))?;
    logger.log(LogEvent::RecorderOpened { path: path.display().to_string() });
    Ok(recorder)
}

impl Decode {
    pub(crate) fn handle_recording_requests(&mut self) {
        while let Ok(request) = self.recording_requests.try_recv() {
            // A requester that gave up is not an error.
            match request {
                RecordingRequest::Start { path, meta, boards, reply } => {
                    let _ = reply.send(self.start_recording(&path, &meta, boards));
                }
                RecordingRequest::Stop { holds, reply } => {
                    if let Some(recorder) = &self.recorder {
                        for update in holds {
                            if let Ok(body) = serde_json::to_vec(&update) {
                                recorder.append(entry::HOLD, 0, 0, &body);
                            }
                        }
                    }
                    let _ = reply.send(self.close_recorder());
                }
            }
        }
    }

    fn start_recording(
        &mut self,
        path: &Path,
        meta: &Meta,
        boards: BTreeMap<BoardSlot, BoardContext>,
    ) -> Result<Arc<RecordingStats>, String> {
        if self.recorder.is_some() {
            return Err("a recording is already active".into());
        }
        let recorder = open_recorder(path, meta, self.logger.as_ref(), self.recording_writer_delay)?;
        let stats = recorder.stats();
        let live: Vec<Checkpoint> = self.decoders.values().map(Decoder::checkpoint).collect();
        self.recorder = Some(recorder);
        self.recording_fallback = boards;
        for checkpoint in &live {
            self.record_generation_start(checkpoint.board, checkpoint.generation);
        }
        // A board that has not declared itself yet is recorded from its first packet.
        for checkpoint in live.iter().filter(|c| !c.declarations.is_empty()) {
            self.record_checkpoint(checkpoint);
        }
        if let Ok(mut tap) = self.return_recording.lock() {
            *tap = self.recorder.as_ref().and_then(Recorder::tap);
        }
        for checkpoint in live.iter().filter(|c| !c.declarations.is_empty()) {
            // The keyframe that answers gives a replay the board's totals.
            self.request_hello(checkpoint.board);
        }
        Ok(stats)
    }

    pub(crate) fn record_generation_start(&self, board: BoardSlot, generation: Generation) {
        let Some(recorder) = &self.recorder else { return };
        let mut body = self
            .contexts
            .get(&board)
            .map(Box::as_ref)
            .or_else(|| self.recording_fallback.get(&board))
            .and_then(|context| serde_json::to_value(context).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        body["generation"] = generation.into();
        recorder.append(entry::GENERATION_START, board, generation, body.to_string().as_bytes());
    }

    pub(crate) fn record_checkpoint(&self, checkpoint: &Checkpoint) {
        if let (Some(r), Ok(body)) = (&self.recorder, serde_json::to_vec(checkpoint)) {
            r.append(entry::CHECKPOINT, checkpoint.board, checkpoint.generation, &body);
        }
    }

    pub(crate) fn close_recorder(&mut self) -> Result<Closed, String> {
        if let Ok(mut tap) = self.return_recording.lock() {
            *tap = None;
        }
        let recorder = self.recorder.take().ok_or_else(|| "no recording is active".to_owned())?;
        let closed = recorder.close().map_err(|e| e.to_string())?;
        self.logger.log(LogEvent::RecorderClosed {
            entries: u64::from(closed.entries),
            bytes: closed.bytes,
            lossy: closed.lossy,
        });
        Ok(closed)
    }

    pub(crate) fn request_hello(&self, board: BoardSlot) {
        if let Ok(mut writers) = self.writers.lock() {
            if let Some((generation, w)) = writers.get_mut(&board) {
                w.request_hello();
                flush_return(w, &self.return_recording, board, *generation);
            }
        }
    }
}
