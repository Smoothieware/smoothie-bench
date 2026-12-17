//! Part of `pipeline`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

impl Decode {
    pub(super) fn send(&self, mut item: PipelineItem) -> bool {
        let last = match &item {
            PipelineItem::Events(events) => events.last().map(|e| e.time.0),
            _ => None,
        };
        loop {
            match self.tx.try_send(item) {
                Ok(()) => {
                    self.progress.items_sent.fetch_add(1, Ordering::Relaxed);
                    if let Some(time) = last {
                        self.progress.last_event_us.store(time, Ordering::Relaxed);
                    }
                    if let Some(wake) = &self.output_ready {
                        wake();
                    }
                    return true;
                }
                Err(TrySendError::Full(pending)) if !self.stop.load(Ordering::SeqCst) => {
                    item = pending;
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return false,
            }
        }
    }

    pub(super) fn run(mut self) {
        while !self.stop.load(Ordering::SeqCst) {
            let result = {
                let Ok(source) = self.source.lock() else { break };
                source.next(Duration::from_millis(5))
            };
            while self.control_waiting.load(Ordering::SeqCst) > 0 && !self.stop.load(Ordering::SeqCst) {
                // A control call may hold the source for up to a reader join (tens of ms): sleep, do not spin a core.
                std::thread::sleep(Duration::from_micros(200));
            }
            self.handle_recording_requests();
            let ok = match result {
                SourceResult::Timeout => true,
                SourceResult::GenerationStarted { board, generation, context } => {
                    if let Some(context) = context {
                        self.contexts.insert(board, context);
                    } else {
                        self.contexts.remove(&board);
                    }
                    self.started(board, generation)
                }
                SourceResult::GenerationEnded { board, generation, reason } => {
                    self.ended(board, generation, reason)
                }
                SourceResult::Packet(p) => self.packet(p.board, p.generation, &p.bytes),
            };
            if !ok {
                break;
            }
            if let Ok(mut writers) = self.writers.lock() {
                for (&board, (generation, writer)) in writers.iter_mut() {
                    if writer.pending() {
                        flush_return(writer, &self.return_recording, board, *generation);
                    }
                }
            }
        }
        self.flush_all();
        let _ = self.close_recorder();
        let c = self.counters.lock().map(|c| c.clone()).unwrap_or_default();
        self.logger.log(LogEvent::PipelineStopped {
            events: c.events,
            packets: c.packets,
            warnings: c.warnings,
        });
        let _ = self.send(PipelineItem::EndOfStream);
    }

    pub(super) fn started(&mut self, board: BoardSlot, generation: Generation) -> bool {
        let checkpoint = self.restore.lock().ok().and_then(|mut r| r.remove(&board));
        let decoder = match checkpoint {
            Some(c) if c.generation == generation => Decoder::restore(&c),
            _ => Decoder::new(board, generation),
        };
        self.logger.log(LogEvent::IngestBoardAttached {
            board,
            generation,
            format: decoder.format(),
            rcvbuf_bytes: 0,
        });
        self.decoders.insert(board, decoder);
        if let Ok(mut c) = self.counters.lock() {
            let totals = c.boards.entry(board).or_default();
            *totals = BoardStreamTotals {
                generation,
                lifetime_records: totals.lifetime_records,
                ..BoardStreamTotals::default()
            };
        }
        self.record_generation_start(board, generation);
        // Return traffic can be enqueued from another thread immediately after attach.
        // Record the boundary before letting that thread send anything to the replacement.
        if let Ok(mut writers) = self.writers.lock() {
            if let Some((writer_generation, writer)) = writers.get_mut(&board) {
                if *writer_generation == generation {
                    writer.set_generation_started(true);
                }
            }
        }
        self.send(PipelineItem::Generation { board, generation, ended: None })
    }

    pub(super) fn ended(
        &mut self,
        board: BoardSlot,
        generation: Generation,
        reason: GenerationEndReason,
    ) -> bool {
        if let Ok(mut writers) = self.writers.lock() {
            if let Some((writer_generation, writer)) = writers.get_mut(&board) {
                if *writer_generation == generation {
                    let fd = writer.disconnect();
                    if fd >= 0 {
                        // SAFETY: the pipeline owns the duplicate and has detached it from the writer.
                        unsafe { libc::close(fd) };
                    }
                }
            }
        }

        self.flush_board(board);
        self.decoders.remove(&board);
        self.logger.log(LogEvent::IngestGenerationEnded {
            board,
            generation,
            reason: format!("{reason:?}").to_lowercase(),
        });
        if let Some(r) = &self.recorder {
            r.append(entry::GENERATION_END, board, generation, b"{}");
        }
        self.send(PipelineItem::Generation { board, generation, ended: Some(reason) })
    }

    pub(super) fn packet(&mut self, board: BoardSlot, generation: Generation, bytes: &[u8]) -> bool {
        let Some(decoder) = self.decoders.get_mut(&board) else {
            if let Some(r) = &self.recorder {
                r.append(entry::FROM_FIRMWARE, board, generation, bytes);
            }
            return true;
        };
        let mut out = DecodeOutput::default();
        let before = decoder.counters.keyframes_verified
            + decoder.counters.keyframes_uncertain
            + decoder.counters.keyframes_diverged;
        let records_before = decoder.counters.records;
        decoder.decode_packet(bytes, &mut out);

        // A receipt can race with the sending thread. Ordering under the writer lock puts
        // the corresponding TO_FIRMWARE record before this receipt in an active recording.
        {
            let writers = if out.input_drains.is_empty() { None } else { self.writers.lock().ok() };
            if let Some(r) = &self.recorder {
                r.append(entry::FROM_FIRMWARE, board, generation, bytes);
            }
            if let Some(mut writers) = writers {
                if let Some((current, writer)) = writers.get_mut(&board) {
                    if *current == generation {
                        for token in &out.input_drains {
                            writer.record_input_drain(*token);
                        }
                    }
                }
            }
        }
        let new_records = decoder.counters.records.saturating_sub(records_before);
        self.progress.received_records.fetch_add(new_records, Ordering::Relaxed);
        let rejected_now = decoder.counters.packets_rejected;
        let keyframe = before
            != decoder.counters.keyframes_verified
                + decoder.counters.keyframes_uncertain
                + decoder.counters.keyframes_diverged;
        let checkpoint = keyframe.then(|| decoder.checkpoint());
        let out_events = out.events.len() as u64;
        if keyframe {
            self.logger.log(LogEvent::IngestKeyframe {
                board,
                generation,
                verified: decoder.counters.keyframes_verified,
                uncertain: decoder.counters.keyframes_uncertain,
            });
        }
        if rejected_now > self.rejected.get(&board).copied().unwrap_or(0) {
            // rate limited: log when the count reaches a power of two
            if rejected_now.is_power_of_two() {
                self.logger.log(LogEvent::IngestPacketRejected {
                    board,
                    reason: "malformed".into(),
                    bytes: bytes.len() as u64,
                });
            }
            self.rejected.insert(board, rejected_now);
        }
        if let Ok(mut c) = self.counters.lock() {
            c.packets += 1;
            c.events += out.events.len() as u64;
            c.warnings += out.warnings.len() as u64;
            if let Some(totals) = c.boards.get_mut(&board) {
                totals.records += new_records;
                totals.lifetime_records = totals.lifetime_records.saturating_add(new_records);
                totals.events += out_events;
                totals.bytes += bytes.len() as u64;
                if let Some(event) = out.events.last() {
                    totals.last_event_us = Some(event.time.0);
                }
                if keyframe {
                    totals.last_full_state_us = out
                        .events
                        .iter()
                        .rev()
                        .find_map(|event| {
                            matches!(event.kind, crate::event::BenchEventKind::FullState(_))
                                .then_some(event.time.0)
                        })
                        .or(totals.last_full_state_us);
                }
            }
        }
        if out.hello_due {
            self.logger.log(LogEvent::Decision {
                topic: "hello request".into(),
                chosen: "ask the firmware to announce itself".into(),
                because: format!(
                    "board{board} reported dropped records, so the next keyframe cannot be trusted"
                ),
            });
            self.request_hello(board);
        }
        let held = self.held.entry(board).or_default();
        if held.is_empty() {
            // Take the decoder's buffer instead of copying it.
            std::mem::swap(held, &mut out.events);
        } else {
            held.append(&mut out.events);
        }
        for w in out.warnings {
            if !self.send(PipelineItem::Warning(w)) {
                return false;
            }
        }
        self.summary_events += out_events;
        if self.summary_at.elapsed() >= Duration::from_secs(1) {
            let c = self.counters.lock().map(|c| c.clone()).unwrap_or_default();
            let secs = self.summary_at.elapsed().as_secs_f64();
            self.logger.log(LogEvent::IngestSummary {
                events_per_second: (self.summary_events as f64 / secs) as u64,
                packets: c.packets,
                warnings: c.warnings,
                watermark_us: self
                    .decoders
                    .get(&board)
                    .and_then(super::super::decoder::Decoder::watermark)
                    .map(|t| t.0),
            });
            self.summary_at = std::time::Instant::now();
            self.summary_events = 0;
        }
        if let Some(c) = checkpoint {
            self.record_checkpoint(&c);
            if !self.send(PipelineItem::Checkpoint(c)) {
                return false;
            }
        }
        self.merge()
    }

    /// Emits every held event that no board can still precede: with one board all of them, with several
    /// everything at or below the smallest per-board latest time (ties by slot).
    pub(super) fn merge(&mut self) -> bool {
        let live = self.decoders.len();
        let bound = if live <= 1 {
            u64::MAX
        } else {
            self.decoders
                .keys()
                .map(|b| self.held.get(b).and_then(|h| h.last()).map_or(0, |e| e.time.0))
                .min()
                .unwrap_or(0)
        };
        let mut ready: Vec<BenchEvent> = Vec::new();
        for events in self.held.values_mut() {
            let cut = events.partition_point(|e| e.time.0 <= bound);
            if ready.is_empty() && cut == events.len() {
                std::mem::swap(&mut ready, events);
            } else {
                ready.extend(events.drain(..cut));
            }
        }
        if ready.is_empty() {
            return true;
        }
        ready.sort_by_key(|e| (e.time.0, e.board));
        self.send(PipelineItem::Events(ready))
    }

    pub(super) fn flush_board(&mut self, board: BoardSlot) {
        if let Some(events) = self.held.remove(&board) {
            if !events.is_empty() {
                let _ = self.send(PipelineItem::Events(events));
            }
        }
    }

    pub(super) fn flush_all(&mut self) {
        let boards: Vec<BoardSlot> = self.held.keys().copied().collect();
        let mut all: Vec<BenchEvent> = Vec::new();
        for b in boards {
            all.extend(self.held.remove(&b).unwrap_or_default());
        }
        all.sort_by_key(|e| (e.time.0, e.board));
        if !all.is_empty() {
            let _ = self.send(PipelineItem::Events(all));
        }
    }
}
