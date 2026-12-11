//! Pipeline against FakeBoards (plan 02 step 2.8 tests).
#![allow(unsafe_code)]
use bench_ingest::pipeline::{Pipeline, PipelineConfig, PipelineItem};
use bench_ingest::BenchEventKind as K;
use bench_testkit::fake_board::{BoardScript, FakeBoard, ScriptStep};
use std::os::fd::RawFd;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn pair() -> (RawFd, RawFd) {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array.
    assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
    (fds[0], fds[1])
}

#[test]
fn recording_captures_sent_input_with_destination_and_time() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("answers-{}.sbrec", std::process::id()));
    let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let (bench, firmware) = pair();
    pipeline.attach(1, 7, bench, None);
    // Inputs are held back until the pipeline has announced the generation.
    loop {
        let item = rx.recv_timeout(Duration::from_secs(10)).expect("generation start");
        if matches!(item, PipelineItem::Generation { board: 1, generation: 7, ended: None }) {
            break;
        }
    }
    pipeline
        .start_recording(&path, bench_ingest::sbrec::Meta::default(), std::collections::BTreeMap::default())
        .unwrap();
    let source_event = bench_ingest::event::EventPosition { board: 1, generation: 7, ordinal: 42 };
    pipeline
        .with_return(1, |writer| {
            writer.set_positioned_input(bench_types::PinIndex(22), true, 1234, Some(source_event));
        })
        .unwrap();
    pipeline.stop_recording().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let recording = bench_ingest::sbrec::read(bytes.as_slice()).unwrap();
    assert!(!recording.lossy);
    let replay = bench_ingest::replay::replay(&recording, bench_ingest::replay::ReplayMode::AsFastAsPossible);
    assert_eq!(
        replay.recorded_returns,
        [bench_ingest::replay::RecordedInput {
            held_event: None,
            position: 0,
            source_event: Some(source_event),
            board: 1,
            generation: 7,
            pin: 22,
            level: 1,
            at_us: 1234,
        }]
    );
    pipeline.stop();
    // SAFETY: the test's firmware socket is still owned by the test.
    unsafe { libc::close(firmware) };
}

#[test]
fn replacement_records_its_start_before_reasserting_the_latest_input() {
    use bench_ingest::sbrec::{entry, BoardContext};
    use bench_types::PinIndex;
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("restart-orders-{}.sbrec", std::process::id()));
    let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let context = |configuration: &str| {
        Some(Box::new(BoardContext {
            board_id: "board1".into(),
            config_ini: configuration.to_owned(),
            ..BoardContext::default()
        }))
    };
    let (bench, first) = pair();
    pipeline.attach_with_context(1, 7, bench, None, context("first"));
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(1)),
        Ok(PipelineItem::Generation { generation: 7, .. })
    ));
    pipeline
        .start_recording(&path, bench_ingest::sbrec::Meta::default(), std::collections::BTreeMap::default())
        .unwrap();
    pipeline
        .with_generation_return(1, 7, |writer| {
            for level in [true, false, true] {
                writer.set_input(PinIndex(22), level);
            }
        })
        .unwrap();
    let (bench, second) = pair();
    pipeline.attach_with_context(1, 8, bench, None, context("second"));
    assert!(pipeline.with_generation_return(1, 7, |writer| writer.set_input(PinIndex(22), false)).is_none());
    pipeline.with_generation_return(1, 8, bench_ingest::return_writer::ReturnWriter::request_hello).unwrap();
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(1)),
        Ok(PipelineItem::Generation { generation: 7, ended: Some(_), .. })
    ));
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(1)),
        Ok(PipelineItem::Generation { generation: 8, ended: None, .. })
    ));
    pipeline.with_generation_return(1, 8, |_| {}).unwrap();
    pipeline.stop_recording().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let recording = bench_ingest::sbrec::read(bytes.as_slice()).unwrap();
    assert!(!recording.lossy);
    let contexts: Vec<_> = recording
        .entries
        .iter()
        .filter(|e| e.kind == entry::GENERATION_START)
        .map(|e| {
            let context: BoardContext = serde_json::from_slice(&e.body).unwrap();
            (e.generation, context.config_ini)
        })
        .collect();
    assert_eq!(contexts, [(7, "first".into()), (8, "second".into())]);
    let second_start = recording
        .entries
        .iter()
        .position(|e| e.kind == entry::GENERATION_START && e.generation == 8)
        .unwrap();
    let second_return =
        recording.entries.iter().position(|e| e.kind == entry::TO_FIRMWARE && e.generation == 8).unwrap();
    assert!(second_start < second_return);
    let replay = bench_ingest::replay::replay(&recording, bench_ingest::replay::ReplayMode::AsFastAsPossible);
    let inputs = replay.recorded_returns.iter().map(|r| (r.generation, r.level)).collect::<Vec<_>>();
    assert_eq!(inputs, [(7, 1), (7, 0), (7, 1), (8, 1)]);
    pipeline.stop();
    // SAFETY: the test still owns the peers.
    unsafe {
        libc::close(first);
        libc::close(second);
    }
}

