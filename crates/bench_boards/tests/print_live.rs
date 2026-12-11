//! Plan 00 milestone M4 fixtures with the real firmware, printed as zstd-compressed `.sbrec` lines
//! (`FIXTURE_SBREC_ZST <name> <hex>`) for `fixtures/streams/`. Ignored by default (needs the real firmware); run
//! with `--ignored --nocapture`.
//!
//! - `fw_cube_20_layers`: the `corexy_printer_250` card heats the hot end (`M109 S205`), brings the bed up to
//!   0.2 mm under the nozzle and prints 20 layers of a 3 mm square perimeter, 0.2 mm high, with `E` computed for a
//!   0.45 mm by 0.2 mm stadium bead (`CUBE_E_PER_MM`, volumetric), then retracts and lowers the bed. The bed is not heated:
//!   the simulated bed heats too slowly for `M190 S55` to finish within the capture, and its bang-bang heater
//!   records alone would exceed the 200 KB fixture limit.
//! - `fw_mill_print_mill`: the `mill_print_300` fixture machine (`fixtures/machines/mill_print_300.toml`) mills
//!   a slot 0.6 mm deep with its 6 mm end mill, heats the hot end, moves the nozzle (40 mm in +X of the spindle)
//!   over the slot and fills it with four 0.2 mm layers of lines, then faces the top 0.2 mm off with the spindle.
//!
//! All moves are relative (`G91`, `E` relative too) from the power-on position.
mod live;

use bench_config::{parse_definition, MachineDefinition};
use bench_ingest::rawrec;
use bench_ingest::sbrec::{self, Meta};
use bench_wire::{put_record, record_kind, Record};
use live::{boot, card_root, counts, definition, finish, generated_card, last_state, run_until_quiet_within};
use std::fmt::Write as _;
use std::time::Duration;

/// `E` per mm of path, in mm³: the generated cards set `extruder.filament_diameter`, which puts Smoothie in
/// volumetric mode (`E` is a volume), so `E` is the area of a 0.45 x 0.2 mm stadium bead,
/// `0.2 * 0.25 + pi * 0.04 / 4` mm² (0.0339 mm of 1.75 mm filament per mm).
pub const CUBE_E_PER_MM: f64 = 0.081_416;

/// Cube program: square side, layers, layer height.
pub const CUBE: (f64, usize, f64) = (3.0, 20, 0.2);

/// The cube program's lines.
#[must_use]
pub fn cube_program() -> Vec<String> {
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
    p.extend(["G1 E-1 F1800", "G0 Z5 F600", "M104 S0", "M400"].iter().map(|s| (*s).to_owned()));
    p
}

/// Mill-print-mill program.
pub const MILL_PRINT_MILL: &[&str] = &[
    "G21",
    "G91",
    // Mill: spindle on, dwell until it is at speed, plunge 0.6 mm below the start, a 4 mm slot along X, retract.
    "M3 S100",
    "G4 S3",
    "G1 Z-0.6 F100",
    "G1 X4 F300",
    "G0 Z5.6",
    "M5",
    // Heat, then bring the nozzle (40 mm in +X of the spindle, now at X 4) over X 0, the slot's straight start.
    "M109 S205",
    "G0 X-44",
    "G0 Z-5.4",
    // Four layers of lines along X (0.45 mm apart) from Y -2.7 to 2.7, 0.2 mm each; the last is above the top.
    "G0 Y-2.7",
    "PRINT_LAYERS",
    "G1 E-1 F1800",
    "G0 Z5",
    "M104 S0",
    // Face the part flush with the original top: the spindle back over the slot.
    "G0 X40",
    "M3 S100",
    "G4 S3",
    "FACE",
    "M5",
    "M400",
];

/// Lines of the print section: `layers` layers of back-and-forth lines.
#[must_use]
pub fn print_lines() -> Vec<String> {
    let (length, rows, spacing, h) = (4.0_f64, 13, 0.45_f64, 0.2_f64);
    let e = length * CUBE_E_PER_MM;
    let mut p = Vec::new();
    for layer in 0..4 {
        if layer > 0 {
            // Back to the layer's first line and up one layer.
            p.push(format!("G0 Y{:.2} Z{h:.1}", -spacing * f64::from(rows - 1)));
            if rows % 2 == 1 {
                p.push(format!("G0 X{:.1}", -length));
            }
        }
        for row in 0..rows {
            let dx = if row % 2 == 0 { length } else { -length };
            p.push(format!("G1 X{dx:.1} E{e:.5} F900"));
            if row + 1 < rows {
                p.push(format!("G0 Y{spacing:.2}"));
            }
        }
    }
    p
}

