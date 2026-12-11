//! Plan 03 step 3.14 item 1: runs `tests/e2e/m2_replay.sh` with the built `smoothie-bench` and
//! `smoothie-bench-sim` executables and the real-firmware square recorded on the generated mill card
//! (`kin_cartesian`); the replayed machine state must equal
//! `fixtures/expected/m2_replay.state.json`. When that file is missing the test prints the state it would hold and
//! fails.
use std::path::PathBuf;
use std::process::Command;

#[test]
fn m2_replay_matches_the_expected_state() {
    let bench = PathBuf::from(env!("CARGO_BIN_EXE_smoothie-bench"));
    let sim = bench.with_file_name("smoothie-bench-sim");
    assert!(
        sim.is_file(),
        "{} missing: run the workspace tests (cargo test --workspace) so the simulator executable is built",
        sim.display()
    );
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("tests/e2e/m2_replay.sh");
    let recording = root.join("fixtures/streams/kin_cartesian.rawrec.fixture");
    let expected = root.join("fixtures/expected/m2_replay.state.json");
    let mode = if expected.is_file() { "compare" } else { "--print" };
    let out = Command::new("bash")
        .arg(&script)
        .arg(&bench)
        .arg(&sim)
        .arg(&recording)
        .arg(&expected)
        .arg(mode)
        .output()
        .expect("bash runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    println!("{stdout}");
    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "m2_replay.sh failed: {stdout}");
    assert!(expected.is_file(), "{} missing; the replayed state is printed above", expected.display());
}
