//! Decoder rules (plan 02 step 2.5), with packets built by `bench_wire::put_record`.
use bench_ingest::event::BenchEventKind as K;
use bench_ingest::{DecodeOutput, Decoder};
use bench_wire::bytes::{put16, put32, put64};
use bench_wire::state::{encode_state, AxisTotals, FullState};
use bench_wire::{put_record, record_kind as k};

const DECL: &str = "R\nA x alpha PA0 PA1 0 80\nN 37 PC5 out\nC ADC1_0 PD0\nW 4 PWM2_1\n";

fn hello(generation: u32, format: u16) -> Vec<u8> {
    let mut p = Vec::new();
    put16(&mut p, format);
    put32(&mut p, generation);
    put64(&mut p, 0);
    put32(&mut p, 65536);
    p.push(3);
    p.extend_from_slice(b"abc");
    let mut b = Vec::new();
    put_record(&mut b, k::HELLO, 0, 1, 0, &p);
    b
}

fn declare(text: &str) -> Vec<u8> {
    let mut b = Vec::new();
    put_record(&mut b, k::DECLARE, 0, 1, 0, text.as_bytes());
    b
}

fn step(t: u64, positive: bool) -> Vec<u8> {
    let mut b = Vec::new();
    put_record(&mut b, k::STEP, 0, 1, t, &[u8::from(positive)]);
    b
}

fn state(position: i64, up: u64, down: u64, format: u16) -> Vec<u8> {
    let full = FullState { axes: vec![AxisTotals { axis: 0, position, up, down }], ..FullState::default() };
    let body = encode_state(&full, format);
    let mut p = Vec::new();
    put16(&mut p, body.len() as u16);
    p.extend_from_slice(&body);
    let mut b = Vec::new();
    put_record(&mut b, k::STATE, 0, 1, 0, &p);
    b
}

fn run(decoder: &mut Decoder, packets: &[Vec<u8>]) -> DecodeOutput {
    let mut out = DecodeOutput::default();
    for p in packets {
        decoder.decode_packet(p, &mut out);
    }
    out
}

fn codes(out: &DecodeOutput) -> Vec<&str> {
    out.warnings.iter().map(|w| w.code.as_str()).collect()
}

#[test]
fn stream_with_matching_keyframe_verifies_and_has_no_warnings() {
    let mut d = Decoder::new(0, 7);
    let out = run(
        &mut d,
        &[hello(7, 2), declare(DECL), step(10, true), step(20, true), step(30, false), state(1, 2, 1, 2)],
    );
    assert!(out.warnings.is_empty(), "{:?}", codes(&out));
    assert_eq!(d.counters.keyframes_verified, 1);
    assert_eq!(out.events.iter().filter(|e| matches!(e.kind, K::Step { .. })).count(), 3);
    assert!(matches!(out.events[0].kind, K::Hello { format: 2, generation: 7, ring_capacity: 65536, .. }));
}

#[test]
fn divergence_without_loss_warns_and_with_loss_does_not() {
    let mut d = Decoder::new(0, 1);
    let out = run(&mut d, &[hello(1, 2), declare(DECL), step(10, true), state(5, 5, 0, 2)]);
    assert_eq!(codes(&out), ["stream.state_divergence"]);
    // the firmware's counts were adopted: a matching keyframe now verifies
    let out = run(&mut d, &[step(20, true), state(6, 6, 0, 2)]);
    assert!(out.warnings.is_empty());

    let mut d = Decoder::new(0, 1);
    let mut dropped = Vec::new();
    put_record(&mut dropped, k::DROPPED, 0, 1, 15, &3u32.to_le_bytes());
    let out = run(&mut d, &[hello(1, 2), declare(DECL), step(10, true), dropped, state(5, 5, 0, 2)]);
    assert_eq!(codes(&out), ["ingest.dropped"]);
    assert!(out.hello_due, "format 2 asks for a Hello after a Dropped");
    assert_eq!(d.counters.keyframes_uncertain, 1);
}

#[test]
fn wrong_generation_stops_the_decoder() {
    let mut d = Decoder::new(0, 7);
    let out = run(&mut d, &[hello(8, 2), declare(DECL), step(10, true)]);
    assert_eq!(codes(&out), ["ingest.generation_mismatch"]);
    assert!(d.is_stopped());
    assert!(out.events.is_empty());
}

