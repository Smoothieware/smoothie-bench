//! Plan 03 step 3.17 item 4 with the real firmware: every template added in M5 boots on its own generated card,
//! the firmware reports no configuration error, and moves reach the motors the definition names (rotary axes on
//! the firmware's A, B, C actuators; the hybrid machine's extruder on actuator 4). Ignored by default.
mod live;

use bench_wire::record_kind;
use live::{boot, card_root, definition, finish, generated_card, last_state, run_until_quiet};

/// Boots `template`, runs `program`, and returns the net steps per actuator.
fn run(template: &str, program: &[&str], salt: u64) -> Vec<i64> {
    let files = generated_card(&definition(template), &|config| config);
    let mut b = boot(&card_root(&format!("tpl-{template}"), &files), salt);
    let boot_console = b.console.clone();
    let answers = b.fleet.ws_commands(0, program);
    run_until_quiet(&mut b, 60_000_000, 3_000_000);
    let declared = b.declared.clone();
    let log = finish(b);
    let state = last_state(&log).expect("a full state");
    let steps: Vec<i64> = state.axes.iter().map(|a| a.position).collect();
    println!("TEMPLATE {template} steps={steps:?} console={answers:?}");
    let bad: Vec<&str> = boot_console
        .lines()
        // The bench network has no name service, so the firmware's clock lookup always fails.
        .filter(|l| (l.starts_with("ERROR") || l.starts_with("FATAL")) && !l.contains("ntpclient"))
        .collect();
    assert!(bad.is_empty(), "{template}: configuration errors: {bad:?}");
    assert!(declared.contains("alpha"), "{template}: actuators declared: {declared}");
    let lower = answers.to_lowercase();
    assert!(!lower.contains("alarm") && !lower.contains("error"), "{template}: console {answers:?}");
    assert_eq!(log.iter().filter(|r| r.kind == record_kind::DROPPED).count(), 0, "{template}");
    steps
}

#[test]
#[ignore = "needs the real firmware"]
fn three_axis_templates_boot_and_move() {
    for (index, template) in
        ["router_1300", "laser_corexy_400", "pick_place_scara", "plotter_corexy_400", "plotter_a3"]
            .into_iter()
            .enumerate()
    {
        let steps = run(template, &["G21", "G91", "G1 X2 Z-1 F600", "M400"], 0x7e0 + index as u64);
        assert_eq!(steps.len(), 3, "{template}: {steps:?}");
        assert!(steps.iter().take(2).any(|s| *s != 0) && steps[2] != 0, "{template}: {steps:?}");
    }
}

/// The delta needs homing before a move (`must_be_homed`), which `homing_live.rs` covers for this geometry.
#[test]
#[ignore = "needs the real firmware"]
fn delta_spindle_boots() {
    let steps = run("delta_spindle", &["M114"], 0x7e5);
    assert_eq!(steps.len(), 3, "{steps:?}");
}

#[test]
#[ignore = "needs the real firmware"]
fn five_axis_templates_move_their_rotary_actuators() {
    // 88.888889 steps per degree.
    let trunnion = run("mill_5axis_trunnion", &["G21", "G91", "G1 A9 C18 F600", "M400"], 0x7e6);
    assert_eq!(trunnion, [0, 0, 0, 800, 0, 1600]);
    let head = run("mill_5axis_head", &["G21", "G91", "G1 A9 B-9 F600", "M400"], 0x7e7);
    assert_eq!(head, [0, 0, 0, 800, -800]);
}

#[test]
#[ignore = "needs the real firmware"]
fn hybrid_template_feeds_the_extruder_on_actuator_4() {
    // M302 P1 allows a cold extrusion so the boot test needs no heating.
    let program = ["G21", "G91", "G1 A9 C18 F600", "T1", "M302 P1", "G1 E2 F120", "M400"];
    let steps = run("hybrid_mill_extruder", &program, 0x7e8);
    assert_eq!([steps[3], steps[5]], [800, 1600], "{steps:?}");
    assert!(steps[4] > 0, "the extruder (tool_id 1) drives actuator 4: {steps:?}");
}

#[test]
#[ignore = "needs the real firmware"]
fn prime_defaults_are_captured_and_tool_two_occupies_the_c_actuator() {
    let files = generated_card(&definition("hybrid_mill_extruder"), &|config| {
        let mut edited = String::new();
        for line in config.lines() {
            let implicit_prime_pin = ["alpha", "beta", "gamma", "delta"].iter().any(|axis| {
                line.split_once('.').is_some_and(|(name, property)| {
                    name == *axis && (property.starts_with("step_pin ") || property.starts_with("dir_pin "))
                })
            });
            if !implicit_prime_pin {
                edited.push_str(&line.replace("tool_id = 1", "tool_id = 2"));
                edited.push('\n');
            }
        }
        edited
    });
    let root = card_root("prime-defaults-tool-two", &files);
    let mut board = boot(&root, 0x7e9);
    for declaration in ["A x alpha PD3 PD4", "A y beta PK2 PG2", "A z gamma PG3 PG4", "A a delta PC6 PG5"] {
        assert!(board.declared.contains(declaration), "missing {declaration}: {}", board.declared);
    }
    let axes = board.fleet.ws_commands(0, &["G21", "G91", "G1 X1 A9 C18 F600", "M400"]);
    run_until_quiet(&mut board, 30_000_000, 3_000_000);
    let rotary = last_state(&board.fleet.channels[0].log).expect("state after rotary request");
    let extrusion = board.fleet.ws_commands(0, &["T2", "M302 P1", "G1 E2 F120", "M400"]);
    run_until_quiet(&mut board, 30_000_000, 3_000_000);
    let log = finish(board);
    let after = last_state(&log).expect("state after extrusion");
    assert_eq!(rotary.axes[0].position, 400, "Prime X step edges captured: {axes:?}");
    assert_eq!(rotary.axes[3].position, 800, "Prime A step edges captured: {axes:?}");
    let aliased_steps = rotary.axes[5].position;
    assert_eq!(aliased_steps, 665, "C addressed the extruder's shared motor and scaling: {axes:?}");
    let extruded_steps = after.axes[5].position - aliased_steps;
    assert!(extruded_steps > 0, "tool 2 drives the same actuator 5: {extrusion:?}");
    assert_eq!(after.axes[4].position, 0, "tool 2 does not drive actuator 4");
    println!(
        "tool 2 shares actuator 5 with C: C request {aliased_steps} steps, E request {extruded_steps} steps"
    );
}