fn script(axis_pins: &str, target: i64, generation: u32) -> BoardScript {
    let mut s = BoardScript::new(
        2,
        vec![ScriptStep::MoveLinear { target_steps: [target, 0, 0, 0, 0, 0], feed_steps_per_s: 8000.0 }],
    );
    s.declarations = format!("R\nA x alpha {axis_pins} 0 80\n");
    s.generation = generation;
    s
}

fn drain(
    rx: &Receiver<PipelineItem>,
    secs: u64,
    until_end_steps: Option<usize>,
) -> (Vec<bench_ingest::event::BenchEvent>, usize, usize) {
    let end = Instant::now() + Duration::from_secs(secs);
    let (mut events, mut checkpoints, mut generations) = (Vec::new(), 0, 0);
    while Instant::now() < end {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(PipelineItem::Events(mut e)) => events.append(&mut e),
            Ok(PipelineItem::Checkpoint(_)) => checkpoints += 1,
            Ok(PipelineItem::Generation { .. }) => generations += 1,
            Ok(PipelineItem::EndOfStream) => break,
            Ok(PipelineItem::Warning(_)) | Err(_) => {}
        }
        if until_end_steps
            .is_some_and(|n| events.iter().filter(|e| matches!(e.kind, K::Step { .. })).count() >= n)
        {
            break;
        }
    }
    (events, checkpoints, generations)
}

#[test]
fn one_board_through_the_pipeline_yields_every_step_and_checkpoints() {
    let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let (bench, firmware) = pair();
    pipeline.attach(0, 1, bench, None);
    let board = FakeBoard::start(script("PA0 PA1", 800, 1), firmware);
    pipeline.with_return(0, |w| w.grant(10_000_000));
    let (events, checkpoints, generations) = drain(&rx, 10, Some(800));
    assert_eq!(events.iter().filter(|e| matches!(e.kind, K::Step { positive: true, .. })).count(), 800);
    assert!(events.windows(2).all(|w| w[0].time <= w[1].time));
    assert!(checkpoints >= 1 && generations >= 1);
    assert!(board.stats().steps_up.load(Ordering::SeqCst) >= 800);
    let counters = pipeline.stop();
    assert!(counters.packets > 0 && counters.events >= 800);
}

#[test]
fn paced_high_rate_board_delivers_every_step_through_the_live_pipeline() {
    let (pipeline, receiver) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let progress = pipeline.progress();
    let (bench, firmware) = pair();
    pipeline.attach(0, 1, bench, None);
    let mut script = BoardScript::new(
        2,
        vec![ScriptStep::MoveLinear { target_steps: [10_000; 6], feed_steps_per_s: 100_000.0 }],
    );
    script.declarations = "R\nA x alpha PA0 PA1 0 80\nA y beta PA2 PA3 0 80\nA z gamma PA4 PA5 0 80\nA a delta PA6 PA7 0 80\nA b epsilon PB0 PB1 0 80\nA c zeta PB2 PB3 0 80\n".to_owned();
    script.ring_capacity_records = Some(65_536);
    script.pace_reports = true;
    let board = FakeBoard::start(script, firmware);
    let mut steps = [0; 6];
    let mut received = 0;
    let mut peak_backlog = 0;
    let deadline = Instant::now() + Duration::from_secs(15);
    while steps != [10_000; 6] {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let item =
            receiver.recv_timeout(remaining).expect("high-rate board stalled before all steps arrived");
        received += 1;
        peak_backlog = peak_backlog.max(progress.items_sent().saturating_sub(received));
        if let PipelineItem::Events(events) = item {
            for event in events {
                match event.kind {
                    K::Step { actuator, positive: true } => steps[usize::from(actuator.0)] += 1,
                    K::PaceReport { limit, .. } => {
                        pipeline.with_return(0, |writer| writer.grant(limit.0 + 10_000)).unwrap();
                    }
                    K::Dropped { count } => panic!("board dropped {count} records"),
                    _ => {}
                }
            }
        }
        assert!(steps.iter().all(|&count| count <= 10_000));
    }
    assert_eq!(board.stats().dropped_packets.load(Ordering::SeqCst), 0);
    let counters = pipeline.stop();
    assert!(counters.reader_queue_max_depth > 0);
    println!(
        "live ingest: 60000 steps in 100 ms of simulated time, reader queue peak {} packets, observed output backlog {peak_backlog} items",
        counters.reader_queue_max_depth
    );
}

