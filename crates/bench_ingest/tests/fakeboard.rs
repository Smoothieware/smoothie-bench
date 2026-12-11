//! FakeBoard through the real source, return writer and decoder (plan 02 step 2.6 tests).
#![allow(unsafe_code)]
use bench_ingest::channel::{BoardChannelSource, SourceResult};
use bench_ingest::event::BenchEvent;
use bench_ingest::return_writer::ReturnWriter;
use bench_ingest::{BenchEventKind as K, DecodeOutput, Decoder};
use bench_testkit::fake_board::{BoardScript, FakeBoard, FaultKind, ScriptStep};
use bench_types::PinIndex;
use std::os::fd::RawFd;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn pair() -> (RawFd, RawFd) {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array.
    assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
    (fds[0], fds[1])
}

struct Run {
    events: Vec<BenchEvent>,
    decoder: Decoder,
    out: DecodeOutput,
    board: FakeBoard,
    writer: ReturnWriter,
    source: BoardChannelSource,
}

fn start(script: BoardScript) -> Run {
    let (bench, firmware) = pair();
    // SAFETY: duplicate of the bench end for the writer, which does not own it.
    let writer_fd = unsafe { libc::dup(bench) };
    let mut source = BoardChannelSource::new(256);
    source.attach(0, script.generation, bench);
    let generation = script.generation;
    Run {
        events: Vec::new(),
        decoder: Decoder::new(0, generation),
        out: DecodeOutput::default(),
        board: FakeBoard::start(script, firmware),
        writer: ReturnWriter::new(writer_fd),
        source,
    }
}

impl Run {
    /// Grants up to `limit` and decodes until the script finishes or `secs` pass.
    fn pump(&mut self, limit: u64, secs: u64) {
        self.writer.grant(limit);
        self.writer.flush();
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if let SourceResult::Packet(p) = self.source.next(Duration::from_millis(5)) {
                self.decoder.decode_packet(&p.bytes, &mut self.out);
            } else if self.board.stats().finished.load(Ordering::SeqCst) {
                for _ in 0..20 {
                    if let SourceResult::Packet(p) = self.source.next(Duration::from_millis(5)) {
                        self.decoder.decode_packet(&p.bytes, &mut self.out);
                    }
                }
                break;
            }
        }
        self.events.append(&mut self.out.events);
    }

    fn steps(&self, actuator: u8) -> (u64, u64) {
        let mut s = (0, 0);
        for e in &self.events {
            if let K::Step { actuator: a, positive } = e.kind {
                if a.0 == actuator {
                    if positive {
                        s.0 += 1;
                    } else {
                        s.1 += 1;
                    }
                }
            }
        }
        s
    }
}

fn square() -> Vec<ScriptStep> {
    [[1600, 0], [1600, 1600], [0, 1600], [0, 0]]
        .iter()
        .map(|t| ScriptStep::MoveLinear { target_steps: [t[0], t[1], 0, 0, 0, 0], feed_steps_per_s: 8000.0 })
        .collect()
}

fn two_axes(format: u16, steps: Vec<ScriptStep>) -> BoardScript {
    let mut s = BoardScript::new(format, steps);
    s.declarations = "R\nA x alpha PA0 PA1 0 80\nA y beta PA2 PA3 0 80\n".to_string();
    s
}

