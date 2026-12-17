//! Extruder tests: configuration, tool selection, M-code texts, firmware retract plans, M114 text.
#![allow(clippy::float_cmp)] // Offsets and plans hold exact values copied from G-code words.
use super::{Extruders, RetractMoves};
use crate::cfg::Cfg;
use crate::engine::{Reply, Sink};
use crate::gcode::{Gcode, GcodeProcessor};
use crate::motion::Motion;

const BASE: &str = "[motion control]\narm_solution = cartesian\n\
[actuator]\nalpha.steps_per_mm = 80\nbeta.steps_per_mm = 80\ngamma.steps_per_mm = 80\n\
delta.steps_per_mm = 140\ndelta.max_rate = 3000\nepsilon.steps_per_mm = 150\n";

const TWO: &str = "[extruder]\n\
hotend.enable = true\nhotend.tool_id = 0\nhotend.x_offset = 1\n\
second.enable = true\nsecond.tool_id = 1\nsecond.x_offset = 25\nsecond.y_offset = -2\nsecond.filament_diameter = 1.75\n\
off.enable = false\noff.tool_id = 2\n";

fn setup(extruders: &str) -> (Extruders, Motion, Vec<String>) {
    let text = format!("{BASE}{extruders}");
    let cfg = Cfg::parse(text.as_bytes());
    let mut motion = Motion::from_config(cfg.document()).expect("motion");
    let mut log = Vec::new();
    let e = Extruders::configure(&cfg, &mut motion, &mut log);
    (e, motion, log)
}

fn gcode(line: &str) -> Gcode {
    GcodeProcessor::new().parse(line).expect("parse").remove(0)
}

/// Runs the M-code part of every extruder; (handled, printed text, append_nl).
fn mcode(e: &mut Extruders, motion: &mut Motion, line: &str) -> (bool, String, bool) {
    let gc = gcode(line);
    let mut reply = Reply::new(Sink::Capture(String::new()));
    let mut handled = false;
    for x in &mut e.list {
        handled |= x.mcode(&gc, motion, &mut reply);
    }
    let Sink::Capture(text) = &reply.sink else { unreachable!() };
    (handled, text.clone(), reply.append_nl)
}

#[test]
fn configuration_and_selection() {
    let (e, motion, log) = setup(TWO);
    assert_eq!(log, ["INFO: configure-extruder: NOTE: 2 extruders configured and enabled\n"]);
    assert_eq!(e.list.len(), 2);
    assert_eq!(e.active_actuator(), Some(3));
    assert!(e.list[0].selected && !e.list[1].selected);
    assert!((e.list[1].volumetric_multiplier - 0.415_752).abs() < 1e-5);
    assert!((e.list[0].retract_zlift_feedrate - 100.0).abs() < 1e-6);
    assert!((e.list[0].retract_feedrate - 45.0).abs() < 1e-6);
    assert_eq!(motion.axis_count(), 5);

    let (e, _, log) = setup("");
    assert!(e.list.is_empty());
    assert_eq!(e.active_actuator(), None);
    assert_eq!(log, ["INFO: configure-extruder: no extuder section found\n"]);
    let (_, _, log) = setup("[extruder]\nhotend.enable = true\n");
    assert_eq!(log, ["INFO: configure-extruder: NOTE: One extruder configured and enabled\n"]);
    let (e, _, log) = setup("[extruder]\nfar.enable = true\nfar.tool_id = 5\n");
    assert!(e.list.is_empty());
    assert_eq!(log, ["ERROR: Extruder motor has not been defined in Robot (delta and/or epsilon)\n"]);
}

#[test]
fn tool_change_selects_and_returns_offsets() {
    let (mut e, _, _) = setup(TWO);
    assert_eq!(e.tool_change(0), None, "already selected");
    assert_eq!(e.tool_change(1), Some(1));
    assert!(!e.list[0].selected, "others deselected before the wait");
    assert_eq!(e.select(1), [25.0, -2.0, 0.0]);
    assert_eq!(e.active_actuator(), Some(4));
    assert_eq!(e.tool_change(7), None);
    assert_eq!(e.active_actuator(), None, "unknown tool deselects everything");
}

#[test]
fn m114_text() {
    let (mut e, _, _) = setup(TWO);
    let milestone = [0.0, 0.0, 0.0, 12.5, 4.0];
    let actuators = [0.0, 0.0, 0.0, 12.25, 2.0];
    assert_eq!(e.position_from(&milestone, &actuators, 0), " E:12.5000 ");
    assert_eq!(e.position_from(&milestone, &actuators, 1), " E:12.2500 ");
    assert_eq!(e.position_from(&milestone, &actuators, 3), " E:12.2500 ");
    assert_eq!(e.position_from(&milestone, &actuators, 2), "");
    e.tool_change(1);
    e.select(1);
    // Volumetric: the realtime value is divided by the E scale.
    assert_eq!(e.position_from(&milestone, &actuators, 1), format!(" E:{:.4} ", 2.0_f32 / 0.415_752_4));
    assert_eq!(e.position_from(&milestone, &actuators, 0), " E:4.0000 ");
}