#[test]
fn stop_does_not_wait_for_a_consumer_to_drain_a_full_output_queue() {
    let config = PipelineConfig { output_queue: 1, ..PipelineConfig::default() };
    let (pipeline, receiver) = Pipeline::start(&config).unwrap();
    let mut peers = Vec::new();
    for slot in 0..2 {
        let (bench, firmware) = pair();
        pipeline.attach(slot, 1, bench, None);
        peers.push(firmware);
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let progress = pipeline.progress();
    while progress.items_sent() == 0 {
        assert!(Instant::now() < deadline, "pipeline did not publish a generation");
        std::thread::sleep(Duration::from_millis(1));
    }
    let started = Instant::now();
    pipeline.stop();
    assert!(started.elapsed() < Duration::from_millis(500));
    assert!(matches!(receiver.try_recv(), Ok(PipelineItem::Generation { .. })));
    for firmware in peers {
        // SAFETY: the test owns each firmware end.
        unsafe { libc::close(firmware) };
    }
}

#[test]
fn two_boards_merge_in_time_order_with_ties_by_slot() {
    let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let mut boards = Vec::new();
    for (slot, pins) in [(0u8, "PA0 PA1"), (1u8, "PA2 PA3")] {
        let (bench, firmware) = pair();
        pipeline.attach(slot, 1, bench, None);
        boards.push(FakeBoard::start(script(pins, 400, 1), firmware));
    }
    for slot in 0..2 {
        pipeline.with_return(slot, |w| w.grant(10_000_000));
    }
    let (events, _, _) = drain(&rx, 10, Some(800));
    let steps: Vec<_> = events.iter().filter(|e| matches!(e.kind, K::Step { .. })).collect();
    assert_eq!(steps.len(), 800);
    assert!(steps.windows(2).all(|w| (w[0].time.0, w[0].board) <= (w[1].time.0, w[1].board)), "merged order");
    pipeline.stop();
}

#[test]
fn restart_from_the_last_checkpoint_loses_and_doubles_no_step() {
    let (bench_main, firmware) = pair();
    let board = FakeBoard::start(script("PA0 PA1", 3000, 1), firmware);
    // SAFETY: the test keeps its own copy of the bench end, as the main process does.
    let keep = unsafe { libc::dup(bench_main) };
    let (first, rx1) = Pipeline::start(&PipelineConfig::default()).unwrap();
    first.attach(0, 1, bench_main, None);
    first.with_return(0, |w| w.grant(250_000));
    let mut checkpoint = None;
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end && checkpoint.is_none() {
        if let Ok(PipelineItem::Checkpoint(c)) = rx1.recv_timeout(Duration::from_millis(20)) {
            checkpoint = Some(c);
        }
    }
    let checkpoint = checkpoint.expect("a keyframe produced a checkpoint");
    drop(first);
    let (second, rx2) = Pipeline::start(&PipelineConfig::default()).unwrap();
    second.attach(0, 1, keep, Some(checkpoint));
    second.with_return(0, |w| w.grant(100_000_000));
    assert!(board.wait_finished(Duration::from_secs(20)));
    let (events, _, _) = drain(&rx2, 3, None);
    let last_position = events.iter().rev().find_map(|e| match &e.kind {
        K::FullState(s) => s.actuators.iter().find(|a| a.actuator.0 == 0).map(|a| a.position),
        _ => None,
    });
    assert_eq!(last_position, Some(3000), "the final keyframe agrees with the board's own totals");
    second.stop();
}

#[test]
fn shutdown_is_prompt() {
    let (pipeline, _rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let (bench, _firmware) = pair();
    pipeline.attach(0, 1, bench, None);
    let started = Instant::now();
    pipeline.stop();
    assert!(started.elapsed() < Duration::from_millis(500));
}

#[test]
fn the_pipeline_logs_attach_keyframes_recorder_and_stop() {
    use bench_types::logging::{LogEvent, RecordingLogger};
    let logger = Arc::new(RecordingLogger::default());
    let path = std::env::temp_dir().join(format!("sb-pipe-{}.sbrec", std::process::id()));
    let config =
        PipelineConfig { record_to: Some(path.clone()), logger: logger.clone(), ..PipelineConfig::default() };
    let (pipeline, rx) = Pipeline::start(&config).unwrap();
    let (bench, firmware) = pair();
    pipeline.attach(0, 1, bench, None);
    let _board = FakeBoard::start(script("PA0 PA1", 400, 1), firmware);
    pipeline.with_return(0, |w| w.grant(10_000_000));
    let _ = drain(&rx, 10, Some(400));
    pipeline.stop();
    let kinds: Vec<String> = logger.events().into_iter().map(|(_, e)| e.render()).collect();
    for expected in [
        "Recorder opened ",
        "Ingest attached board0",
        "Keyframe board0",
        "Recorder closed entries=",
        "Pipeline stopped events=",
    ] {
        assert!(kinds.iter().any(|l| l.starts_with(expected)), "missing {expected:?} in {kinds:?}");
    }
    assert!(matches!(logger.events().first().map(|e| &e.1), Some(LogEvent::RecorderOpened { .. })));
    let recorded = bench_ingest::sbrec::read(std::fs::File::open(&path).unwrap()).unwrap();
    assert!(!recorded.truncated && recorded.index.is_some());
    let replayed =
        bench_ingest::replay::replay(&recorded, bench_ingest::replay::ReplayMode::AsFastAsPossible);
    assert_eq!(replayed.events.iter().filter(|e| matches!(e.kind, K::Step { .. })).count(), 400);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn teardown_drains_pending_pulses_then_releases_and_handles_a_closed_peer() {
    use bench_ingest::return_writer::ReleaseDrain;
    use bench_types::PinIndex;
    use bench_wire::{parse_records, put_record, record_kind, ROUTE_BENCH};

    let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let (bench, firmware) = pair();
    let size: libc::c_int = 8192;
    // SAFETY: bench is an owned socket and size has the correct type and lifetime.
    assert_eq!(
        unsafe {
            libc::setsockopt(
                bench,
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&raw const size).cast(),
                std::mem::size_of_val(&size) as libc::socklen_t,
            )
        },
        0
    );
    pipeline.attach(0, 1, bench, None);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PipelineItem::Generation { board: 0, generation: 1, ended: None }
    ));

    let pin = PinIndex(22);
    const WRITES: usize = 2000;
    pipeline
        .with_return(0, |writer| {
            for index in 0..WRITES {
                writer.set_input_at(pin, index % 2 == 0, index as u64);
            }
            writer.grant(90_000);
        })
        .unwrap();

    let reader = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        let mut rows = Vec::new();
        'packets: loop {
            let mut socket = libc::pollfd { fd: firmware, events: libc::POLLIN, revents: 0 };
            // SAFETY: valid descriptor owned by the test and valid pollfd pointer.
            assert_eq!(unsafe { libc::poll(&raw mut socket, 1, 2000) }, 1);
            let mut packet = [0u8; 4096];
            // SAFETY: firmware is the owned peer and packet is a writable buffer.
            let count = unsafe { libc::recv(firmware, packet.as_mut_ptr().cast(), packet.len(), 0) };
            assert!(count > 0);
            for row in parse_records(&packet[..count as usize]).unwrap() {
                if row.kind == record_kind::INPUT_DRAIN {
                    assert_eq!(rows.last(), Some(&(WRITES as u64, 2)));
                    // An unrelated delayed receipt cannot confirm this release batch.
                    let mut wrong = row.payload.clone();
                    wrong[0] ^= 0x80;
                    let mut packet = Vec::new();
                    put_record(&mut packet, record_kind::INPUT_DRAIN, 0, ROUTE_BENCH, WRITES as u64, &wrong);
                    put_record(
                        &mut packet,
                        record_kind::INPUT_DRAIN,
                        0,
                        ROUTE_BENCH,
                        WRITES as u64,
                        &row.payload,
                    );
                    // SAFETY: peer descriptor and packet are valid.
                    assert_eq!(
                        unsafe { libc::send(firmware, packet.as_ptr().cast(), packet.len(), 0) },
                        packet.len() as isize
                    );
                    break 'packets;
                }
                assert_eq!(row.kind, record_kind::INPUT, "no grant during teardown");
                assert_eq!(row.index, pin.0);
                rows.push((row.time_us, row.payload[0]));
            }
        }
        // SAFETY: the test owns this peer socket.
        unsafe { libc::close(firmware) };
        rows
    });
    let outcome = pipeline.release_generation_inputs(
        0,
        1,
        WRITES as u64,
        Instant::now() + Duration::from_secs(2),
        |time| {
            let _ = rx.recv_timeout(time);
        },
    );
    assert_eq!(outcome, ReleaseDrain::Applied);
    let rows = reader.join().unwrap();
    assert_eq!(rows.len(), WRITES + 1);
    for (index, row) in rows[..WRITES].iter().enumerate() {
        assert_eq!(*row, (index as u64, u8::from(index % 2 == 0)));
    }
    assert_eq!(rows[WRITES], (WRITES as u64, 2));

    let (bench, firmware) = pair();
    pipeline.attach(0, 2, bench, None);
    loop {
        if matches!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            PipelineItem::Generation { board: 0, generation: 2, ended: None }
        ) {
            break;
        }
    }
    pipeline.with_return(0, |writer| writer.set_input(pin, true)).unwrap();
    // SAFETY: the test owns this peer socket.
    unsafe { libc::close(firmware) };
    assert_eq!(
        pipeline.release_generation_inputs(0, 2, 0, Instant::now() + Duration::from_secs(1), |time| {
            let _ = rx.recv_timeout(time);
        }),
        ReleaseDrain::Closed,
    );
    pipeline.stop();
}

