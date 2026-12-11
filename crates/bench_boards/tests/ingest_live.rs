//! Plan 02 step 2.13 items 2 and 3: a real firmware run, recorded through the record channel and decoded with the
//! ingest `Decoder`: every keyframe must verify exactly and the step totals must match the program.
//! Ignored by default (needs the real firmware, like capture.rs); run with `--ignored`.
#![allow(unsafe_code)]
use bench_boards::harness::{port_owner, FleetRunner};
use bench_config::first_boot::{first_boot, Template};
use bench_ingest::{BenchEventKind as K, DecodeOutput, Decoder};
use bench_wire::{record_kind, Record};
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

fn firmware() -> String {
    std::env::var("BENCH_FIRMWARE").unwrap_or_else(|_| {
        format!("{}/../../out/firmware/smoothie-bench-firmware", env!("CARGO_MANIFEST_DIR"))
    })
}

fn free_base() -> u16 {
    let mut seed = u64::from(std::process::id()) ^ 0x2545_f491;
    loop {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let base = 20_000 + ((seed >> 33) % 30_000) as u16;
        if (0..2).all(|i| port_owner(base + i).is_none()) {
            return base;
        }
    }
}

fn encode(record: &Record) -> Vec<u8> {
    let mut out = Vec::new();
    bench_wire::put_record(
        &mut out,
        record.kind,
        record.index,
        record.route,
        record.time_us,
        &record.payload,
    );
    out
}

#[test]
#[ignore = "needs the real firmware"]
fn a_real_firmware_square_decodes_with_exact_keyframes_and_the_programmed_step_totals() {
    let root = std::env::temp_dir().join(format!("sb-ingest-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sd = root.join("board0").join("sd");
    std::fs::create_dir_all(&sd).unwrap();
    for dir in [&root, &root.join("board0"), &sd] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    first_boot(&sd, Template::Cnc).unwrap();
    let config = std::fs::read_to_string(sd.join("config.ini")).unwrap();
    let config = config
        .replace("limit_enable = true", "limit_enable = false")
        .replace("steps_per_mm = 800", "steps_per_mm = 80");
    std::fs::write(sd.join("config.ini"), config).unwrap();
    std::fs::create_dir_all(sd.join("www")).unwrap();
    let mut fleet =
        FleetRunner::start(&firmware(), root.to_str().unwrap(), 1, free_base(), 3, Duration::from_mins(10))
            .unwrap_or_else(|e| panic!("start: {e}"));
    let boot = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(500)) {
        assert!(Instant::now() < boot, "board never answered HTTP; {}", fleet.describe());
        fleet.follow(200_000, 20);
    }
    fleet.channels[0].keep = true;
    for _ in 0..50 {
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 100);
        if fleet.channels[0]
            .log
            .iter()
            .any(|r| r.kind == record_kind::DECLARE && String::from_utf8_lossy(&r.payload).contains("\nA "))
        {
            break;
        }
    }
    let answers =
        fleet.ws_commands(0, &["G21", "G90", "G1 X5 F600", "G1 Y5 F600", "G1 X0 F600", "G1 Y0 F600", "M400"]);
    let started = fleet.channels[0].seen.max_time_us;
    let (mut last_steps, mut last_change) = (0u32, started);
    let end = Instant::now() + Duration::from_mins(3);
    while Instant::now() < end {
        fleet.follow(200_000, 20);
        let now = fleet.channels[0].seen.max_time_us;
        let steps = fleet.channels[0].seen.kinds[usize::from(record_kind::STEP)];
        if steps != last_steps {
            last_steps = steps;
            last_change = now;
        }
        if now.saturating_sub(started) > 60_000_000 || (last_steps > 0 && now - last_change > 6_000_000) {
            break;
        }
    }
    let log = std::mem::take(&mut fleet.channels[0].log);
    assert!(fleet.stop(), "clean stop; console said {answers:?}");
    drop(fleet);
    let _ = std::fs::remove_dir_all(&root);

    let generation = log
        .iter()
        .find(|r| r.kind == record_kind::HELLO && r.payload.len() >= 6)
        .map_or(1, |r| u32::from_le_bytes([r.payload[2], r.payload[3], r.payload[4], r.payload[5]]));
    let mut decoder = Decoder::new(0, generation);
    let mut out = DecodeOutput::default();
    for r in &log {
        decoder.decode_packet(&encode(r), &mut out);
    }
    let (mut up, mut down) = ([0u64; 2], [0u64; 2]);
    for e in &out.events {
        if let K::Step { actuator, positive } = e.kind {
            if let Some(slot) = usize::from(actuator.0).checked_sub(0).filter(|s| *s < 2) {
                if positive {
                    up[slot] += 1;
                } else {
                    down[slot] += 1;
                }
            }
        }
    }
    let c = &decoder.counters;
    assert_eq!(
        c.keyframes_diverged, 0,
        "a real keyframe diverged from the decoded totals: {c:?}; warnings {:?}",
        out.warnings
    );
    assert!(c.keyframes_verified >= 1, "no keyframe verified: {c:?}");
    assert_eq!(
        (up, down),
        ([400, 400], [400, 400]),
        "X and Y each go 5 mm out and back at 80 steps per mm; console {answers:?}"
    );
    assert_eq!(c.packets_rejected, 0);
}