#[test]
fn mcode_texts() {
    let (mut e, mut m, _) = setup(TWO);
    assert_eq!(mcode(&mut e, &mut m, "M92"), (true, "E:140.000000 ".into(), true));
    assert_eq!(mcode(&mut e, &mut m, "M92 E99 P1"), (true, "E:99.000000 ".into(), true));
    assert!((m.steps_per_mm()[4] - 99.0).abs() < 1e-9);
    assert_eq!(mcode(&mut e, &mut m, "M200"), (true, "Volumetric extrusion is disabled\n".into(), false));
    assert_eq!(mcode(&mut e, &mut m, "M200 P1"), (true, "Filament Diameter: 1.750000\n".into(), false));
    assert_eq!(mcode(&mut e, &mut m, "M203"), (true, "E:50.000000 V:0.000000".into(), true));
    assert!(mcode(&mut e, &mut m, "M203 V12 P1").0);
    assert!((e.list[1].max_volumetric_rate - 12.0).abs() < 1e-6);
    assert_eq!(mcode(&mut e, &mut m, "M207 S4 F1200 Z0.5 Q600").1, "");
    assert!((e.list[0].retract_feedrate - 20.0).abs() < 1e-6);
    assert!((e.list[0].retract_zlift_feedrate - 10.0).abs() < 1e-6);
    assert_eq!(mcode(&mut e, &mut m, "M208 S0.5 F600"), (true, String::new(), false));
    assert_eq!(mcode(&mut e, &mut m, "M204 E500"), (true, String::new(), false));
    assert_eq!(m.settings_report().actuator_acceleration[3], Some(500.0));
    assert!(!mcode(&mut e, &mut m, "M204 S500").0, "M204 without E is not the extruder's");
    assert_eq!(mcode(&mut e, &mut m, "M221"), (true, "Flow rate at 100.00 %\n".into(), false));
    mcode(&mut e, &mut m, "M221 S95");
    assert_eq!(mcode(&mut e, &mut m, "M221").1, "Flow rate at  95.00 %\n");
    assert!(!mcode(&mut e, &mut m, "M92 P5").0);
}

#[test]
fn m500_lines() {
    let (mut e, mut m, _) = setup(TWO);
    mcode(&mut e, &mut m, "M203 V7 P1");
    let (handled, text, _) = mcode(&mut e, &mut m, "M500");
    assert!(handled);
    let expected = ";E Steps per mm:\nM92 E140.0000 P0\n\
;E Filament diameter:\nM200 D0.0000 P0\n\
;E retract length, feedrate:\nM207 S3.0000 F2700.0000 Z0.0000 Q6000.0000 P0\n\
;E retract recover length, feedrate:\nM208 S0.0000 F1800.0000 P0\n\
;E acceleration mm/sec/sec:\nM204 E-1.0000 P0\n\
;E max feed rate mm/sec:\nM203 E50.0000 P0\n\
;E Steps per mm:\nM92 E150.0000 P1\n\
;E Filament diameter:\nM200 D1.7500 P1\n\
;E retract length, feedrate:\nM207 S3.0000 F2700.0000 Z0.0000 Q6000.0000 P1\n\
;E retract recover length, feedrate:\nM208 S0.0000 F1800.0000 P1\n\
;E acceleration mm/sec/sec:\nM204 E-1.0000 P1\n\
;E max feed rate mm/sec:\nM203 E500.0000 P1\n\
;E max volumetric rate mm^3/sec:\nM203 V7.0000 P1\n";
    assert_eq!(text, expected);
}

#[test]
fn volumetric_and_flow_scale_the_axis() {
    let (mut e, mut m, _) = setup(TWO);
    mcode(&mut e, &mut m, "M200 D2");
    let v = 1.0 / std::f32::consts::PI;
    assert!((e.list[0].e_scale() - v).abs() < 1e-6);
    mcode(&mut e, &mut m, "M221 S50");
    assert!((e.list[0].e_scale() - v * 0.5).abs() < 1e-6);
    mcode(&mut e, &mut m, "M200 D0");
    assert!((e.list[0].e_scale() - 0.5).abs() < 1e-6);
}

#[test]
fn rate_factor_limits_volumetric_speed() {
    let (mut e, mut m, _) = setup(TWO);
    assert!((e.rate_factor(10.0, 2.0) - 1.0).abs() < 1e-6, "no limit");
    e.tool_change(1);
    e.select(1);
    mcode(&mut e, &mut m, "M203 V10");
    assert!((e.rate_factor(10.0, 2.0) - 0.5).abs() < 1e-6);
    assert!((e.rate_factor(2.0, 2.0) - 1.0).abs() < 1e-6);
}

#[test]
fn firmware_retract_plans() {
    let (mut e, mut m, _) = setup(TWO);
    mcode(&mut e, &mut m, "M207 S2 F1800 Z0.4 Q1200");
    mcode(&mut e, &mut m, "M208 S0.5 F600");
    let x = &mut e.list[0];
    assert_eq!(x.retract(11), RetractMoves::None, "G11 before G10");
    assert_eq!(
        x.retract(10),
        RetractMoves::Retract { motor: 3, e: -2.0, e_rate: 30.0, z: f64::from(0.4_f32), z_rate: 20.0 }
    );
    assert_eq!(x.retract(10), RetractMoves::None, "duplicate G10");
    assert!(e.note_move(&gcode("G1 Z5")));
    assert!(e.note_move(&gcode("G92 E0")));
    assert!(!e.note_move(&gcode("G1 X5")));
    let x = &mut e.list[0];
    assert_eq!(
        x.retract(11),
        RetractMoves::Unretract { motor: 3, e: 2.5, e_rate: 10.0, z: 0.0, z_rate: 20.0, restore: true }
    );
    assert!(!e.note_move(&gcode("G1 Z5")), "not retracted any more");
}

#[test]
fn g10_l1_sets_tool_offsets() {
    let (mut e, _, _) = setup(TWO);
    assert_eq!(e.set_tool_offset(&gcode("G10 L1 P2 X3 Z1")), (true, None), "tool 1 is not selected");
    assert_eq!(e.list[1].offset, [3.0, -2.0, 1.0]);
    assert_eq!(e.set_tool_offset(&gcode("G10 L1 P1 Y4")), (true, Some([1.0, 4.0, 0.0])));
    assert_eq!(e.set_tool_offset(&gcode("G10 L1 P9 Y4")), (false, None));
}
