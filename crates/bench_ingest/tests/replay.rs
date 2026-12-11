//! Recording and replay (plan 02 steps 2.9 and 2.10): determinism of the event hash, return records, lossy refusal.
use bench_ingest::decoder::{DecodeOutput, Decoder};
use bench_ingest::recorder::Recorder;
use bench_ingest::replay::{event_hash, open_as_reference, replay, LossyReference, ReplayMode};
use bench_ingest::sbrec::{self, entry, Meta, Writer};
use bench_wire::bytes::{put16, put32, put64};
use bench_wire::state::{encode_state, AxisTotals, FullState};
use bench_wire::{put_record, record_kind as k};

fn packets() -> Vec<Vec<u8>> {
    let mut hello = Vec::new();
    put16(&mut hello, 2);
    put32(&mut hello, 4);
    put64(&mut hello, 0);
    put32(&mut hello, 65536);
    hello.push(0);
    let mut first = Vec::new();
    put_record(&mut first, k::HELLO, 0, 1, 0, &hello);
    put_record(&mut first, k::DECLARE, 0, 1, 0, b"R\nA x alpha PA0 PA1 0 80\n");
    let mut steps = Vec::new();
    for i in 0..200u64 {
        put_record(&mut steps, k::STEP, 0, 1, 1000 + i * 50, &[1]);
    }
    let full = FullState {
        axes: vec![AxisTotals { axis: 0, position: 200, up: 200, down: 0 }],
        ..FullState::default()
    };
    let body = encode_state(&full, 2);
    let mut p = Vec::new();
    put16(&mut p, body.len() as u16);
    p.extend_from_slice(&body);
    let mut keyframe = Vec::new();
    put_record(&mut keyframe, k::STATE, 0, 1, 11_000, &p);
    vec![first, steps, keyframe]
}

fn recording(lossy: bool) -> sbrec::Recording {
    let meta = Meta {
        created: "2026-11-22 10:00:00".into(),
        bench_version: "t".into(),
        machine_id: "m".into(),
        note: String::new(),
        ..Default::default()
    };
    let mut w = Writer::new(Vec::new(), &meta).unwrap();
    w.append(entry::GENERATION_START, 0, 4, 0, None, b"{}").unwrap();
    let mut over = Vec::new();
    put_record(&mut over, k::INPUT, 23, 1, 4500, &[1]);
    for (i, p) in packets().iter().enumerate() {
        w.append(entry::FROM_FIRMWARE, 0, 4, i as u64, sbrec::packet_time(p), p).unwrap();
        if i == 1 {
            w.append(entry::TO_FIRMWARE, 0, 4, 9, None, &over).unwrap();
        }
    }
    w.lossy = lossy;
    sbrec::parse(&w.finish().unwrap()).unwrap()
}

#[test]
fn replay_is_deterministic_and_pacing_independent() {
    let r = recording(false);
    let a = replay(&r, ReplayMode::AsFastAsPossible);
    let b = replay(&r, ReplayMode::AsFastAsPossible);
    assert_eq!(event_hash(&a), event_hash(&b));
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    assert_eq!(a.counters[0].2.keyframes_verified, 1);
    let fast_clock = replay(&r, ReplayMode::Realtime { speed: 100.0 });
    assert_eq!(event_hash(&fast_clock), event_hash(&a));
    let stepped = replay(&r, ReplayMode::Stepped { until_us: None, events: Some(50) });
    assert!(stepped.events.len() < a.events.len());
    assert_eq!(
        stepped.events[..],
        a.events[..stepped.events.len()],
        "a stepped run is a prefix of the full run"
    );
}

#[test]
fn recorded_returns_carry_their_stream_position() {
    let a = replay(&recording(false), ReplayMode::AsFastAsPossible);
    // the override was written after the second packet: 2 declaration events + hello + 200 steps precede it
    assert_eq!(a.recorded_returns.len(), 1);
    let answer = a.recorded_returns[0];
    assert_eq!(
        (answer.board, answer.generation, answer.pin, answer.level, answer.at_us),
        (0, 4, 23, 1, 4500)
    );
    assert_eq!(
        answer.position as usize,
        a.events.iter().take_while(|e| !matches!(e.kind, bench_ingest::BenchEventKind::FullState(_))).count()
    );
}

#[test]
fn a_lossy_recording_is_not_a_reference() {
    assert_eq!(open_as_reference(&recording(true)), Err(LossyReference));
    assert_eq!(open_as_reference(&recording(false)), Ok(()));
}

