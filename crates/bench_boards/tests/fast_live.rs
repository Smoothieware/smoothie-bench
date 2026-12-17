//! Fast board versus the real firmware (plan 31): the same generated `mill_3axis_300` card runs the face-mill and
//! pocket program of `face_pocket_live.rs` on both emulations through `FleetRunner::start_boards`, and the test
//! compares the final step totals per axis (exact equality), the console answers of the program's queries and the
//! record traffic, and prints `BENCH` lines with the wall time and record counts of each run.
//!
//! Ignored by default: it needs the staged firmware (`BENCH_FIRMWARE`, default `out/firmware/...`) and the fast
//! board binary (`BENCH_FASTBOARD`, default the `smoothie-bench-fastboard` beside this test's target folder).
//! Run with `--ignored --nocapture`.
mod live;

mod fast_common;

use bench_types::firmware::BoardEmulation;
use bench_wire::record_kind;
use fast_common::{comparable, kinds, net_steps, recording, report, run, totals};
use live::{card_root, definition, generated_card};

/// The face-mill and pocket program of `face_pocket_live.rs` (relative moves from the power-on position).
const PROGRAM: &[&str] = &[
    "G21",
    "G91",
    "M3 S100",
    "G4 S3",
    "G0 X-4 Y-5",
    "G1 Z-1.5 F300",
    "G1 X20 F600",
    "G1 Y4",
    "G1 X-20",
    "G1 Y4",
    "G1 X20",
    "G1 Y4",
    "G1 X-20",
    "G0 Z1.5",
    "G0 X8 Y-9",
    "G1 Z-3.5 F100",
    "G1 X4 F300",
    "G1 Y4",
    "G1 X-4",
    "G1 Y-4",
    "G0 Z3.5",
    "M5",
    "G0 X-4 Y2",
    "M400",
];

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn face_pocket_fast_matches_exact() {
    let mut program: Vec<&str> = PROGRAM.to_vec();
    program.extend(["M114", "$G", "$#"]);
    let def = definition("mill_3axis_300");
    let files = generated_card(&def, &|c: String| c);
    let exact_root = card_root("fast-diff-exact", &files);
    let fast_root = card_root("fast-diff-fast", &files);
    let exact = run(BoardEmulation::Exact, &exact_root, &program, "[PRB:", 0xe8ac7, 1_000_000);
    let fast = run(BoardEmulation::Fast, &fast_root, &program, "[PRB:", 0xfa57, 1_000_000);
    let _ = std::fs::remove_dir_all(&exact_root);
    let _ = std::fs::remove_dir_all(&fast_root);
    report("face_pocket", BoardEmulation::Exact, &exact);
    report("face_pocket", BoardEmulation::Fast, &fast);
    println!("EXACT ANSWERS {:?}\nFAST ANSWERS {:?}", exact.answers, fast.answers);

    // The fast board sends whole moves, never single steps, and no dropped records.
    let fk = kinds(&fast.log);
    assert_eq!(fk[usize::from(record_kind::STEP)], 0, "fast board sent step records");
    assert!(
        fk[usize::from(record_kind::MOVE)] > 0,
        "fast board sent no move records; console {}",
        fast.console
    );
    assert_eq!(fk[usize::from(record_kind::DROPPED)], 0);
    assert_eq!(kinds(&exact.log)[usize::from(record_kind::DROPPED)], 0);

    // Same final totals per axis, exactly (position, steps up, steps down).
    let (te, tf) = (totals(&exact.log), totals(&fast.log));
    assert_eq!(te, tf, "final axis totals differ: exact {te:?} fast {tf:?}");
    // The move records add up to the final positions.
    let net = net_steps(&fast.log);
    for (axis, position, _, _) in &tf {
        assert_eq!(net[usize::from(*axis)], *position, "axis {axis}: move deltas {net:?} vs state {tf:?}");
    }
    // X: 104 mm of travel = 41600 steps at 400 steps/mm (face_pocket_live.rs).
    let x = tf.iter().find(|t| t.0 == 0).expect("X");
    assert_eq!(x.2 + x.3, 41_600, "X travel");

    // FAST_LIVE_OUT=<folder>: keep both runs as recordings for the simulator benchmark.
    if let Ok(out) = std::env::var("FAST_LIVE_OUT") {
        for (name, r) in [("exact", &exact), ("fast", &fast)] {
            let note = format!("{name}_face_pocket: face 0.5 mm + square pocket 2 mm, 6 mm flat end mill");
            let bytes = recording(&r.log, r.start, "mill_3axis_300", &note);
            let path = std::path::Path::new(&out).join(format!("{name}_face_pocket.sbrec.zst"));
            std::fs::write(&path, &bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            println!("RECORDING {} {} bytes", path.display(), bytes.len());
        }
    }

    // The program's queries answer the same text.
    assert_eq!(comparable(&exact.answers), comparable(&fast.answers), "query answers differ");
}
