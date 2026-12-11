//! Ring overflow end to end (plan 12 AR-27): a paced fake board whose background record rate
//! (`emit_rate_records_per_us`) puts more records into its capture ring per grant window than the ring holds
//! drops the oldest and reports them in a `DROPPED` record; the real decoder and `Simulation` count them, raise
//! `FLOW_RING_DROPPED` and halve the grant window until the records fit: the drops stop. A socket pair stands in for the
//! firmware's record channel; grants travel back through the real return writer.
#![allow(unsafe_code)]
use bench_ingest::channel::{BoardChannelSource, SourceResult};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::return_writer::ReturnWriter;
use bench_ingest::{DecodeOutput, Decoder};
use bench_simulator::run::{pump, Simulation};
use bench_simulator::sink::{ReturnOp, ReturnSink};
use bench_testkit::fake_board::{BoardScript, FakeBoard, ScriptStep};
use bench_types::NullLogger;
use std::collections::VecDeque;
use std::os::fd::RawFd;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Grants go to the board through the return writer; inputs and `Hello` requests are not needed here.
struct Writer {
    channel: ReturnWriter,
    grant_enabled: bool,
}

impl ReturnSink for Writer {
    fn write(&mut self, _slot: u8, ops: &[ReturnOp]) {
        if !self.grant_enabled {
            return;
        }
        for op in ops {
            if let ReturnOp::Grant(limit) = op {
                self.channel.grant(*limit);
            }
        }
        self.channel.flush();
    }
}

/// What one run ended with.
struct Outcome {
    finished: bool,
    window_us: u64,
    dropped: u64,
    raised: bool,
    steps: u64,
    /// `(virtual wall ms, window µs, dropped records so far)` whenever one of the two changed.
    history: Vec<(u128, u64, u64)>,
    /// Virtual wall time at the end of the run, ms.
    wall_ms: u128,
}

/// Runs a 2 s move (16,000 steps at 8,000 steps/s) with a background record every 100 µs of simulated time
/// through a capture ring of `capacity` records, until the board finishes or 30 s pass.
fn run(capacity: usize) -> Outcome {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array for two descriptors.
    assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
    let (bench, firmware) = (fds[0], fds[1]);
    // SAFETY: a duplicate of the bench end for the writer, which does not own the source's descriptor.
    let writer_fd = unsafe { libc::dup(bench) };
    let mut script = BoardScript::new(
        2,
        vec![ScriptStep::MoveLinear { target_steps: [16_000, 0, 0, 0, 0, 0], feed_steps_per_s: 8000.0 }],
    );
    script.ring_capacity_records = Some(capacity);
    script.emit_rate_records_per_us = Some(0.01);
    script.pace_reports = true;
    let board = FakeBoard::start(script, firmware);
    let mut source = BoardChannelSource::new(256);
    source.attach(0, 1, bench);
    let mut sim = Simulation::new("m1", 1, Arc::new(NullLogger));
    let slot = sim.attach("board0", 1).expect("board0 attaches");
    let mut decoder = Decoder::new(slot, 1);
    let mut sink = Writer { channel: ReturnWriter::new(writer_fd), grant_enabled: true };
    let mut items: VecDeque<PipelineItem> = VecDeque::new();
    let mut steps = 0;
    let mut history: Vec<(u128, u64, u64)> = Vec::new();
    let start = Instant::now();
    // Virtual wall clock, 10 ms per turn: the bench grants as soon as a pace report arrives, so in real time the
    // whole move would pass before the first 100 ms flow sample.
    let mut wall_us = 1_000_000_u64;
    let mut is_drained = false;
    let finished = loop {
        // Finished only once the socket is drained too: records may still be queued when the board says so.
        let is_board_done = board.stats().finished.load(Ordering::SeqCst);
        // Stop requesting new PACE reports while draining the last packets of the move.
        sink.grant_enabled = !is_board_done;
        if is_board_done && is_drained && items.is_empty() {
            break true;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let stats = board.stats();
            eprintln!(
                "ring {capacity} stalled: grant={}, time={}, dropped packets={}, decoded steps={steps}, flow={:?}",
                stats.grant_us.load(Ordering::SeqCst),
                stats.time_us.load(Ordering::SeqCst),
                stats.dropped_packets.load(Ordering::SeqCst),
                sim.flow_status().flow,
            );
            break false;
        }
        let received = source.next(Duration::from_millis(2));
        is_drained = is_board_done && !matches!(received, SourceResult::Packet(_));
        if let SourceResult::Packet(p) = received {
            let mut out = DecodeOutput::default();
            decoder.decode_packet(&p.bytes, &mut out);
            steps += out
                .events
                .iter()
                .filter(|e| matches!(e.kind, bench_ingest::BenchEventKind::Step { .. }))
                .count() as u64;
            items.push_back(PipelineItem::Events(out.events));
        }
        wall_us += 10_000;
        pump(&mut sim, &mut || items.pop_front(), &mut sink, wall_us);
        let status = sim.flow_status();
        let now = (status.flow.window_us, status.dropped_records);
        if history.last().is_none_or(|&(_, w, d)| (w, d) != now) {
            history.push((u128::from(wall_us / 1000), now.0, now.1));
        }
    };
    // One more flow sample after the last records.
    pump(&mut sim, &mut || None, &mut sink, wall_us + 200_000);
    let status = sim.flow_status();
    let raised = sim.snapshot(Instant::now()).warnings.iter().any(|w| w.code == "FLOW_RING_DROPPED");
    Outcome {
        finished,
        window_us: status.flow.window_us,
        dropped: status.dropped_records,
        raised,
        steps,
        history,
        wall_ms: u128::from(wall_us / 1000),
    }
}

#[test]
fn a_window_larger_than_the_ring_drops_records_and_the_bench_halves_it_until_they_fit() {
    // A 100 ms window holds about 1,000 background and 800 step records, more than the 600-record ring: each
    // window drops 1,200. A 50 ms window still drops; the 25 ms minimum holds about 450 records, which fit, so the
    // drops stop for the rest of the run.
    let small = run(600);
    println!("window and drop history (wall ms, window us, dropped): {:?}", small.history);
    assert!(small.finished, "the board finished: grants kept coming after the drops");
    assert!(small.dropped > 0, "the ring overflowed and DROPPED reached the simulation");
    assert!(small.raised, "FLOW_RING_DROPPED was raised");
    assert_eq!(small.window_us, 25_000, "the window was halved twice, to the minimum");
    assert!(small.steps < 16_000, "dropped records include steps");
    let end = small.wall_ms;
    let last_drop = small.history.iter().filter(|h| h.2 == small.dropped).map(|h| h.0).min().unwrap_or(0);
    assert!(last_drop * 4 <= end * 3, "the drops stopped: last at {last_drop} ms of {end} ms");
    // Control: a ring larger than any window loses nothing and keeps the nominal window.
    let large = run(100_000);
    assert!(large.finished);
    assert_eq!((large.dropped, large.raised, large.steps), (0, false, 16_000));
    assert_eq!(large.window_us, 100_000);
}