#[test]
fn a_recording_started_mid_generation_replays_the_same_events() {
    let all = packets();
    let mut live = Decoder::new(0, 4);
    let mut before = DecodeOutput::default();
    live.decode_packet(&all[0], &mut before);
    let checkpoint = live.checkpoint();
    let mut expected = DecodeOutput::default();
    let meta = Meta {
        created: String::new(),
        bench_version: "t".into(),
        machine_id: "m".into(),
        note: String::new(),
        ..Default::default()
    };
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("mid.sbrec");
    let _ = std::fs::remove_file(&path);
    let recorder = Recorder::create(&path, &meta).unwrap();
    recorder.append(entry::GENERATION_START, 0, 4, b"{}");
    recorder.append(entry::CHECKPOINT, 0, 4, &serde_json::to_vec(&checkpoint).unwrap());
    let mut restored = Decoder::restore(&checkpoint);
    for p in &all[1..] {
        recorder.append(entry::FROM_FIRMWARE, 0, 4, p);
        restored.decode_packet(p, &mut expected);
    }
    let stats = recorder.stats();
    let closed = recorder.close().unwrap();
    assert_eq!((closed.entries, closed.lossy), (4, false));
    assert_eq!(stats.records(), 201);
    assert!(Recorder::create(&path, &meta).is_err(), "an existing recording is never overwritten");
    let read = sbrec::parse(&std::fs::read(&path).unwrap()).unwrap();
    assert!(!read.truncated);
    let result = replay(&read, ReplayMode::AsFastAsPossible);
    assert_eq!(result.events, expected.events);
    assert_eq!(result.events.len(), {
        let mut continued = DecodeOutput::default();
        for p in &all[1..] {
            live.decode_packet(p, &mut continued);
        }
        continued.events.len()
    });
}

#[test]
fn a_slow_writer_drops_entries_without_blocking_and_marks_the_file() {
    let meta = Meta {
        created: String::new(),
        bench_version: "t".into(),
        machine_id: "m".into(),
        note: String::new(),
        ..Default::default()
    };
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("slow.sbrec");
    let _ = std::fs::remove_file(&path);
    let recorder = Recorder::create_slowed(&path, &meta, std::time::Duration::from_millis(1)).unwrap();
    let packet = packets().remove(0);
    let started = std::time::Instant::now();
    for _ in 0..8000 {
        recorder.append(entry::FROM_FIRMWARE, 0, 4, &packet);
    }
    // At 1 ms per entry a blocking tee would take 8 s.
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    assert!(recorder.stats().is_lossy());
    let closed = recorder.close().unwrap();
    assert!(closed.lossy && closed.entries < 8000);
    let read = sbrec::parse(&std::fs::read(&path).unwrap()).unwrap();
    assert!(read.lossy, "the footer carries the flag");
    assert_eq!(read.entries.iter().filter(|e| e.kind == entry::NOTE).count(), 1);
    assert_eq!(open_as_reference(&read), Err(LossyReference));
}

#[test]
fn replay_keeps_multiple_positions_for_one_pin_and_the_firmware_read_time() {
    use bench_ingest::event::{BenchEventKind, EventPosition, InputPosition};

    let sent = [
        None,
        Some(EventPosition { board: 0, generation: 4, ordinal: 42 }),
        Some(EventPosition { board: 0, generation: 4, ordinal: 43 }),
    ];
    let mut out = Writer::new(Vec::new(), &Meta::default()).unwrap();
    out.append(entry::FROM_FIRMWARE, 0, 4, 0, Some(0), &packets()[0]).unwrap();
    let held = EventPosition { board: 0, generation: 4, ordinal: 45 };
    let positions = serde_json::to_vec(&[
        InputPosition::Source(23, sent[0]),
        InputPosition::Held(23, sent[1], held),
        InputPosition::Source(23, sent[2]),
    ])
    .unwrap();
    out.append(entry::INPUT_POSITIONS, 0, 4, 0, None, &positions).unwrap();
    let mut batch = Vec::new();
    for (time, level) in [(100, 1), (101, 0), (101, 1)] {
        put_record(&mut batch, k::INPUT, 23, 1, time, &[level]);
    }
    out.append(entry::TO_FIRMWARE, 0, 4, 0, None, &batch).unwrap();
    batch.clear();
    for (read, time) in [(false, 105), (true, 107)] {
        let mut payload = vec![1, u8::from(read)];
        put64(&mut payload, 3);
        put64(&mut payload, 101);
        put64(&mut payload, time);
        put_record(&mut batch, k::INPUT, 23, 1, 110, &payload);
    }
    out.append(entry::FROM_FIRMWARE, 0, 4, 0, Some(110), &batch).unwrap();
    let replay = replay(&sbrec::parse(&out.finish().unwrap()).unwrap(), ReplayMode::AsFastAsPossible);
    assert_eq!(replay.recorded_returns.iter().map(|event| event.source_event).collect::<Vec<_>>(), sent);
    assert_eq!(
        replay.recorded_returns.iter().map(|event| event.held_event).collect::<Vec<_>>(),
        [None, Some(held), None],
    );
    assert_eq!(replay.recorded_returns.iter().map(|event| event.level).collect::<Vec<_>>(), [1, 0, 1]);
    let observed: Vec<_> = replay
        .events
        .iter()
        .filter_map(|event| {
            let BenchEventKind::InputObservation(observation) = event.kind else { return None };
            assert_eq!((event.time.0, observation.command_id, observation.requested_at.0), (110, 3, 101));
            Some((observation.first_read, observation.observed_at.0))
        })
        .collect();
    assert_eq!(observed, [(false, 105), (true, 107)]);
    assert!(replay.warnings.is_empty(), "{:?}", replay.warnings);
}
