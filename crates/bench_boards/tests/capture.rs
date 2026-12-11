//! AB-17: real-firmware smoke fixtures captured through the record channel. Ignored by default.
//! Each test prints its fixture (`FIXTURE`/`SUMMARY` lines) with `--nocapture`.
#![allow(unsafe_code)]
use bench_boards::harness::{port_owner, FleetRunner};
use bench_config::first_boot::{first_boot, Template};
use bench_wire::body::HelloBody;
use bench_wire::request::InputLevel;
use bench_wire::state::decode_state;
use bench_wire::{put_record, record_kind, Record};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

fn firmware() -> String {
    std::env::var("BENCH_FIRMWARE").unwrap_or_else(|_| {
        format!("{}/../../out/firmware/smoothie-bench-firmware", env!("CARGO_MANIFEST_DIR"))
    })
}

fn free_base() -> u16 {
    let mut seed = u64::from(std::process::id()) ^ 0x517c_c1b7;
    loop {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let base = 20_000 + ((seed >> 33) % 30_000) as u16;
        if (0..2).all(|i| port_owner(base + i).is_none()) {
            return base;
        }
    }
}

struct Run {
    log: Vec<Record>,
    declared: String,
    answers: String,
}

/// Drives `pin` to `active` while the step position of `axis` is at or below `at_or_below` steps, else releases it.
struct Rule {
    pin: &'static str,
    axis: usize,
    at_or_below: i64,
    active: InputLevel,
}

struct Spec<'a> {
    name: &'a str,
    template: Template,
    edit: &'a dyn Fn(String) -> String,
    /// Extra files on the card, path relative to the card root.
    files: Vec<(&'a str, String)>,
    program: Vec<String>,
    max_sim_us: u64,
    rules: Vec<Rule>,
    /// Restart the board this long (simulated) after the program was sent.
    restart_after_us: Option<u64>,
}

fn spec<'a>(name: &'a str, template: Template, program: &[&str], max_sim_us: u64) -> Spec<'a> {
    Spec {
        name,
        template,
        edit: &|c: String| no_limits(&c),
        files: Vec::new(),
        program: program.iter().map(|l| (*l).to_owned()).collect(),
        max_sim_us,
        rules: Vec::new(),
        restart_after_us: None,
    }
}

fn pin_number(declared: &str, name: &str) -> u8 {
    declared
        .lines()
        .find_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 3 && f[0] == "N" && f[2] == name).then(|| f[1].parse::<u8>().unwrap())
        })
        .unwrap_or_else(|| panic!("pin {name} not declared in {declared:?}"))
}

