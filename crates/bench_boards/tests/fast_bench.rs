//! Exact versus fast board benchmarks (plan 31 step 8), each on the generated card of a real template, run on both
//! emulations through `FleetRunner::start_boards`:
//!
//! - `fdm_cube`: `corexy_printer_250` heats the hot end (`M109 S205`) and prints the 20-layer, 3 mm square of
//!   `print_live.rs` (volumetric `E`), retracts and lifts;
//! - `laser_raster`: `laser_co2_600` engraves 40 raster lines of 20 mm, 0.2 mm apart, power stepping from 10 % to
//!   100 % (`G1 ... S`), laser off on the returns;
//! - `idle`: a booted board granted 20 s of simulated time with nothing to do.
//!
//! Each prints `BENCH <name> <mode>` lines (wall time, board CPU time, simulated time, records, wire bytes) and
//! checks that both emulations end with the same step totals on every actuator (extruder included) and answer
//! the closing queries alike. Ignored by default: needs the staged firmware and the fast board binary. Run with
//! `--ignored --nocapture --test-threads=1`.
mod live;

mod fast_common;

use bench_types::firmware::BoardEmulation;
use bench_wire::record_kind;
use fast_common::{comparable, cpu_time, kinds, report, run, Run};
use live::{card_root, definition, generated_card, last_state};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

/// `E` per mm of path (mm³, volumetric) and the cube's side, layers and layer height (`print_live.rs`).
const CUBE_E_PER_MM: f64 = 0.081_416;
const CUBE: (f64, usize, f64) = (3.0, 20, 0.2);

fn cube_program() -> Vec<String> {
    let (side, layers, h) = CUBE;
    let e = side * CUBE_E_PER_MM;
    let mut p: Vec<String> =
        ["G21", "G91", "M109 S205", "G0 Z-19.8 F600"].iter().map(|s| (*s).to_owned()).collect();
    for layer in 0..layers {
        if layer > 0 {
            p.push(format!("G0 Z{h:.1} F600"));
        }
        for (dx, dy) in [(side, 0.0), (0.0, side), (-side, 0.0), (0.0, -side)] {
            p.push(format!("G1 X{dx:.3} Y{dy:.3} E{e:.5} F1200"));
        }
    }
    p.extend(["G1 E-1 F1800", "G0 Z5 F600", "M104 S0"].iter().map(|s| (*s).to_owned()));
    p
}

fn raster_program() -> Vec<String> {
    let mut p: Vec<String> = ["G21", "G91", "G0 X10 Y10 F6000"].iter().map(|s| (*s).to_owned()).collect();
    for line in 0..40u32 {
        let power = 0.1 + 0.9 * f64::from(line) / 39.0;
        p.push(format!("G1 X20 S{power:.3} F3000"));
        p.push("G0 X-20 Y0.2 F6000".to_owned());
    }
    p
}

/// Every actuator's final `(axis, position, up, down)`.
fn all_totals(run: &Run) -> Vec<(u8, i64, u64, u64)> {
    let state = last_state(&run.log).expect("a full state after the program");
    state.axes.iter().map(|a| (a.axis, a.position, a.up, a.down)).collect()
}

