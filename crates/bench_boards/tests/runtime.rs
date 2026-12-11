//! Runtime checks of the record channel with the real firmware (plan 14 task 2): the simulator process's
//! `--record-fd` mode, and the firmware's socket-side clamp when the bench does not read. Ignored by default.
#![allow(unsafe_code)]
use bench_boards::harness::{port_owner, FleetRunner};
use bench_wire::body::{HelloBody, PaceReport};
use bench_wire::record_kind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn firmware() -> String {
    std::env::var("BENCH_FIRMWARE").unwrap_or_else(|_| {
        format!("{}/../../out/firmware/smoothie-bench-firmware", env!("CARGO_MANIFEST_DIR"))
    })
}

fn start(name: &str) -> (FleetRunner, PathBuf) {
    start_with_config(name, |config| config.replace("limit_enable = true", "limit_enable = false"))
}

fn start_with_config(name: &str, configure: impl FnOnce(String) -> String) -> (FleetRunner, PathBuf) {
    let root = std::env::temp_dir().join(format!("sb-runtime-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sd = root.join("board0").join("sd");
    std::fs::create_dir_all(&sd).unwrap();
    for dir in [&root, &root.join("board0"), &sd] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    bench_config::first_boot::first_boot(&sd, bench_config::first_boot::Template::Minimal).unwrap();
    let config = std::fs::read_to_string(sd.join("config.ini")).unwrap();
    std::fs::write(sd.join("config.ini"), configure(config)).unwrap();
    let mut base = 20_000 + (std::process::id() % 20_000) as u16 * 2;
    while port_owner(base).is_some() || port_owner(base + 1).is_some() {
        base += 2;
    }
    let mut fleet =
        FleetRunner::start(&firmware(), root.to_str().unwrap(), 1, base, 3, Duration::from_mins(10))
            .unwrap_or_else(|e| panic!("start failed: {e}"));
    assert!(fleet.wait_http_all(Duration::from_mins(1)), "board did not answer:\n{}", fleet.describe());
    (fleet, root)
}

fn four_axis_config(_: String) -> String {
    include_str!("../../bench_config/templates/mill_5axis_trunnion/config.ini")
        .lines()
        .filter(|line| !line.starts_with("epsilon.") && !line.starts_with("zeta."))
        .map(|line| match line.split_once(" = ").map(|(name, _)| name) {
            Some("delta.steps_per_mm") => "delta.steps_per_mm = 400",
            Some("gamma.max_rate") => "gamma.max_rate = 6000",
            Some("delta.max_rate") => "delta.max_rate = 6000",
            _ => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "needs the real firmware"]
fn firmware_reannounces_declarations_and_current_keyframe() {
    let (mut fleet, root) = start("reannounce");
    let snapshot = |fleet: &mut FleetRunner| {
        let stream = &mut fleet.channels[0];
        stream.poll(0);
        stream.request_hello();
        let mut hello = None;
        let mut declarations = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            for record in stream.poll(50) {
                match record.kind {
                    record_kind::HELLO => {
                        hello = Some(HelloBody::parse(&record.payload).expect("valid HELLO"));
                        declarations.clear();
                    }
                    record_kind::DECLARE if hello.is_some() => declarations.extend(record.payload),
                    record_kind::STATE => {
                        if let Some(announcement) = hello {
                            let state = bench_wire::state::decode_state(&record.payload[2..], 2)
                                .expect("valid format-2 state keyframe");
                            return (announcement, declarations, record.time_us, state);
                        }
                    }
                    _ => {}
                }
            }
        }
        panic!("firmware did not answer HELLO with declarations and a keyframe");
    };
    let (first_hello, first_declarations, first_time, first_state) = snapshot(&mut fleet);
    assert!(first_declarations.starts_with(b"R\n"));
    assert!(first_declarations.windows(3).any(|part| part == b"\nA "));
    let deadline = Instant::now() + Duration::from_secs(5);
    while fleet.channels[0].seen.max_time_us <= first_time {
        assert!(Instant::now() < deadline, "firmware time did not advance between HELLO requests");
        fleet.follow(100_000, 50);
    }
    let (second_hello, second_declarations, second_time, second_state) = snapshot(&mut fleet);
    let clean = fleet.stop();
    let _ = std::fs::remove_dir_all(root);
    assert!(clean);
    assert_eq!(first_hello, second_hello);
    assert_eq!(first_declarations, second_declarations);
    assert!(second_time > first_time);
    assert_eq!(first_state.axes, second_state.axes);
}

#[test]
#[ignore = "needs the real firmware"]
fn four_axis_backpressure_preserves_every_step() {
    for (name, lead, stalled) in [
        ("four-axis-narrow", 1_000, false),
        ("four-axis-wide", 1_000_000, false),
        ("four-axis-stalled", 1_000_000, true),
    ] {
        let (mut fleet, root) = start_with_config(name, four_axis_config);
        fleet.channels[0].keep = true;
        let reply =
            fleet.ws_commands(0, &["G90\n", "G1 X100 Y100 Z100 A100 F10392\n", "G1 X0 Y0 Z0 A0 F10392\n"]);
        assert!(!reply.to_lowercase().contains("error"), "{name}: {reply}");
        let previous_grant = fleet.granted_us();
        let stream = &mut fleet.channels[0];
        // Sending console commands also pumps the record channel. Include the
        // first steps the harness collected while the moves were being queued.
        let mut counts = [0; 4];
        let mut dropped = false;
        let mut held = false;
        let mut peak_ring = 0;
        let mut ring_bands = [false; 4];
        let ring_capacity = stream.seen.hello.as_ref().expect("firmware HELLO").ring_capacity;
        assert!(ring_capacity > 0);
        let mut queued_records = std::mem::take(&mut stream.log);
        stream.keep = false;
        let mut grant = previous_grant.max(stream.seen.max_time_us);
        let wide_ceiling = (name == "four-axis-wide").then_some(grant + lead);
        let mut wide_hold = None;
        if let Some(ceiling) = wide_ceiling {
            grant = ceiling;
            stream.grant(grant);
        }
        let mut socket_pressure = None;
        if stalled {
            grant += 2_000_000;
            stream.grant(grant);
            std::thread::sleep(Duration::from_secs(2));
            socket_pressure = Some(fleet.record_send_queue(0));
        }
        let stream = &mut fleet.channels[0];
        let mut firmware_axes = None;
        let started = Instant::now();
        let mut completed_at = None;
        while started.elapsed() < Duration::from_mins(4) {
            let next_grant = stream.seen.max_time_us + lead;
            if (wide_ceiling.is_none() || wide_hold.is_some()) && next_grant > grant {
                grant = next_grant;
                stream.grant(grant);
            }
            for record in std::mem::take(&mut queued_records).into_iter().chain(stream.poll(1)) {
                match record.kind {
                    record_kind::STEP => counts[usize::from(record.index)] += 1,
                    record_kind::DROPPED => dropped = true,
                    record_kind::PACE => {
                        let pace = PaceReport::parse(&record.payload).expect("decode firmware pacing report");
                        held |= pace.held;
                        if pace.held && wide_ceiling == Some(pace.limit_us) && wide_hold.is_none() {
                            wide_hold = Some(counts);
                        }
                        peak_ring = peak_ring.max(pace.ring_occupancy);
                        let band = (u64::from(pace.ring_occupancy) * 4 / u64::from(ring_capacity)).min(3);
                        ring_bands[band as usize] = true;
                    }
                    record_kind::STATE => {
                        firmware_axes = record
                            .payload
                            .get(2..)
                            .and_then(|body| bench_wire::state::decode_state(body, 2))
                            .map(|state| state.axes);
                    }
                    _ => {}
                }
            }
            if counts.iter().all(|&count| count >= 80_000)
                && completed_at.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(3)
            {
                break;
            }
        }
        let sim_time_us = stream.seen.max_time_us;
        let clean = fleet.stop();
        let _ = std::fs::remove_dir_all(root);
        println!("{name}: steps={counts:?} held={held} ring_peak={peak_ring} dropped={dropped}");
        println!("{name}: ring_bands={ring_bands:?}");
        println!("{name}: sim_time_us={sim_time_us} grant_us={grant} firmware_axes={firmware_axes:?}");
        assert!(clean, "{name}: firmware shutdown");
        if let Some(ceiling) = wide_ceiling {
            let held_steps = wide_hold.expect("firmware must report a hold at the fixed wide ceiling");
            println!("{name}: fixed_grant_held_us={ceiling} steps_at_hold={held_steps:?}");
            assert!(held_steps.iter().all(|&steps| (1..80_000).contains(&steps)));
        }
        if let Some(measurement) = socket_pressure {
            let (queued, capacity) = measurement.expect("measure firmware socket send queue");
            println!("{name}: socket_queued_bytes={queued} socket_send_buffer_bytes={capacity}");
            assert!(queued > capacity / 2, "{name}: reader stall did not exercise socket pressure");
        }
        assert!(!dropped, "{name}: lost records");
        assert_eq!(counts, [80_000; 4], "{name}: per-axis step totals");
    }
}

/// Child mode: re-executed by the test below with the record channel on descriptor 7; runs the simulator loop
/// (the library code of the `smoothie-bench-sim` binary) and prints its summary line.
#[test]
fn simulator_child() {
    if std::env::var_os("SB_SIM_CHILD").is_none() {
        return;
    }
    println!("{}", bench_simulator::run_with(7, Some(6000)).summary_line());
}

#[test]
#[ignore = "needs the real firmware"]
fn simulator_record_fd_greets_and_grants() {
    let (mut fleet, root) = start("sim");
    let fd = fleet.channels[0].raw_fd();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "simulator_child", "--nocapture", "--test-threads=1"])
        .env("SB_SIM_CHILD", "1")
        .stdout(Stdio::piped());
    // SAFETY: runs in the forked child before exec; dup2 onto 7 clears close-on-exec.
    unsafe {
        command.pre_exec(
            move || if libc::dup2(fd, 7) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) },
        );
    }
    let child = command.spawn().expect("cannot re-execute the test binary");
    // The simulator now owns the reading; the harness stops reading and stops granting.
    let output = child.wait_with_output().unwrap();
    assert!(fleet.stop(), "firmware did not stop cleanly");
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    let start = text.find("{\"type\":\"summary\"").unwrap_or_else(|| panic!("no summary: {text:?}"));
    let line = text[start..].lines().next().unwrap();
    let value: serde_json::Value =
        serde_json::from_str(line).unwrap_or_else(|e| panic!("bad summary {line:?}: {e}"));
    assert!(value["hello"].as_u64().unwrap() >= 1, "no HELLO answer: {line}");
    assert!(value["pace"].as_u64().unwrap() >= 3, "too few PACE reports: {line}");
    assert!(value["grants"].as_u64().unwrap() >= 3, "too few grants: {line}");
    assert_eq!(value["dropped"].as_u64().unwrap(), 0, "records were dropped: {line}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
#[ignore = "needs the real firmware"]
fn socket_clamp_loses_nothing_when_the_bench_does_not_read() {
    let (mut fleet, root) = start("clamp");
    fleet.channels[0].keep = false;
    let steps_per_mm = 100u64; // alpha and beta of the minimal template
    let distance_mm = 100u64;
    // Let the board reach a steady state, then flood: the bench reads nothing for 5 s of wall time.
    fleet.pump(1_000_000, 20);
    let reply = fleet
        .ws_commands(0, &["G90\n", "G0 X100 F6000\n", "G0 X0 F6000\n", "G0 Y100 F6000\n", "G0 Y0 F6000\n"]);
    assert!(!reply.to_lowercase().contains("error"), "G-code rejected: {reply}");
    let blocked = Instant::now();
    let mut granted = fleet.granted_us();
    while blocked.elapsed() < Duration::from_secs(5) {
        granted += 500_000;
        fleet.channels[0].grant(granted);
        std::thread::sleep(Duration::from_millis(100));
    }
    fleet.channels[0].keep = true;
    let mut steps_seen_after_keep = 0u64;
    let mut dropped = 0u64;
    let quiet_for = Instant::now();
    let mut idle = 0;
    while idle < 40 && quiet_for.elapsed() < Duration::from_mins(2) {
        granted += 500_000;
        fleet.channels[0].grant(granted);
        let records = fleet.channels[0].poll(50);
        idle = if records.is_empty() { idle + 1 } else { 0 };
        for r in &records {
            match r.kind {
                record_kind::STEP => steps_seen_after_keep += 1,
                record_kind::DROPPED => dropped += 1,
                _ => {}
            }
        }
        fleet.channels[0].log.clear();
    }
    println!(
        "CLAMP reply={reply:?} kinds={:?} pace={:?} granted={granted}",
        fleet.channels[0].seen.kinds, fleet.channels[0].seen.pace
    );
    let steps = u64::from(fleet.channels[0].seen.kinds[usize::from(record_kind::STEP)]);
    let _ = steps_seen_after_keep;
    assert_eq!(dropped, 0, "the clamp must make the firmware wait instead of dropping records");
    let expected = 4 * steps_per_mm * distance_mm;
    assert!(
        steps >= expected * 99 / 100 && steps <= expected * 101 / 100,
        "steps {steps}, expected about {expected}"
    );
    assert!(fleet.stop());
    let _ = std::fs::remove_dir_all(root);
}