/// Boots one board, sends the program over the console and records everything until the board has been quiet
/// for six simulated seconds after its first step, or `max_sim_us` passed.
fn capture(spec: &Spec) -> Run {
    let root = std::env::temp_dir().join(format!("sb-cap-{}-{}", spec.name, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sd = root.join("board0").join("sd");
    std::fs::create_dir_all(&sd).unwrap();
    for dir in [&root, &root.join("board0"), &sd] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    first_boot(&sd, spec.template).unwrap();
    let text = std::fs::read_to_string(sd.join("config.ini")).unwrap();
    std::fs::write(sd.join("config.ini"), (spec.edit)(text)).unwrap();
    std::fs::create_dir_all(sd.join("www")).unwrap();
    for (path, content) in &spec.files {
        std::fs::write(sd.join(path), content).unwrap();
    }
    let mut fleet =
        FleetRunner::start(&firmware(), root.to_str().unwrap(), 1, free_base(), 3, Duration::from_mins(10))
            .unwrap_or_else(|e| panic!("start: {e}"));
    let deadline = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(500)) {
        assert!(Instant::now() < deadline, "board never answered HTTP; {}", fleet.describe());
        fleet.follow(200_000, 20);
    }
    fleet.channels[0].keep = true;
    let mut declared = String::new();
    for _ in 0..50 {
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 100);
        declared = fleet.channels[0]
            .log
            .iter()
            .filter(|r| r.kind == record_kind::DECLARE)
            .map(|r| String::from_utf8_lossy(&r.payload).into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        if declared.contains("\nA ") {
            break;
        }
    }
    assert!(declared.contains("\nA "), "no axis declarations arrived: {declared:?}");
    // Park every rule pin at its idle level (the opposite of its active level) before any move.
    for rule in &spec.rules {
        let idle = if rule.active == InputLevel::Low { InputLevel::High } else { InputLevel::Low };
        fleet.channels[0].override_input(pin_number(&declared, rule.pin), idle, 0);
    }
    let lines: Vec<&str> = spec.program.iter().map(String::as_str).collect();
    let answers = fleet.ws_commands(0, &lines);
    let started = fleet.channels[0].seen.max_time_us;
    let mut last_step = started;
    let mut steps_seen = 0;
    let mut processed = 0;
    let mut position = [0i64; 8];
    let mut active = vec![false; spec.rules.len()];
    let mut restarted = false;
    let end = Instant::now() + Duration::from_mins(3);
    while Instant::now() < end {
        fleet.follow(200_000, 20);
        let now = fleet.channels[0].seen.max_time_us;
        for r in &fleet.channels[0].log[processed..] {
            if r.kind == record_kind::STEP {
                position[usize::from(r.index) & 7] += if r.payload.first() == Some(&1) { 1 } else { -1 };
            }
        }
        processed = fleet.channels[0].log.len();
        for (k, rule) in spec.rules.iter().enumerate() {
            let want = position[rule.axis] <= rule.at_or_below;
            if want != active[k] {
                active[k] = want;
                let level = if want {
                    rule.active
                } else if rule.active == InputLevel::Low {
                    InputLevel::High
                } else {
                    InputLevel::Low
                };
                fleet.channels[0].override_input(pin_number(&declared, rule.pin), level, now);
            }
        }
        let steps = fleet.channels[0].seen.kinds[usize::from(record_kind::STEP)];
        if steps != steps_seen {
            steps_seen = steps;
            last_step = now;
        }
        if let Some(after) = spec.restart_after_us {
            if !restarted && now.saturating_sub(started) > after {
                fleet.restart(0).unwrap_or_else(|e| panic!("restart: {e}"));
                restarted = true;
                last_step = 0;
                steps_seen = 0;
                processed = fleet.channels[0].log.len();
                position = [0; 8];
                let _ = fleet.ws_commands(0, &[]);
                continue;
            }
            if !restarted {
                continue;
            }
            if fleet.channels[0].seen.hello_count > 0 && fleet.channels[0].seen.max_time_us > 2_000_000 {
                break;
            }
            continue;
        }
        if now.saturating_sub(started) > spec.max_sim_us || (steps_seen > 0 && now - last_step > 6_000_000) {
            break;
        }
    }
    // Pacing reports repeat on every grant and say nothing about the machine: kept out of the fixtures.
    let mut log = std::mem::take(&mut fleet.channels[0].log);
    log.retain(|r| r.kind != record_kind::PACE);
    assert!(fleet.stop(), "clean stop; console said {answers:?}");
    drop(fleet);
    let _ = std::fs::remove_dir_all(&root);
    Run { log, declared, answers }
}

/// Hard limits would raise an alarm from the unconnected endstop inputs.
fn no_limits(config: &str) -> String {
    config.replace("limit_enable = true", "limit_enable = false")
}

/// Keeps the records up to and including the `limit`th STEP record.
fn cut_after_steps(mut run: Run, limit: usize) -> Run {
    let mut seen = 0;
    let mut keep = run.log.len();
    for (i, r) in run.log.iter().enumerate() {
        if r.kind == record_kind::STEP {
            seen += 1;
            if seen == limit {
                keep = i + 1;
                break;
            }
        }
    }
    run.log.truncate(keep);
    run
}

fn steps_per_axis(run: &Run) -> [u64; 8] {
    let mut out = [0; 8];
    for r in run.log.iter().filter(|r| r.kind == record_kind::STEP) {
        out[usize::from(r.index) & 7] += 1;
    }
    out
}

fn last_state(run: &Run) -> Option<bench_wire::state::FullState> {
    run.log
        .iter()
        .rev()
        .find(|r| r.kind == record_kind::STATE)
        .and_then(|r| r.payload.get(2..).and_then(|body| decode_state(body, 2)))
}

fn counts(run: &Run) -> [u32; 16] {
    let mut c = [0; 16];
    for r in &run.log {
        c[usize::from(r.kind) & 15] += 1;
    }
    c
}

/// Prints the raw record log (u32 length + record bytes per record) as `FIXTURE <name> <hex>` and the summary as
/// `SUMMARY <name> <json>`; `scripts/capture-fixtures.sh` turns those lines into files (test binaries run on ni-vm).
fn save(name: &str, run: &Run) {
    let mut raw = Vec::new();
    for r in &run.log {
        let mut one = Vec::new();
        put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
        raw.extend_from_slice(&(one.len() as u32).to_le_bytes());
        raw.extend_from_slice(&one);
    }
    assert!(
        raw.len() < 200 * 1024,
        "{name}: {} bytes exceeds the 200 KB fixture limit; counts {:?}",
        raw.len(),
        counts(run)
    );
    let hex: String = raw.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    println!("FIXTURE {name} {hex}");
    let state = last_state(run).map(|s| format!("{:?}", s.axes)).unwrap_or_default();
    println!(
        "SUMMARY {name} {{\"records\": {:?}, \"steps_per_axis\": {:?}, \"final_axes\": \"{}\"}}",
        counts(run),
        steps_per_axis(run),
        state.replace('"', "'")
    );
}

fn steps_per_mm(declared: &str, axis: char) -> f64 {
    declared
        .lines()
        .find_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 7 && f[0] == "A" && f[1] == axis.to_string()).then(|| f[6].parse::<f64>().unwrap())
        })
        .unwrap_or_else(|| panic!("axis {axis} not declared in {declared:?}"))
}