/// Runs `program` (then `M400`, `M114`, `$#`) on `template` in both emulations and compares them.
fn compare(name: &str, template: &str, program: &[String], salt: u64) -> (Run, Run) {
    let mut lines: Vec<&str> = program.iter().map(String::as_str).collect();
    lines.extend(["M400", "M114", "$#"]);
    let def = definition(template);
    let files = generated_card(&def, &|c: String| c);
    let roots = [
        card_root(&format!("fast-bench-{name}-exact"), &files),
        card_root(&format!("fast-bench-{name}-fast"), &files),
    ];
    let exact = run(BoardEmulation::Exact, &roots[0], &lines, "[PRB:", salt, 1_000_000);
    let fast = run(BoardEmulation::Fast, &roots[1], &lines, "[PRB:", salt ^ 0x5a5a, 1_000_000);
    for root in &roots {
        let _ = std::fs::remove_dir_all(root);
    }
    // FAST_BENCH_SERIES=<folder>: the temperature, pin, duty, step and move records of both runs, for comparing
    // controller output and move timing offline.
    if let Ok(folder) = std::env::var("FAST_BENCH_SERIES") {
        let kept =
            [record_kind::TEMP, record_kind::PIN, record_kind::DUTY, record_kind::STEP, record_kind::MOVE];
        for (mode, r) in [("exact", &exact), ("fast", &fast)] {
            let mut csv = String::from("time_us,kind,index,payload\n");
            for x in r.log[r.start..].iter().filter(|x| kept.contains(&x.kind)) {
                let _ = write!(csv, "{},{},{},", x.time_us, x.kind, x.index);
                for b in &x.payload {
                    let _ = write!(csv, "{b:02x}");
                }
                csv.push('\n');
            }
            let path = std::path::Path::new(&folder).join(format!("{name}_{mode}.csv"));
            std::fs::write(&path, csv).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
    }
    report(name, BoardEmulation::Exact, &exact);
    report(name, BoardEmulation::Fast, &fast);
    assert_eq!(kinds(&exact.log)[usize::from(record_kind::DROPPED)], 0);
    let fk = kinds(&fast.log);
    assert_eq!(fk[usize::from(record_kind::STEP)], 0, "{name}: the fast board sent step records");
    assert!(fk[usize::from(record_kind::MOVE)] > 0, "{name}: no move records; console {}", fast.console);
    assert_eq!(fk[usize::from(record_kind::DROPPED)], 0);
    assert_eq!(all_totals(&exact), all_totals(&fast), "{name}: final step totals differ");
    assert_eq!(comparable(&exact.answers), comparable(&fast.answers), "{name}: query answers differ");
    if let Some(folder) = std::env::var_os("FAST_LIVE_OUT") {
        for (mode, r) in [("exact", &exact), ("fast", &fast)] {
            let path = std::path::Path::new(&folder).join(format!("{mode}_{name}.sbrec.zst"));
            let bytes = fast_common::recording(&r.log, r.start, template, name);
            std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
    }
    (exact, fast)
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn fdm_cube() {
    let (exact, fast) = compare("fdm_cube", "corexy_printer_250", &cube_program(), 0xcb1e);
    // Both report the hot end's temperature (M109 returned, so both reached 205 °C before printing).
    for (mode, r) in [("exact", &exact), ("fast", &fast)] {
        let temps = kinds(&r.log)[usize::from(record_kind::TEMP)];
        assert!(temps > 0, "{mode}: no temperature records");
        // When the hot end (the channel that gets hottest) first reaches each level.
        let origin = r.log.get(r.start).map_or(0, |x| x.time_us);
        let celsius = |x: &bench_wire::record::Record| {
            f64::from(bench_wire::bytes::get32(&x.payload).cast_signed()) / 100.0
        };
        let temps: Vec<_> =
            r.log[r.start..].iter().filter(|x| x.kind == record_kind::TEMP && x.payload.len() >= 4).collect();
        let hot_end = temps.iter().max_by(|a, b| celsius(a).total_cmp(&celsius(b))).map_or(0, |x| x.index);
        // Measured from the heating onset (the first reading above 26 °C), which does not depend on when each board
        // sent its first record after the program was queued.
        let onset =
            temps.iter().find(|x| x.index == hot_end && celsius(x) >= 26.0).map_or(origin, |x| x.time_us);
        let mut crossings = Vec::new();
        for level in [100.0, 150.0, 180.0, 200.0, 205.0] {
            let at = temps
                .iter()
                .find(|x| x.index == hot_end && celsius(x) >= level)
                .map(|x| x.time_us.saturating_sub(onset) as f64 / 1e6);
            crossings.push(format!("{level}C@{}", at.map_or("never".to_owned(), |t| format!("{t:.2}s"))));
        }
        println!("BENCH fdm_cube {mode} heat-up channel={hot_end} {}", crossings.join(" "));
    }
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn laser_raster() {
    let (exact, fast) = compare("laser_raster", "laser_co2_600", &raster_program(), 0x1a5e);
    for (mode, r) in [("exact", &exact), ("fast", &fast)] {
        let duty = kinds(&r.log)[usize::from(record_kind::DUTY)];
        println!("BENCH laser_raster {mode} duty_records={duty}");
        assert!(duty > 0, "{mode}: the laser never fired");
    }
}

/// Boots `template` in `emulation`, then grants `sim` of simulated time with nothing to do; prints the board's
/// CPU time for it.
fn idle(emulation: BoardEmulation, template: &str, sim: Duration, salt: u64) {
    let files = generated_card(&definition(template), &|c: String| c);
    let root = card_root(&format!("fast-bench-idle-{}", emulation.as_str()), &files);
    let executable = match emulation {
        BoardEmulation::Exact => live::firmware(),
        BoardEmulation::Fast => fast_common::fastboard(),
    };
    let mut fleet = fast_common::start_one(&executable, &root, emulation, salt);
    let deadline = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(200)) {
        assert!(Instant::now() < deadline, "{emulation:?} never answered HTTP");
        fleet.follow(200_000, 20);
    }
    let pid = fleet.processes.pid(0);
    let (cpu0, wall0, sim0) = (cpu_time(pid), Instant::now(), fleet.channels[0].seen.max_time_us);
    let target = sim0 + u64::try_from(sim.as_micros()).unwrap();
    let end = Instant::now() + Duration::from_mins(2);
    while fleet.channels[0].seen.max_time_us < target && Instant::now() < end {
        fleet.follow(100_000, 5);
    }
    let simulated = fleet.channels[0].seen.max_time_us - sim0;
    let (cpu, wall) = (cpu_time(pid).saturating_sub(cpu0), wall0.elapsed());
    println!(
        "BENCH idle {} sim_ms={} wall_ms={} cpu_ms={} cpu_ms_per_sim_s={:.1}",
        emulation.as_str(),
        simulated / 1000,
        wall.as_millis(),
        cpu.as_millis(),
        cpu.as_secs_f64() * 1000.0 / (simulated as f64 / 1e6).max(1e-9),
    );
    assert!(simulated >= target - sim0, "{emulation:?}: only {simulated} us simulated");
    assert!(fleet.stop(), "clean stop of {emulation:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn idle_board() {
    idle(BoardEmulation::Exact, "mill_3axis_300", Duration::from_secs(20), 0x1d1e);
    idle(BoardEmulation::Fast, "mill_3axis_300", Duration::from_secs(20), 0x1d1f);
}