#[test]
#[ignore = "needs the real firmware"]
fn firmware_applies_every_edge_in_a_single_packet() {
    use bench_wire::request::{input_override, observed_input_pace_grant, InputLevel};

    let root = std::env::temp_dir().join(format!("sb-pulse-live-{}", std::process::id()));
    let sd = root.join("board0").join("sd");
    std::fs::create_dir_all(sd.join("www")).unwrap();
    for dir in [&root, &root.join("board0"), &sd] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    first_boot(&sd, Template::Cnc).unwrap();
    let mut fleet =
        FleetRunner::start(&firmware(), root.to_str().unwrap(), 1, free_base(), 0, Duration::from_mins(10))
            .unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(500)) {
        assert!(Instant::now() < deadline, "board never answered HTTP; {}", fleet.describe());
        fleet.follow(200_000, 20);
    }
    let current = fleet.channels[0].seen.max_time_us;
    let ceiling = fleet.granted_us().max(current) + 100_000;
    let requested = current.saturating_sub(20);
    let pin = 26; // PB10, the stock probe in the CNC template.
    let mut controls = Vec::new();
    observed_input_pace_grant(&mut controls, ceiling);
    input_override(&mut controls, pin, InputLevel::High, requested);
    input_override(&mut controls, pin, InputLevel::Low, requested + 1);
    input_override(&mut controls, pin, InputLevel::High, requested + 1);
    let channel = &mut fleet.channels[0];
    // SAFETY: the channel owns a live record socket and the buffer is valid for its length.
    let sent =
        unsafe { libc::send(channel.raw_fd(), controls.as_ptr().cast(), controls.len(), libc::MSG_NOSIGNAL) };
    assert_eq!(sent as usize, controls.len());

    let mut applications = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while applications.len() < 3 && Instant::now() < deadline {
        for record in channel.poll(50) {
            if record.kind == record_kind::INPUT
                && record.index == pin
                && record.payload.len() == 26
                && record.payload[1] == 0
            {
                let body = &record.payload;
                applications.push((
                    body[0],
                    bench_wire::bytes::get64(&body[2..]),
                    bench_wire::bytes::get64(&body[10..]),
                    bench_wire::bytes::get64(&body[18..]),
                ));
            }
        }
    }
    assert!(fleet.stop(), "clean firmware stop");
    drop(fleet);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        applications.iter().map(|&(level, _, due, _)| (level, due)).collect::<Vec<_>>(),
        [(1, requested), (0, requested + 1), (1, requested + 1)]
    );
    for pair in applications.windows(2) {
        assert_eq!(pair[0].1 + 1, pair[1].1);
        assert!(pair[0].3 < pair[1].3, "paced advance separates consecutive applications: {applications:?}");
    }
    println!("three short-pulse commands applied in order {applications:?}");
}
