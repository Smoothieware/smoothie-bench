//! Z probe tests on the module test rig (`endstops::tests`).
use super::super::endstops::tests::{board, pin, Rig};
use bench_wire::bytes::get32;
use bench_wire::record::record_kind as k;

const ZPROBE: &str = "[zprobe]\nenable = true\nprobe_pin = PG2\nslow_feedrate = 5\nfast_feedrate = 100\n";

/// Probe contact `depth` mm below the physical Z start.
fn bed(rig: &mut Rig, depth: f64) {
    let p = pin("PG2");
    let mut origin: Option<f64> = None;
    rig.model(move |b| {
        let z = b.motion.executed_actuator_position()[2];
        let o = *origin.get_or_insert(z);
        vec![(p, z - o <= -depth)]
    });
}

fn z_value(text: &str) -> f64 {
    let line = text.lines().find(|l| l.starts_with("Z:")).expect("Z line");
    line[2..].parse().expect("number")
}

#[test]
fn configures_with_firmware_texts() {
    let (rig, log) = board(ZPROBE);
    assert!(log.contains(&"DEBUG: configure zprobe\n".to_owned()));
    assert!(log.contains(&"INFO: config-zprobe: Probe pin: PG2\n".to_owned()));
    assert!(rig.board.borrow().modules.zprobe.is_some());
    let (rig, log) = board("");
    assert!(rig.board.borrow().modules.zprobe.is_none());
    assert!(log.contains(&"INFO: config-zprobe: no zprobe section found\n".to_owned()));
    assert!(log.contains(&"INFO: No ZProbe configured\n".to_owned()));
    let (_, log) = board("[zprobe]\nenable = true\nprobe_pin = PG2\nleveling = spiral\n");
    assert!(log.contains(&"ERROR: config-zprobe: Unknown leveling stratagy: spiral".to_owned()));
}

#[test]
fn m670_m500_and_m119_texts() {
    let (mut rig, _) = board(ZPROBE);
    rig.force_at(0, pin("PG2"), Some(false));
    assert_eq!(rig.run_line("M670 S2 K50 R7 Z30 H4 D0.5"), "ok\n");
    assert!(rig.run_line("M500").ends_with(
        ";Probe feedrates Slow/fast(K)/Return (mm/sec) max_travel (mm) height (mm) dwell (s):\n\
         M670 S2.00 K50.00 R7.00 Z30.00 H4.00 D0.50\nok\n"
    ));
    assert_eq!(rig.run_line("M119"), " (Probe)PG2 \nok\n");
}

#[test]
fn g30_reports_the_contact_depth_and_returns() {
    let (mut rig, _) = board(ZPROBE);
    bed(&mut rig, 3.25);
    let reply = rig.run_line("G30");
    let z = z_value(&reply);
    // Overshoot at 5 mm/s: one 1 ms poll plus a bench window, then the step resolution (1/80 mm).
    assert!((z - 3.25).abs() < 0.02, "{reply}");
    assert!(reply.ends_with("ok\n"), "{reply}");
    let b = rig.board.borrow();
    assert!(b.machine_xyz()[2].abs() < 1e-3, "returned to the start height");
    drop(b);
    let probes = rig.kinds(k::PROBE);
    let arm = probes.iter().find(|r| r.payload.len() > 4).expect("probe armed");
    assert_eq!(arm.index, pin("PG2"));
    assert_eq!(get32(&arm.payload[4..]), 5_000, "feed in µm/s");
    assert_eq!(probes.iter().filter(|r| r.payload.len() == 4).count(), 1, "disarmed");
    assert_eq!(rig.moves_before_ack, 0);
    assert!(rig.board.borrow().robot.last_probe.1);
}

#[test]
fn g30_with_z_sets_the_position_and_aborts_when_pressed() {
    let (mut rig, _) = board(ZPROBE);
    bed(&mut rig, 1.0);
    let reply = rig.run_line("G30 Z7");
    assert!(reply.starts_with("Z:") && reply.ends_with("ok\nok\n"), "{reply}");
    let (mut rig, _) = board(ZPROBE);
    let p = pin("PG2");
    rig.model(move |_| vec![(p, true)]);
    assert_eq!(rig.run_line("G30"), "ZProbe triggered before move, aborting command.\nok\n");
}

#[test]
fn g38_reports_prb_and_fails_without_contact() {
    let (mut rig, _) = board(ZPROBE);
    bed(&mut rig, 3.25);
    let reply = rig.run_line("G38.3 Z-10");
    assert!(reply.starts_with("[PRB:0.000,0.000,-3.2") && reply.ends_with(":1]\nok\n"), "{reply}");
    let (mut rig, _) = board(ZPROBE);
    bed(&mut rig, 50.0);
    let reply = rig.run_line("G38.2 Z-2");
    assert_eq!(reply, "[PRB:0.000,0.000,-2.000:0]\nALARM: Probe fail\nok\n");
    assert!(rig.board.borrow().halted);
    let (mut rig, _) = board(ZPROBE);
    assert_eq!(rig.run_line("G38.2 X1 Z-1"), "error:Z cannot be probed at the same time as X or Y\nok\n");
}
