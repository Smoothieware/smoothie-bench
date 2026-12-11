//! Throughput gate (plan 02 step 2.14): 5 million Step records, 6 actuators, decoded as fast as possible.
//! Run with `cargo test --release -p bench_ingest --test throughput -- --nocapture`.
#![allow(unsafe_code)]
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec::{entry, Meta, Writer};
use bench_ingest::{DecodeOutput, Decoder};
use bench_wire::bytes::{put16, put32, put64};
use bench_wire::{put_record, record_kind as k};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
// SAFETY: forwards to the system allocator, only counting.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(l) }
    }
    // The default would allocate, copy and free: growing a large vector would then measure the test's allocator.
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(p, l, size) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const STEPS: u64 = 5_000_000;
const GATE_EVENTS_PER_SECOND: f64 = 2_000_000.0;

fn cpu_seconds() -> f64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: time points to a valid timespec for the syscall to fill.
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) }, 0);
    time.tv_sec as f64 + time.tv_nsec as f64 / 1_000_000_000.0
}

fn peak_resident_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn packets() -> Vec<Vec<u8>> {
    let mut hello = Vec::new();
    put16(&mut hello, 2);
    put32(&mut hello, 1);
    put64(&mut hello, 0);
    put32(&mut hello, 65536);
    hello.push(0);
    let mut first = Vec::new();
    put_record(&mut first, k::HELLO, 0, 1, 0, &hello);
    put_record(
        &mut first,
        k::DECLARE,
        0,
        1,
        0,
        b"R\nA x alpha PA0 PA1 0 80\nA y beta PA2 PA3 0 80\nA z gamma PA4 PA5 0 80\nA a delta PA6 PA7 0 80\nA b epsilon PB0 PB1 0 80\nA c zeta PB2 PB3 0 80\n",
    );
    let mut out = vec![first];
    let mut current = Vec::new();
    for i in 0..STEPS {
        put_record(&mut current, k::STEP, (i % 6) as u8, 1, 1000 + i * 2, &[u8::from(i % 3 != 0)]);
        if current.len() > 4000 {
            out.push(std::mem::take(&mut current));
        }
    }
    out.push(current);
    out
}

/// The timed tests of this file run one at a time: side by side they measure each other's load.
static TIMING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn decoder_sustains_two_million_events_per_second_with_no_allocation_per_step() {
    let _alone = TIMING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let packets = packets();
    let mut decoder = Decoder::new(0, 1);
    let mut out = DecodeOutput::default();
    // warm up the buffers, then measure with a drained output that keeps its capacity
    decoder.decode_packet(&packets[0], &mut out);
    out.events.clear();
    let (mut events, mut allocs_total) = (0u64, 0u64);
    let cpu_started = cpu_seconds();
    let started = Instant::now();
    for p in &packets[1..] {
        let before = ALLOCS.load(Ordering::Relaxed);
        decoder.decode_packet(p, &mut out);
        allocs_total += ALLOCS.load(Ordering::Relaxed) - before;
        events += out.events.len() as u64;
        out.events.clear();
    }
    let seconds = started.elapsed().as_secs_f64();
    let rate = events as f64 / seconds;
    let cpu = cpu_seconds() - cpu_started;
    println!("decoder: {events} events in {seconds:.3} s = {rate:.0} events/s, {allocs_total} allocations ({:.4} per step)", allocs_total as f64 / STEPS as f64);
    println!("decoder: {cpu:.3} s thread CPU, {} KiB process peak RSS", peak_resident_kib());
    assert_eq!(events, STEPS);
    assert!(rate >= GATE_EVENTS_PER_SECOND, "{rate:.0} events/s below the gate of {GATE_EVENTS_PER_SECOND}");
    assert!(allocs_total as f64 / STEPS as f64 <= 0.05, "allocations per step: {allocs_total}");
}

#[test]
fn replay_of_a_recording_sustains_the_gate() {
    let _alone = TIMING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let meta = Meta {
        created: String::new(),
        bench_version: "t".into(),
        machine_id: "m".into(),
        note: String::new(),
        ..Default::default()
    };
    let mut w = Writer::new(Vec::new(), &meta).unwrap();
    w.append(entry::GENERATION_START, 0, 1, 0, None, b"{}").unwrap();
    for p in packets() {
        w.append(entry::FROM_FIRMWARE, 0, 1, 0, bench_ingest::sbrec::packet_time(&p), &p).unwrap();
    }
    let recording = bench_ingest::sbrec::parse(&w.finish().unwrap()).unwrap();
    let cpu_started = cpu_seconds();
    let started = Instant::now();
    let result = replay(&recording, ReplayMode::AsFastAsPossible);
    let seconds = started.elapsed().as_secs_f64();
    let cpu = cpu_seconds() - cpu_started;
    let steps =
        result.events.iter().filter(|e| matches!(e.kind, bench_ingest::BenchEventKind::Step { .. })).count()
            as u64;
    let rate = steps as f64 / seconds;
    println!("replay: {steps} steps in {seconds:.3} s = {rate:.0} events/s");
    println!("replay: {cpu:.3} s thread CPU, {} KiB process peak RSS", peak_resident_kib());
    assert_eq!(steps, STEPS);
    assert!(rate >= GATE_EVENTS_PER_SECOND, "{rate:.0} events/s");
}
