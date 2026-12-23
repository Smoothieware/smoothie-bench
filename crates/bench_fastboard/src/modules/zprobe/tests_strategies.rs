//! Three-point leveling and delta calibration on the module test rig, against a synthetic tilted bed.
use super::super::endstops::tests::{board, pin, Rig};
use crate::motion::Compensation;

/// `[zprobe]` on PG2 with a fast slow feed (keeps each probe short in simulated time).
pub(super) const PROBE: &str =
    "[zprobe]\nenable = true\nprobe_pin = PG2\nslow_feedrate = 20\nfast_feedrate = 200\n\
probe_height = 2\n";

/// The bed surface in the physical (actuator) frame, relative to the start position: `z0 + ax * x + ay * y`.
#[derive(Clone, Copy)]
pub(super) struct Bed {
    pub z0: f64,
    pub ax: f64,
    pub ay: f64,
}

impl Bed {
    pub fn at(&self, x: f64, y: f64) -> f64 {
        self.z0 + self.ax * x + self.ay * y
    }
}

/// Physical head position from the pulses executed since boot (80 steps/mm; Cartesian, so actuators are X Y Z).
/// Position resets (G30 Z, G32's reset of Z, homing) move the coordinate frames, not the head.
fn physical(b: &crate::engine::Board) -> [f64; 3] {
    let s = b.motion.raw_steps();
    [0, 1, 2].map(|i| s[i] as f64 / 80.0)
}

/// Drives the probe pin from the physical head position, and the Z max endstop on PF3 when the head is `z_top`
/// mm above the start.
pub(super) fn model(rig: &mut Rig, bed: Bed, z_top: f64) {
    let (probe, top) = (pin("PG2"), pin("PF3"));
    rig.model(move |b| {
        let a = physical(b);
        vec![(probe, a[2] <= bed.at(a[0], a[1])), (top, a[2] >= z_top)]
    });
}

/// Physical Z after `G1 X Y Z0` drained: the height of machine Z0 there.
pub(super) fn z_at(rig: &mut Rig, x: f64, y: f64) -> f64 {
    assert_eq!(rig.run_line(&format!("G1 X{x} Y{y} Z0 F6000")), "ok\n");
    rig.run_line("M400");
    actuator_z(rig)
}

/// Physical Z after the queue drained.
pub(super) fn actuator_z(rig: &Rig) -> f64 {
    physical(&rig.board.borrow())[2]
}

pub(super) fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() < tol
}

fn three_point(extra: &str) -> String {
    format!(
        "{PROBE}leveling = three point\n[three point leveling strategy]\npoint1 = 10,10\npoint2 = 50,10\n\
         point3 = 10,50\nhome_first = false\ntolerance = 0.03\nsave_plane = true\n{extra}"
    )
}

#[test]
fn strategy_config_texts() {
    let (rig, log) = board(&three_point(""));
    assert!(
        log.contains(&"INFO: config-zprobe: loaded three point leveling strategy\n".to_owned()),
        "{log:?}"
    );
    assert!(!log.iter().any(|l| l.contains("not emulated")), "{log:?}");
    assert!(rig.board.borrow().modules.zprobe.is_some());
    // The staged firmware: a failing leveling strategy fails ZProbe at once (calibration is never read).
    let (mut rig, log) = board(&format!("{PROBE}leveling = cartesian grid\ncalibration = delta\n"));
    assert!(log.contains(&"configure-cart-grid: no cart grid leveling strategy section found\n".to_owned()));
    assert!(
        log.contains(&"ERROR: config-zprobe: failed to load cartesian grid leveling strategy\n".to_owned())
    );
    assert!(!log.iter().any(|l| l.contains("delta calibration")), "{log:?}");
    assert!(log.contains(&"INFO: No ZProbe configured\n".to_owned()), "{log:?}");
    assert!(rig.board.borrow().modules.zprobe.is_none());
    rig.force_at(0, pin("PG2"), Some(false));
    assert!(!rig.run_line("M370").contains("grid cleared"));
    // An unknown name fails it too (no newline after that message, like the firmware).
    let (rig, log) = board(&format!("{PROBE}leveling = spiral\ncalibration = delta\n"));
    assert!(log.contains(&"ERROR: config-zprobe: Unknown leveling stratagy: spiral".to_owned()), "{log:?}");
    assert!(rig.board.borrow().modules.zprobe.is_none());
    // A leveling strategy that loaded keeps its M-codes when the calibration fails; the G-codes are gone.
    let (mut rig, log) = board(
        &three_point("").replace("leveling = three point", "leveling = three point\ncalibration = delta"),
    );
    assert!(log.contains(&"ERROR: config-zprobe: failed to load delta calibration strategy\n".to_owned()));
    assert!(log.contains(&"INFO: No ZProbe configured\n".to_owned()), "{log:?}");
    rig.force_at(0, pin("PG2"), Some(false));
    assert_eq!(rig.run_line("M561"), "saved plane cleared\nok\n");
    let g32 = rig.run_line("G32");
    assert!(!g32.contains("strategy") && !g32.contains("Calibrat"), "{g32}");
    assert!(rig.run_line("M500").contains(";Probe points:\nM557 P0 X10.00000 Y10.00000\n"));
    let (_, log) = board(&format!("{PROBE}leveling = cartesian grid\n[cartesian grid leveling strategy]\n"));
    assert!(
        log.contains(&"configure-cart-grid: Invalid config, x_size and y_size must be defined\n".to_owned())
    );
}