/// Divides every `*.steps_per_mm = 800` of the CNC template by ten so homing and probing stay small.
fn coarse_steps(config: &str) -> String {
    no_limits(config).replace("steps_per_mm = 800", "steps_per_mm = 80")
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_square_20mm() {
    let run = capture(&spec(
        "square",
        Template::Cnc,
        &["G21", "G90", "G1 X20 F600", "G1 Y20 F600", "G1 X0 F600", "G1 Y0 F600", "M400"],
        60_000_000,
    ));
    let state = last_state(&run)
        .unwrap_or_else(|| panic!("no STATE record; counts {:?}; console {:?}", counts(&run), run.answers));
    let (sx, sy) = (steps_per_mm(&run.declared, 'x'), steps_per_mm(&run.declared, 'y'));
    let axis = |n: u8| {
        state.axes.iter().find(|a| a.axis == n).unwrap_or_else(|| panic!("axis {n} missing in {state:?}"))
    };
    // Each axis moves 20 mm out and 20 mm back: totals up and down are each 20 mm of steps.
    assert_eq!(
        axis(0).up,
        (20.0 * sx).round() as u64,
        "x up; {state:?}; counts {:?}; console {:?}",
        counts(&run),
        run.answers
    );
    assert_eq!(axis(0).down, (20.0 * sx).round() as u64, "x down");
    assert_eq!(axis(1).up, (20.0 * sy).round() as u64, "y up");
    assert_eq!(axis(1).down, (20.0 * sy).round() as u64, "y down");
    assert_eq!(counts(&run)[usize::from(record_kind::DROPPED)], 0, "dropped records");
    for axis in state.axes.iter().filter(|a| a.axis < 2) {
        assert_eq!(axis.position, 0, "back at origin: {axis:?}");
    }
    // The whole run is 1.3 MB of records; the fixture keeps the log up to the 8000th STEP record (fixtures rule).
    save("fw_square_20mm", &cut_after_steps(run, 8000));
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_square_full() {
    let mut scenario = spec(
        "square-full",
        Template::Cnc,
        &["G21", "G90", "G1 X20 F600", "G1 Y20 F600", "G1 X0 F600", "G1 Y0 F600", "M400"],
        60_000_000,
    );
    scenario.edit = &|config| coarse_steps(&config);
    let run = capture(&scenario);
    let mut steps = run.log.iter().filter(|record| record.kind == record_kind::STEP);
    for (axis, direction) in [(0, 1), (1, 1), (0, 0), (1, 0)] {
        for _ in 0..1600 {
            let record = steps.next().expect("a complete square leg");
            assert_eq!((record.index, record.payload.first().copied()), (axis, Some(direction)));
        }
    }
    assert!(steps.next().is_none(), "no motion after returning to the origin");
    assert_eq!(counts(&run)[usize::from(record_kind::DROPPED)], 0);
    save("fw_square_full", &run);
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_homing() {
    let mut s = spec("homing", Template::Cnc, &["$H", "M400"], 120_000_000);
    s.edit = &|c: String| coarse_steps(&c);
    // Observed with the real firmware: an endstop or probe reads as triggered when its pin is high (idle level low). The switches close 10 mm below the start.
    s.rules = vec![
        Rule { pin: "PD0", axis: 0, at_or_below: -800, active: InputLevel::High },
        Rule { pin: "PI1", axis: 1, at_or_below: -800, active: InputLevel::High },
        Rule { pin: "PI0", axis: 2, at_or_below: -800, active: InputLevel::High },
    ];
    let run = capture(&s);
    let state = last_state(&run).unwrap_or_else(|| panic!("no STATE record; console {:?}", run.answers));
    assert!(
        counts(&run)[usize::from(record_kind::INPUT)] >= 2,
        "no INPUT echoes; counts {:?}; console {:?}",
        counts(&run),
        run.answers
    );
    for n in [0u8, 1, 2] {
        let a = state.axes.iter().find(|a| a.axis == n).expect("axis");
        assert!(
            a.up > 0 && a.down > 0,
            "axis {n} approached and retracted: {a:?}; console {:?}",
            run.answers
        );
    }
    assert!(!run.answers.contains("Alarm") && !run.answers.contains("rror"), "console {:?}", run.answers);
    save("fw_homing", &run);
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_probe() {
    let mut s = spec("probe", Template::Cnc, &["G21", "G91", "G38.2 Z-10 F100", "M400"], 60_000_000);
    s.edit = &|c| coarse_steps(&c).replace("[zprobe]\nenable = false", "[zprobe]\nenable = true");
    // The probe closes 3 mm below the start: pin high while Z is at or below -240 steps (80 steps/mm).
    s.rules = vec![Rule { pin: "PB10", axis: 2, at_or_below: -240, active: InputLevel::High }];
    let run = capture(&s);
    let state = last_state(&run).unwrap_or_else(|| panic!("no STATE record; console {:?}", run.answers));
    let z = state.axes.iter().find(|a| a.axis == 2).expect("z axis");
    assert!(
        z.down >= 240 && z.down <= 245,
        "probe stopped within a few steps of the trigger: {z:?}; console {:?}",
        run.answers
    );
    save("fw_probe", &run);
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_laser_duty() {
    let mut gcode = String::from("G21\nG90\nM3\n");
    const MOVES: usize = 200;
    const STEPS_PER_MOVE: usize = 8; // 0.1 mm at 80 steps/mm
    for i in 0..MOVES {
        let power = (i % 50 + 1) as f64 / 100.0;
        let _ = writeln!(gcode, "G1 X{:.1} S{power:.2} F6000", (i + 1) as f64 * 0.1);
    }
    gcode.push_str("M5\n");
    let mut s = spec("laser", Template::Cnc, &["play /sd/job.gcode"], 90_000_000);
    s.edit = &|c| {
        coarse_steps(&c)
            .replace("[laser]\nenable = false", "[laser]\nenable = true\nproportional_power = false")
    };
    s.files = vec![("job.gcode", gcode)];
    let run = capture(&s);
    let mut last_pwm = BTreeMap::new();
    let mut step_count = 0;
    let mut duty_count = 0;
    let mut snapshot_count = 0;
    let mut last_motion_time = 0;
    for record in &run.log {
        match record.kind {
            record_kind::STEP if record.index == 0 => {
                assert!(record.time_us >= last_motion_time, "step timestamp regressed");
                last_motion_time = record.time_us;
                step_count += 1;
            }
            record_kind::DUTY => {
                assert!(record.time_us >= last_motion_time, "duty timestamp regressed");
                last_motion_time = record.time_us;
                assert_eq!(step_count, duty_count * STEPS_PER_MOVE, "duty transition {duty_count}");
                let payload: [u8; 6] = record.payload.as_slice().try_into().expect("valid duty payload");
                let duty = u16::from_le_bytes([payload[0], payload[1]]);
                let frequency = u32::from_le_bytes([payload[2], payload[3], payload[4], payload[5]]);
                if duty_count == MOVES {
                    assert_eq!(duty, 0, "M5 must turn the laser off");
                } else {
                    let expected = ((duty_count % 50 + 1) * usize::from(u16::MAX) / 100) as u16;
                    assert!(
                        duty.abs_diff(expected) <= 32,
                        "move {duty_count}: duty {duty}, expected {expected}"
                    );
                }
                assert!(frequency > 0, "duty event must carry its frequency");
                last_pwm.insert(record.index, (duty, frequency));
                duty_count += 1;
            }
            record_kind::STATE => {
                let state = decode_state(&record.payload[2..], 2).expect("valid format-2 state");
                assert_eq!(state.pwm.len(), last_pwm.len(), "state PWM channel count");
                for pwm in state.pwm {
                    assert_eq!(last_pwm.get(&pwm.channel), Some(&(pwm.duty, pwm.frequency)));
                }
                if !last_pwm.is_empty() {
                    snapshot_count += 1;
                }
            }
            _ => {}
        }
    }
    assert_eq!(duty_count, MOVES + 1, "one duty per move plus M5; console {:?}", run.answers);
    assert_eq!(step_count, MOVES * STEPS_PER_MOVE);
    assert!(snapshot_count > 0, "no PWM keyframe followed a duty change");
    eprintln!("laser: {duty_count} duty transitions, {step_count} steps, {snapshot_count} PWM keyframes");
    save("fw_laser_duty", &run);
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_heater() {
    let mut s = spec("heater", Template::Cnc, &["M104 S200", "G4 P5000", "M400"], 20_000_000);
    s.edit = &|c| {
        no_limits(&c).replace("board.enable = true", "board.enable = false").replace(
            "[temperature control]\n",
            "[temperature control]\nhotend.enable = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n",
        )
    };
    s.files = vec![(
        "simulation.ini",
        "[thermal]\nhotend.heater_pin = PE0\nhotend.sensor_channel = ADC1_1\nhotend.active_level = true\nhotend.ambient_c = 25\nhotend.time_constant_seconds = 10\nhotend.full_power_rise_c = 100\nhotend.initial_c = 25\nhotend.reference_ohms = 100000\nhotend.reference_c = 25\nhotend.beta_kelvin = 4066\nhotend.parallel_ohms = 0\nhotend.pullup_ohms = 4700\n".to_owned(),
    )];
    let run = capture(&s);
    let temps: Vec<&Record> = run.log.iter().filter(|r| r.kind == record_kind::TEMP).collect();
    assert!(!temps.is_empty(), "no TEMP records; counts {:?}; console {:?}", counts(&run), run.answers);
    let state = last_state(&run).expect("state");
    assert!(
        state.channels.first().is_some_and(|c| c.centi > 2500),
        "temperature rose: {:?}; console {:?}",
        state.channels,
        run.answers
    );
    save("fw_heater", &run);
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_tool_change() {
    let run = capture(&spec("tool", Template::Cnc, &["T1", "M6", "M400"], 2_000_000));
    assert!(counts(&run)[usize::from(record_kind::TOOL)] >= 1, "no TOOL record; console {:?}", run.answers);
    save("fw_tool_change", &run);
}

#[test]
#[ignore = "needs the real firmware"]
fn fw_restart() {
    let mut s = spec("restart", Template::Cnc, &["G21", "G90", "G1 X3 F600", "M400"], 30_000_000);
    s.edit = &|c: String| coarse_steps(&c);
    s.restart_after_us = Some(1_500_000);
    let run = capture(&s);
    let hellos: Vec<HelloBody> = run
        .log
        .iter()
        .filter(|r| r.kind == record_kind::HELLO)
        .filter_map(|r| HelloBody::parse(&r.payload))
        .collect();
    assert!(hellos.len() >= 2, "two HELLO records expected; got {hellos:?}");
    let first = hellos.first().unwrap();
    let last = hellos.last().unwrap();
    assert_eq!(last.generation, first.generation + 1, "{hellos:?}");
    assert!(last.boot_sim_time_us < 1_000_000, "time restarts near 0: {last:?}");
    save("fw_restart", &run);
}