#[test]
fn retry_waits_for_the_original_release_fence_without_sending_new_writes() {
    use bench_ingest::return_writer::ReleaseDrain;
    use bench_types::PinIndex;
    use bench_wire::{parse_records, put_record, record_kind, ROUTE_BENCH};

    let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
    let (bench, firmware) = pair();
    pipeline.attach(0, 7, bench, None);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PipelineItem::Generation { board: 0, generation: 7, ended: None }
    ));
    pipeline.with_return(0, |writer| writer.set_input(PinIndex(22), true)).unwrap();
    let mut buffer = [0u8; 4096];
    let mut read = || {
        // SAFETY: peer fd remains owned by this test and the array is writable.
        let len =
            unsafe { libc::recv(firmware, buffer.as_mut_ptr().cast(), buffer.len(), libc::MSG_DONTWAIT) };
        if len < 0 {
            Vec::new()
        } else {
            parse_records(&buffer[..len as usize]).unwrap()
        }
    };
    assert_eq!(read()[0].payload, [1]);
    let release = |limit| {
        pipeline.release_generation_inputs(0, 7, 42, Instant::now() + limit, |wait| {
            let _ = rx.recv_timeout(wait);
        })
    };
    assert_eq!(release(Duration::from_millis(30)), ReleaseDrain::TimedOut);
    let records = read();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].payload, [2]);
    assert_eq!(records[1].kind, record_kind::INPUT_DRAIN);
    let mut wrong = records[1].payload.clone();
    wrong[0] ^= 0x80;
    let acknowledge = |payload: &[u8]| {
        let mut reply = Vec::new();
        put_record(&mut reply, record_kind::INPUT_DRAIN, 0, ROUTE_BENCH, 42, payload);
        // SAFETY: test owns firmware and reply is valid for this send.
        assert_eq!(
            unsafe { libc::send(firmware, reply.as_ptr().cast(), reply.len(), 0) },
            reply.len() as isize
        );
    };
    acknowledge(&wrong);
    assert_eq!(release(Duration::from_millis(30)), ReleaseDrain::TimedOut);
    assert!(read().is_empty(), "a retry cannot send duplicate releases or a new token");
    acknowledge(&records[1].payload);
    assert_eq!(release(Duration::from_secs(1)), ReleaseDrain::Applied);
    assert!(read().is_empty());
    // SAFETY: the test owns this peer socket.
    unsafe { libc::close(firmware) };
    pipeline.stop();
}