#[test]
fn three_point_levels_a_tilted_bed() {
    let (mut rig, _) = board(&three_point(""));
    let bed = Bed { z0: -5.0, ax: -0.02, ay: 0.01 };
    model(&mut rig, bed, 1000.0);
    assert_eq!(rig.run_line("G31"), "Bed leveling plane is not set\nProbe is Not triggered\nok\n");
    let reply = rig.run_line("G32");
    assert!(reply.contains("DEBUG: P0:"), "{reply}");
    assert!(reply.contains("DEBUG: plane normal= "), "{reply}");
    assert!(reply.ends_with("Probe completed, bed plane defined\nok\n"), "{reply}");
    let lines: Vec<&str> = reply.lines().collect();
    let p = |i: usize| -> f64 {
        let l = lines.iter().find(|l| l.starts_with(&format!("DEBUG: P{i}:"))).expect("P line");
        l[l.rfind(':').unwrap() + 1..].parse().unwrap()
    };
    // Heights relative to P0 (10,10): P1 at X50 is 0.8 lower, P2 at Y50 0.4 higher.
    assert!(close(p(0), 0.0, 0.03) && close(p(1), -0.8, 0.05) && close(p(2), 0.4, 0.05), "{reply}");
    assert!(matches!(rig.board.borrow().motion.compensation(), Compensation::Plane { .. }));
    // Z0 follows the plane: relative to P0, the physical height changes like the bed's (the probing reset Z, so
    // absolute actuator heights moved).
    let base = z_at(&mut rig, 10.0, 10.0);
    for (x, y) in [(50.0, 10.0), (10.0, 50.0), (30.0, 30.0)] {
        let got = z_at(&mut rig, x, y) - base;
        let want = bed.at(x, y) - bed.at(10.0, 10.0);
        assert!(close(got, want, 0.05), "X{x} Y{y}: {got} vs {want}");
        // M114 reports the uncompensated machine position.
        let m114 = rig.run_line("M114");
        assert!(m114.contains("Z:0.0000"), "{m114}");
    }
    // Z0 is the bed surface now (the probe touches): lift before reading the probe state.
    assert_eq!(rig.run_line("G1 Z5 F6000"), "ok\n");
    rig.run_line("M400");
    let g31 = rig.run_line("G31");
    assert!(
        g31.starts_with("Bed leveling plane normal= ") && g31.ends_with("Probe is Not triggered\nok\n"),
        "{g31}"
    );
    let m500 = rig.run_line("M500");
    // The Robot settings come first (registration order); then the strategy, then the probe feeds.
    assert!(m500.contains(
        ";Probe points:\nM557 P0 X10.00000 Y10.00000\nM557 P1 X50.00000 Y10.00000\nM557 P2 X10.00000 Y50.00000\n\
         ;Probe offsets:\nM565 X0.00000 Y0.00000 Z0.00000\n;Saved bed plane:\nM561 A"
    ), "{m500}");
    let saved = m500.lines().find(|l| l.starts_with("M561 ")).expect("plane line").trim_end().to_owned();
    // M561 clears the plane and moves Z back to the uncompensated height.
    assert_eq!(rig.run_line("M561"), "saved plane cleared\nok\n");
    rig.run_line("M400");
    assert!(!rig.board.borrow().motion.compensation().is_set());
    // Machine Z5 without the plane: 5 mm above the height of Z0 at P0.
    assert!(close(actuator_z(&rig), base + 5.0, 0.02), "{} vs {base}", actuator_z(&rig));
    // The saved words restore it exactly.
    assert_eq!(rig.run_line(&saved), "ok\n");
    assert!(matches!(rig.board.borrow().motion.compensation(), Compensation::Plane { .. }));
    assert_eq!(rig.run_line("M557 P3 X1 Y1"), "ERROR: only 3 probe points allowed P0-P2\nok\n");
    assert_eq!(rig.run_line("M557 P1"), "ERROR: Arguments P, X, Y are required\nok\n");
}

