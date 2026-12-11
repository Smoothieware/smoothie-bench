//! Plan 03 step 3.14 item 3, the M2 performance gate: one million step events go through the real ingest
//! pipeline (record socket, decode thread) and the simulation loop (the `control::serve` cadence: up to 64 items
//! per pump, a 5 ms control wait, snapshots when due) while a feeder writes them at a sustained, wall-clock
//! limited 100 000 events per second. The simulation thread must use under 50 % of one core, measured with its
//! own CPU clock (`CLOCK_THREAD_CPUTIME_ID`), so host load does not count. Prints the measured share, the achieved
//! rate and the process memory (the plan's memory baseline). Ignored by default: a release-build gate, run with
//! `cargo test --release -p bench_simulator --test perf_gate -- --ignored --nocapture`.
#![allow(unsafe_code)]
use bench_config::{machine_template, SimulatorSetup};
use bench_ingest::pipeline::{Pipeline, PipelineConfig};
use bench_simulator::run::{pump, Simulation};
use bench_simulator::sink::PipelineSink;
use bench_types::NullLogger;
use bench_wire::bytes::{put16, put32, put64};
use bench_wire::{put_record, record_kind as k};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const EVENTS: u64 = 1_000_000;
const RATE: u64 = 100_000;
const TICK_MS: u64 = 10;
/// Steps per leg of each axis: 40 000 steps at 400 steps/mm is 100 mm, inside the mill's 300 mm travel.
const LEG: u64 = 40_000;

fn thread_cpu_ns() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: one valid timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut t) };
    u64::try_from(t.tv_sec).unwrap_or(0) * 1_000_000_000 + u64::try_from(t.tv_nsec).unwrap_or(0)
}

fn send(fd: RawFd, packet: &[u8]) -> bool {
    // SAFETY: valid buffer for the call.
    unsafe { libc::send(fd, packet.as_ptr().cast(), packet.len(), 0) > 0 }
}

/// Discards whatever the bench wrote back (grants, overrides) so the return direction never fills.
fn drain(fd: RawFd) {
    let mut buffer = vec![0u8; 65536];
    // SAFETY: valid buffer; nonblocking receive.
    while unsafe { libc::recv(fd, buffer.as_mut_ptr().cast(), buffer.len(), libc::MSG_DONTWAIT) } > 0 {}
}

fn boot_packet() -> Vec<u8> {
    let mut hello = Vec::new();
    put16(&mut hello, 2);
    put32(&mut hello, 1);
    put64(&mut hello, 0);
    put32(&mut hello, 65536);
    hello.push(0);
    let mut packet = Vec::new();
    put_record(&mut packet, k::HELLO, 0, 1, 0, &hello);
    put_record(
        &mut packet,
        k::DECLARE,
        0,
        1,
        0,
        b"R\nA x alpha PA0 PA1 0 400\nA y beta PB0 PB1 0 400\nA z gamma PC0 PC1 0 400\n",
    );
    packet
}

/// Event `i`: X and Y alternate; each goes out `LEG` steps and back, 10 µs of simulated time apart.
fn step_record(out: &mut Vec<u8>, i: u64) {
    let axis = u8::from(i % 2 == 1);
    let positive = (i / 2 / LEG).is_multiple_of(2);
    put_record(out, k::STEP, axis, 1, 1_000 + i * 10, &[u8::from(positive)]);
}

fn memory_kib() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap_or(0)
    };
    (field("VmRSS:"), field("VmHWM:"))
}

#[test]
#[ignore = "release-build performance gate"]
#[allow(clippy::cast_precision_loss)]
fn simulation_thread_uses_under_half_a_core_at_100k_events_per_second() {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array for two descriptors.
    assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
    let (bench_end, feeder_end) = (fds[0], fds[1]);
    let def = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    let json =
        SimulatorSetup { machine_revision: None, definition: def, boards: Vec::new() }.to_json().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let sim_thread = std::thread::spawn(move || {
        let (pipeline, rx) = Pipeline::start(&PipelineConfig::default()).unwrap();
        let mut sim = Simulation::new("perf", 1, Arc::new(NullLogger));
        sim.configure("mill_3axis_300", 1, &json);
        let slot = sim.attach("board0", 1).expect("slot");
        pipeline.attach(slot, 1, bench_end, None);
        let started = Instant::now();
        let cpu0 = thread_cpu_ns();
        let mut snapshots = 0u64;
        let mut events = 0;
        while !flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
            let wall = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            pump(&mut sim, &mut || rx.try_recv().ok(), &mut PipelineSink(&pipeline), wall);
            let now = Instant::now();
            if sim.snapshot_due(now) {
                let snapshot = sim.snapshot(now);
                events = snapshot.counters.events;
                snapshots += 1;
            }
            if events >= EVENTS {
                break;
            }
        }
        let cpu = thread_cpu_ns() - cpu0;
        let wall = started.elapsed();
        let snapshot = sim.snapshot(Instant::now());
        let state = sim.machine_state().map(|m| m.axis_positions.clone());
        pipeline.stop();
        (
            cpu,
            wall,
            snapshot.counters,
            snapshots,
            state,
            snapshot.warnings.iter().map(|w| w.code.clone()).collect::<Vec<_>>(),
        )
    });
    // Feeder: the boot records, then 1000 step events every 10 ms of wall time.
    assert!(send(feeder_end, &boot_packet()));
    let per_tick = RATE * TICK_MS / 1000;
    let feed_start = Instant::now();
    let mut sent = 0;
    let mut packet = Vec::new();
    while sent < EVENTS {
        let due = feed_start + Duration::from_millis(sent / per_tick * TICK_MS);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        for i in sent..(sent + per_tick).min(EVENTS) {
            step_record(&mut packet, i);
            if packet.len() > 3900 {
                assert!(send(feeder_end, &packet), "send failed at event {i}");
                packet.clear();
            }
        }
        if !packet.is_empty() {
            assert!(send(feeder_end, &packet));
            packet.clear();
        }
        sent = (sent + per_tick).min(EVENTS);
        drain(feeder_end);
    }
    let feed_wall = feed_start.elapsed();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !sim_thread.is_finished() && Instant::now() < deadline {
        drain(feeder_end);
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, Ordering::SeqCst);
    let (cpu_ns, sim_wall, counters, snapshots, positions, warnings) = sim_thread.join().unwrap();
    // SAFETY: the feeder's own end, closed once.
    unsafe { libc::close(feeder_end) };
    let rate = EVENTS as f64 / feed_wall.as_secs_f64();
    let share = cpu_ns as f64 / 1e9 / sim_wall.as_secs_f64();
    let (rss, hwm) = memory_kib();
    println!(
        "PERF events={} fed_rate_per_s={rate:.0} feed_wall_s={:.3} sim_wall_s={:.3} sim_thread_cpu_s={:.3} cpu_share={share:.4} snapshots={snapshots} counters={counters:?} positions={positions:?} warnings={warnings:?}",
        counters.events,
        feed_wall.as_secs_f64(),
        sim_wall.as_secs_f64(),
        cpu_ns as f64 / 1e9,
    );
    println!("MEMORY perf_process_rss_kib={rss} perf_process_hwm_kib={hwm}");
    assert!(counters.events >= EVENTS, "every step event reached the simulation: {counters:?}");
    assert!(
        rate >= 95_000.0,
        "the feeder sustained 100 000 events/s (got {rate:.0}); the gate is not met at a lower rate"
    );
    assert!(share < 0.5, "simulation thread used {:.1} % of one core", share * 100.0);
}