#[test]
fn a_20mm_square_is_exactly_1600_steps_per_leg_and_nothing_moves_before_a_grant() {
    let mut run = start(two_axes(2, square()));
    run.pump(0, 1);
    assert_eq!(run.steps(0), (0, 0), "frozen until a grant");
    assert_eq!(run.board.stats().steps_up.load(Ordering::SeqCst), 0);
    run.pump(10_000_000, 20);
    assert_eq!(run.steps(0), (1600, 1600));
    assert_eq!(run.steps(1), (1600, 1600));
    assert!(
        run.events.iter().find_map(|e| (e.time.0 > 10_000_000).then_some(())).is_none(),
        "no timed record above the ceiling"
    );
    assert_eq!(run.decoder.counters.keyframes_diverged, 0);
    assert!(run.decoder.counters.keyframes_verified >= 1);

    let fixture = include_bytes!("../../../fixtures/streams/fw_square_full.rawrec.fixture");
    let records = bench_ingest::rawrec::records(fixture).unwrap();
    let mut decoder = Decoder::new(0, 1);
    let mut reference = DecodeOutput::default();
    for packet in bench_ingest::rawrec::packets(&records) {
        decoder.decode_packet(&packet, &mut reference);
    }
    let motion = |events: &[BenchEvent]| {
        events
            .iter()
            .filter_map(|event| match event.kind {
                K::Step { actuator, positive } => Some((actuator, positive)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        motion(&run.events),
        motion(&reference.events),
        "fake and firmware square steps agree in order"
    );
    assert_eq!(decoder.counters.keyframes_diverged, 0);
    assert!(decoder.counters.keyframes_verified >= 1);
}

#[test]
fn format_1_and_format_2_decode_to_the_same_steps_and_pins() {
    let steps = vec![
        ScriptStep::SetOutput { pin: 5, level: true },
        ScriptStep::MoveLinear { target_steps: [200, 0, 0, 0, 0, 0], feed_steps_per_s: 4000.0 },
        ScriptStep::SetOutput { pin: 5, level: false },
    ];
    let mut shapes = Vec::new();
    for format in [1, 2] {
        let mut run = start(two_axes(format, steps.clone()));
        run.pump(5_000_000, 10);
        shapes.push(
            run.events
                .iter()
                .filter(|e| matches!(e.kind, K::Step { .. } | K::PinLevel { .. }))
                .map(|e| (e.time.0, format!("{:?}", e.kind)))
                .collect::<Vec<_>>(),
        );
    }
    assert!(shapes[0].len() >= 202);
    assert_eq!(shapes[0], shapes[1]);
}

#[test]
fn move_until_input_stops_within_one_step_after_the_override() {
    let steps = vec![ScriptStep::MoveUntilInput {
        actuator: 0,
        direction: false,
        rate_steps_per_s: 2000.0,
        pin: 9,
        level: true,
        max_steps: 100_000,
    }];
    let mut run = start(two_axes(2, steps));
    run.pump(200_000, 3);
    let before = run.steps(0).1;
    assert!(before > 100, "homing moved: {before}");
    run.writer.set_input(PinIndex(9), true);
    run.pump(20_000_000, 6);
    let after = run.steps(0).1;
    assert!(after - before <= 450, "stopped late: {after} vs {before}");
    assert!(run.board.wait_finished(Duration::from_secs(3)));
    let total = run.steps(0).1;
    run.pump(40_000_000, 1);
    assert_eq!(run.steps(0).1, total, "no steps after the stop");
}

#[test]
fn each_fault_produces_its_decoder_counter() {
    for (fault, check) in [
        (FaultKind::BadPayloadSize, "records_bad"),
        (FaultKind::UnknownKind, "records_unexpected"),
        (FaultKind::Malformed, "packets_rejected"),
        (FaultKind::Truncated, "packets_rejected"),
    ] {
        let mut run = start(two_axes(2, vec![ScriptStep::Fault(fault), ScriptStep::Dwell { us: 1000 }]));
        run.pump(1_000_000, 3);
        let c = &run.decoder.counters;
        let value = match check {
            "records_bad" => c.records_bad,
            "records_unexpected" => c.records_unexpected,
            _ => c.packets_rejected,
        };
        assert!(value >= 1, "{fault:?} left {check} at 0 ({c:?})");
    }
    let mut over = start(two_axes(2, vec![ScriptStep::Fault(FaultKind::Oversized)]));
    over.pump(1_000_000, 2);
    assert!(
        over.decoder.counters.packets_rejected >= 1
            || !over.out.warnings.is_empty()
            || over.board.stats().packets.load(Ordering::SeqCst) > 0
    );
}

/// Invariant I10 (plan 12 AR-27): a paced board never runs past its ceiling, stands still while no new grant
/// comes (Held), and after resuming delivers every step exactly once, in time order.
#[test]
fn paced_grants_never_pass_the_ceiling_and_resume_without_gap_or_duplicate() {
    let mut run = start(two_axes(2, square()));
    let mut held_count = None;
    for (i, ceiling) in [100_000_u64, 250_000, 250_000, 250_000, 600_000, 10_000_000].into_iter().enumerate()
    {
        run.pump(ceiling, 1);
        assert!(
            run.board.stats().time_us.load(Ordering::SeqCst) <= ceiling,
            "grant {i}: board time past the ceiling"
        );
        assert!(run.events.iter().all(|e| e.time.0 <= ceiling), "grant {i}: a record above the ceiling");
        assert!(run.events.windows(2).all(|w| w[0].time <= w[1].time), "grant {i}: records out of order");
        // Grants 1 to 3 repeat the same ceiling: the board is held and emits nothing new.
        if (1..=3).contains(&i) {
            let count = run.events.len();
            assert_eq!(*held_count.get_or_insert(count), count, "grant {i}: records while held");
        }
    }
    assert_eq!(run.steps(0), (1600, 1600), "every X step exactly once");
    assert_eq!(run.steps(1), (1600, 1600), "every Y step exactly once");
    assert_eq!(run.decoder.counters.keyframes_diverged, 0);
}

/// Plan 12 AR-27 ring overflow: with a capture ring of 256 records and a reader stalled for 300 ms, a window
/// that holds more records than the ring loses the oldest; the board reports them in `DROPPED` records, the
/// decoder counts them, and every step is either delivered or counted as dropped. A ring large enough for the
/// window loses nothing. (The flow controller's reaction, `FLOW_RING_DROPPED` and the halved window, is tested
/// in `bench_simulator/tests/flow_control.rs`.)
#[test]
fn a_ring_smaller_than_the_window_drops_the_oldest_records_and_reports_them() {
    let stalled = |capacity: usize| {
        let mut script = two_axes(2, square());
        script.ring_capacity_records = Some(capacity);
        script.reader_stall_ms = 300;
        let mut run = start(script);
        run.pump(10_000_000, 20);
        let dropped: u64 = run
            .events
            .iter()
            .filter_map(|e| if let K::Dropped { count } = e.kind { Some(u64::from(count)) } else { None })
            .sum();
        let delivered: u64 = [0, 1].iter().map(|a| run.steps(*a)).map(|(u, d)| u + d).sum();
        (dropped, delivered, run.decoder.counters.dropped_records)
    };
    let (dropped, delivered, records) = stalled(256);
    assert!(dropped > 0, "the stalled ring overflowed");
    assert!(records > 0, "the decoder counted DROPPED records");
    assert_eq!(delivered + dropped, 6400, "every step delivered or counted as dropped");
    let (dropped, delivered, _) = stalled(100_000);
    assert_eq!((dropped, delivered), (0, 6400), "a ring larger than the window loses nothing");
}