#[test]
fn three_point_g29_tests_the_points() {
    let (mut rig, _) = board(&three_point(""));
    model(&mut rig, Bed { z0: -5.0, ax: -0.02, ay: 0.0 }, 1000.0);
    let reply = rig.run_line("G29");
    let zs: Vec<f64> = reply
        .lines()
        .filter(|l| l.starts_with("X:"))
        .map(|l| l[l.find("Z:").unwrap() + 2..].parse().unwrap())
        .collect();
    assert_eq!(zs.len(), 3, "{reply}");
    assert!(close(zs[1] - zs[0], 0.8, 0.05), "{reply}");
    assert!(reply.contains("X:50.0000 Y:10.0000 Z:"), "{reply}");
    let max: f64 =
        reply.lines().find_map(|l| l.strip_prefix("max delta: ")).expect("max delta").parse().unwrap();
    assert!(close(max, 0.8, 0.05), "{reply}");
}

#[test]
fn homing_keeps_the_plane_and_g38_ignores_it() {
    let endstops = "[endstops]\ncommon.debounce_ms = 0\nmaxz.enable = true\nmaxz.pin = PF3^\nmaxz.axis = Z\n\
                    maxz.homing_direction = home_to_max\nmaxz.homing_position = 0\nmaxz.fast_rate = 50\n\
                    maxz.slow_rate = 5\nmaxz.retract = 1\nmaxz.max_travel = 200\n";
    let (mut rig, _) = board(&three_point(endstops));
    model(&mut rig, Bed { z0: -5.0, ax: -0.02, ay: 0.01 }, 3.0);
    assert!(rig.run_line("G32").ends_with("Probe completed, bed plane defined\nok\n"));
    let before = rig.board.borrow().motion.compensation().clone();
    assert_eq!(rig.run_line("G28"), "ok\n");
    assert_eq!(*rig.board.borrow().motion.compensation(), before, "the plane is restored after homing");
    assert!(rig.run_line("G38.3 Z-1").ends_with(":0]\nok\n"));
    assert_eq!(*rig.board.borrow().motion.compensation(), before, "G38 restores it");
}

#[test]
fn delta_calibration_texts_on_a_cartesian_machine() {
    let cal = format!(
        "{PROBE}calibration = delta\n[delta calibration strategy]\nradius = 20\ninitial_height = 10\ntolerance = 0.05\n"
    );
    let (mut rig, log) = board(&cal);
    assert!(log.contains(&"INFO: config-zprobe: loaded delta calibration strategy\n".to_owned()), "{log:?}");
    model(&mut rig, Bed { z0: -5.0, ax: 0.0, ay: 0.0 }, 1000.0);
    // No endstops module: the trims cannot be set.
    assert_eq!(
        rig.run_line("G32"),
        "Calibrating Endstops: target 0.050000mm, radius 20.000000mm\nunable to set trim, are endstops enabled?\n\
         Calibration failed to complete, check the initial probe height and/or initial_height settings\nok\n"
    );
    // K asks for "get-trim", which the endstops never answer.
    assert!(rig.run_line("G32 K1").contains("Could not get current trim, are endstops enabled?\n"));
    // Radius step only: probes, then finds no delta radius.
    let reply = rig.run_line("G32 R1");
    assert!(reply
        .starts_with("Calibrating delta radius: target 0.050000, radius 20.000000\ninitial start ht is Z"));
    assert!(reply.contains("center probe: ") && reply.contains("CT Z:"), "{reply}");
    assert!(reply.ends_with(
        "This appears to not be a delta arm solution\n\
         Calibration failed to complete, check the initial probe height and/or initial_height settings\nok\n"
    ));
    let reply = rig.run_line("G29");
    assert_eq!(reply.lines().filter(|l| l.starts_with("X:")).count(), 7, "{reply}");
    assert!(reply.contains("X:-17.3200 Y:-10.0000 Z:") && reply.contains("max delta: "), "{reply}");
    // P1 selects the calibration strategy; without a leveling strategy P0 is not handled.
    assert!(rig.run_line("G31 P1").starts_with("strategy #1 did not handle G31\n"));
    assert!(rig.run_line("G31 P0").starts_with("strategy #0 did not handle G31\n"));
}