fn mill_print_mill_program() -> Vec<String> {
    let mut out = Vec::new();
    for line in MILL_PRINT_MILL {
        match *line {
            "PRINT_LAYERS" => out.extend(print_lines()),
            // The spindle is at (4, 2.7, 5.2) (over the slot's end, the nozzle having ended there); the print's top
            // is 0.2 mm above the original top. Face at the original top: two passes along X from -4 to 8 at
            // Y -2.4 and 2.4, which the 6 mm cutter widens to X -7..11, Y -5.4..5.4.
            "FACE" => out.extend(
                ["G0 X-8 Y-5.1", "G1 Z-5.2 F100", "G1 X12 F300", "G1 Y4.8", "G1 X-12", "G0 Z5"]
                    .iter()
                    .map(|s| (*s).to_owned()),
            ),
            other => out.push(other.to_owned()),
        }
    }
    out
}

/// Boot records before `start` (`Hello`, declarations, last full state) then everything from `start` on,
/// without `Pace` records.
fn from_boot(log: &[Record], start: usize) -> Vec<Record> {
    let mut out: Vec<Record> = log[..start]
        .iter()
        .filter(|r| r.kind == record_kind::HELLO || r.kind == record_kind::DECLARE)
        .cloned()
        .collect();
    if let Some(state) = log[..start].iter().rev().find(|r| r.kind == record_kind::STATE) {
        out.push(state.clone());
    }
    out.extend(log[start..].iter().filter(|r| r.kind != record_kind::PACE).cloned());
    out
}

/// The generated `config.ini` with the hot end on bang-bang control (2 °C hysteresis), only to keep the fixture
/// small: under PID the heater pin's sigma-delta toggling is recorded for the whole warm-up and alone pushes the
/// compressed fixture past 200 KB.
#[allow(clippy::needless_pass_by_value)] // `generated_card` takes `&dyn Fn(String) -> String`.
fn bang_bang_hot_end(config: String) -> String {
    let mut out = String::with_capacity(config.len() + 64);
    for line in config.lines() {
        out.push_str(line);
        out.push('\n');
        if line.trim_start().starts_with("hotend.enable") {
            out.push_str("hotend.bang_bang = true\nhotend.hysteresis = 2\n");
        }
    }
    assert!(out.contains("hotend.bang_bang"), "the card has a hot end");
    out
}

fn capture(name: &str, def: &MachineDefinition, program: &[String], salt: u64, note: &str) {
    let files = generated_card(def, &bang_bang_hot_end);
    let root = card_root(name, &files);
    let mut b = boot(&root, salt);
    let start = b.fleet.channels[0].log.len();
    let lines: Vec<&str> = program.iter().map(String::as_str).collect();
    let answers = b.fleet.ws_commands(0, &lines);
    // The quiet limit is longer than the heating waits in the programs (about 2 simulated minutes).
    run_until_quiet_within(&mut b, 900_000_000, 240_000_000, Duration::from_mins(30));
    println!("{name} CONSOLE {answers:?}");
    let log = finish(b);
    let program = from_boot(&log, start);
    let state = last_state(&program).expect("a full state after the program");
    println!("{name} STATE {state:?}");
    assert_eq!(counts(&program)[usize::from(record_kind::DROPPED)], 0);
    assert!(counts(&program)[usize::from(record_kind::TEMP)] > 0, "TEMP records");
    // A program blocked before its moves (a heater that never reaches its target) must not become a fixture.
    assert!(counts(&program)[usize::from(record_kind::STEP)] > 100, "STEP records: the program moved");
    let mut raw = Vec::new();
    for r in &program {
        let mut one = Vec::new();
        put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
        raw.extend_from_slice(&u32::try_from(one.len()).unwrap().to_le_bytes());
        raw.extend_from_slice(&one);
    }
    let meta = Meta {
        created: String::new(),
        bench_version: env!("CARGO_PKG_VERSION").into(),
        machine_id: def.machine_id.as_str().into(),
        note: note.into(),
        ..Default::default()
    };
    let recording = rawrec::convert(&raw, Vec::new(), &meta).expect("convert");
    sbrec::parse(&recording).expect("the converted recording parses");
    let compressed = sbrec::compress(&recording, 19).expect("zstd");
    println!(
        "SIZES {name} raw {} sbrec {} zst {} records {} counts {:?}",
        raw.len(),
        recording.len(),
        compressed.len(),
        program.len(),
        counts(&program)
    );
    assert!(compressed.len() < 200 * 1024, "{} bytes exceeds the 200 KB fixture limit", compressed.len());
    let hex = compressed.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    println!("FIXTURE_SBREC_ZST {name} {hex}");
}

#[test]
#[ignore = "needs the real firmware"]
fn cube_20_layers_fixture() {
    let def = definition("corexy_printer_250");
    capture(
        "fw_cube_20_layers",
        &def,
        &cube_program(),
        0xc0be,
        "fw_cube_20_layers: 3 mm square, 20 x 0.2 mm, bed not heated",
    );
}

#[test]
#[ignore = "needs the real firmware"]
fn mill_print_mill_fixture() {
    let text = include_str!("../../../fixtures/machines/mill_print_300.toml");
    let def = parse_definition(text).expect("fixture machine parses");
    capture(
        "fw_mill_print_mill",
        &def,
        &mill_print_mill_program(),
        0xb1d,
        "fw_mill_print_mill: slot 0.6 mm, four 0.2 mm print layers, face flush",
    );
}