#[test]
fn format_1_needs_the_restart_marker() {
    let mut d = Decoder::new(0, 1);
    let out = run(&mut d, &[declare("A x alpha PA0 PA1 0 80\n")]);
    assert_eq!(codes(&out), ["ingest.no_restart_marker"]);
}

#[test]
fn time_is_clamped_to_the_cursor_and_untimed_kinds_do_not_advance_it() {
    let mut d = Decoder::new(0, 1);
    let out = run(&mut d, &[declare(DECL), step(1000, true), step(990, true), state(2, 2, 0, 1)]);
    let times: Vec<u64> = out.events.iter().map(|e| e.time.0).collect();
    assert_eq!(&times[times.len() - 3..], [1000, 1000, 1000]);
    assert_eq!((d.counters.time_clamped, d.counters.max_clamp_us), (1, 10));
    assert!(out.warnings.is_empty(), "a 10 us clamp is below the warning threshold");
    let out = run(&mut d, &[step(1200, true), step(1000, true)]);
    assert_eq!(codes(&out), ["ingest.time_clamped"]);
}

#[test]
fn bad_sizes_unknown_kinds_and_undeclared_indexes_are_counted_once() {
    let mut d = Decoder::new(0, 1);
    let mut b = Vec::new();
    put_record(&mut b, k::STEP, 0, 1, 5, &[1, 1]);
    put_record(&mut b, 99, 0, 1, 5, &[]);
    put_record(&mut b, 99, 0, 1, 6, &[]);
    put_record(&mut b, k::PIN, 9, 1, 7, &[1]);
    put_record(&mut b, k::PIN, 9, 1, 8, &[0]);
    put_record(&mut b, k::STEP, 0, 0, 9, &[1]);
    let out = run(&mut d, &[declare("R\n"), b]);
    assert_eq!(codes(&out), ["ingest.bad_record", "ingest.unexpected_kind", "ingest.undeclared_index"]);
    assert_eq!(d.counters.records_bad, 2, "one wrong size, one record without the bench route bit");
}

#[test]
fn pace_watermark_duty_and_tool_decode() {
    let mut d = Decoder::new(0, 1);
    let mut pace = Vec::new();
    put64(&mut pace, 5000);
    pace.push(1);
    pace.extend_from_slice(&40u32.to_le_bytes());
    let mut b = Vec::new();
    put_record(&mut b, k::PACE, 0, 1, 4000, &pace);
    put_record(&mut b, k::DUTY, 4, 1, 4100, &[0xff, 0xff, 1, 0, 0, 0]);
    put_record(&mut b, k::TOOL, 0, 1, 4200, &(-3i16).to_le_bytes());
    let out = run(&mut d, &[hello(1, 2), declare(DECL), b]);
    assert!(out.warnings.is_empty(), "{:?}", codes(&out));
    assert_eq!(d.watermark().map(|t| t.0), Some(5000));
    assert!(out
        .events
        .iter()
        .any(|e| matches!(e.kind, K::Duty { duty, frequency_hz: 1, .. } if (duty - 1.0).abs() < 1e-6)));
    assert!(out.events.iter().any(|e| matches!(e.kind, K::ToolSelected { tool: -3 })));
    assert!(out.events.iter().any(|e| matches!(&e.kind, K::PaceReport { ring: Some(r), held: true, .. } if r.occupancy == 40 && r.capacity == 65536)));
}

#[test]
fn rejected_packets_count_as_loss() {
    let mut d = Decoder::new(0, 1);
    let out = run(&mut d, &[declare(DECL), step(10, true), vec![1, 2, 3], state(9, 9, 0, 1)]);
    assert_eq!(codes(&out), ["ingest.malformed_packet"]);
    assert_eq!((d.counters.packets_rejected, d.counters.keyframes_uncertain), (1, 1));
}

#[test]
fn restore_from_a_checkpoint_continues_like_an_uninterrupted_decode() {
    let head = [hello(3, 2), declare(DECL), step(10, true), state(1, 1, 0, 2)];
    let tail = [step(20, true), step(30, true), state(3, 3, 0, 2)];
    let mut whole = Decoder::new(0, 3);
    let _ = run(&mut whole, &head);
    let expected = run(&mut whole, &tail);

    let mut first = Decoder::new(0, 3);
    let _ = run(&mut first, &head);
    let mut second = Decoder::restore(&first.checkpoint());
    let got = run(&mut second, &tail);
    assert_eq!(got.events, expected.events);
    assert!(got.warnings.is_empty());
}
