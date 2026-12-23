//! Robot report texts: M114 variants (`print_position`), `$G`/`$I`/`get state`, `$#`/`get wcs`, `get pos`,
//! M115 and the Robot part of M500/M503.
use super::mcodes::axis_letter;
use super::{Robot, MAX_WCS};
use crate::cfmt;
use crate::engine::Board;
use crate::modules;
use std::fmt::Write as _;

/// `print_position(subcode, ignore_extruders)` without the extruder module's ` E:` part.
pub fn position(b: &Board, subcode: u16, ignore_extruders: bool) -> String {
    let r = &b.robot;
    let mp = b.machine_xyz();
    let mut s = match subcode {
        0 => {
            let w = r.mcs_to_wcs(mp);
            format!("C: X:{:.4} Y:{:.4} Z:{:.4}", r.from_mm(w[0]), r.from_mm(w[1]), r.from_mm(w[2]))
        }
        4 => format!("MP: X:{:.4} Y:{:.4} Z:{:.4}", mp[0], mp[1], mp[2]),
        5 => {
            // compensated_machine_position: the target after the leveling transform.
            let c = b.motion.compensated_xyz();
            format!("CMP: X:{:.4} Y:{:.4} Z:{:.4}", c[0], c[1], c[2])
        }
        1 => {
            let w = r.mcs_to_wcs(b.realtime_xyz());
            format!("WCS: X:{:.4} Y:{:.4} Z:{:.4}", r.from_mm(w[0]), r.from_mm(w[1]), r.from_mm(w[2]))
        }
        2 => {
            let m = b.realtime_xyz();
            format!("MCS: X:{:.4} Y:{:.4} Z:{:.4}", m[0], m[1], m[2])
        }
        3 => {
            let a = b.motion.executed_actuator_position();
            format!("APOS: X:{:.4} Y:{:.4} Z:{:.4}", a[0] as f32, a[1] as f32, a[2] as f32)
        }
        _ => String::new(),
    };
    let report = b.motion.settings_report();
    let milestone = b.motion.milestone();
    let actuators = b.motion.executed_actuator_position();
    for i in 3..b.motion.axis_count() {
        if ignore_extruders && report.is_extruder.get(i).copied().unwrap_or(false) {
            continue;
        }
        let value = match subcode {
            4 => milestone[i] as f32,
            2 | 3 => actuators[i] as f32,
            _ => continue,
        };
        let _ = write!(s, " {}:{value:.4}", axis_letter(i));
    }
    s
}

/// `[GC:G0 G54 G17 G21 G90 G94 M0 M5 M9 T0 F4000.0000 S0.0000]\n`.
pub fn gcode_state(b: &Board) -> String {
    let r = &b.robot;
    let plane = match r.plane {
        crate::motion::ArcPlane::Xy => 17,
        crate::motion::ArcPlane::Zx => 18,
        crate::motion::ArcPlane::Yz => 19,
    };
    format!(
        "[GC:G{} {} G{plane} G{} G{} G94 M0 M{} M9 T0 F{:.4} S{:.4}]\n",
        b.gcode.modal_motion(),
        Robot::wcs_name(r.wcs),
        if r.inch_mode { 20 } else { 21 },
        if r.absolute { 90 } else { 91 },
        if modules::spindle_on(b) { '3' } else { '5' },
        r.from_mm(modal_feed_rate(b)),
        r.s_value
    )
}

/// `Robot::get_feed_rate()`: the seek rate while the modal motion is G0, else the feed rate (mm/min).
pub fn modal_feed_rate(b: &Board) -> f32 {
    if b.gcode.modal_motion() == 0 {
        b.robot.seek_rate
    } else {
        b.robot.feed_rate
    }
}

/// `$#` (`verbose`: `$# -v`, `get wcs`).
pub fn wcs_dump(b: &Board, verbose: bool) -> String {
    let r = &b.robot;
    let mut s = String::new();
    let triple =
        |v: [f32; 3]| format!("{:.4},{:.4},{:.4}", r.from_mm(v[0]), r.from_mm(v[1]), r.from_mm(v[2]));
    if verbose {
        let _ = writeln!(s, "[current WCS: {}]", Robot::wcs_name(r.wcs));
    }
    for i in 0..MAX_WCS {
        let _ = writeln!(s, "[{}:{}]", Robot::wcs_name(i), triple(r.wcs_offsets[i]));
    }
    let _ = writeln!(s, "[G28:{}]", triple([0.0; 3]));
    s.push_str("[G30:0.0000,0.0000,0.0000]\n");
    let _ = writeln!(s, "[G92:{}]", triple(r.g92));
    if verbose {
        let _ = writeln!(s, "[Tool Offset:{}]", triple(r.tool_offset));
    } else {
        let _ = writeln!(s, "[TLO:{:.4}]", r.from_mm(r.tool_offset[2]));
    }
    let (p, ok) = r.last_probe;
    let _ = writeln!(s, "[PRB:{}:{}]", triple(p), u8::from(ok));
    s
}

/// `get pos`.
pub fn get_pos(b: &Board) -> String {
    let mut s = format!("last {}\n", position(b, 0, false));
    let _ = writeln!(s, "realtime {}", position(b, 1, false));
    for sub in 2..=5 {
        s.push_str(&position(b, sub, false));
        s.push('\n');
    }
    s.push_str("RAW:");
    let steps = b.motion.raw_steps();
    for value in steps.iter().take(b.motion.axis_count()) {
        let _ = write!(s, " {value:11}");
    }
    s.push('\n');
    s
}

/// The M115 line (bench host identity).
pub fn m115(b: &Board) -> String {
    format!(
        "FIRMWARE_NAME:Smoothieware2, FIRMWARE_URL:http%3A//smoothieware.org, X-SOURCE_CODE_URL:https://github.com/Smoothieware/SmoothieV2, FIRMWARE_VERSION:{}, PROTOCOL_VERSION:1.0, X-FIRMWARE_BUILD_DATE:{}, X-SYSTEM_CLOCK:0MHz, X-AXES:{}, X-PAXIS:3, X-GRBL_MODE:{}, X-ARCS:1\n",
        crate::engine::shell::VERSION,
        crate::engine::shell::BUILD_DATE,
        crate::motion::MAX_ACTUATORS,
        u8::from(b.grbl)
    )
}

/// The Robot's M500 / M500.3 text.
#[allow(clippy::many_single_char_names, clippy::float_cmp)] // firmware names; exact-zero tests as in Robot.cpp
pub fn m500(b: &Board, subcode: u16) -> String {
    let r = &b.robot;
    let report = b.motion.settings_report();
    let n = b.motion.axis_count();
    let is_e = |i: usize| report.is_extruder.get(i).copied().unwrap_or(false);
    let mut s = String::from(";Steps per unit:\nM92 ");
    for i in (0..n).filter(|i| !is_e(*i)) {
        let _ = write!(s, "{}{:.5} ", axis_letter(i), report.steps_per_mm[i] as f32);
    }
    let _ = write!(s, "\n;Acceleration mm/sec/sec:\nM204 S{:.5} ", report.acceleration as f32);
    for i in (0..n).filter(|i| !is_e(*i)) {
        if let Some(a) = report.actuator_acceleration[i] {
            let _ = write!(s, "{}{:.5} ", axis_letter(i), a as f32);
        }
    }
    let (xy, z, min) = report.junction;
    let _ = writeln!(s,
        "\n;X- Junction Deviation, Z- Z junction deviation, S - Minimum Planner speed mm/sec:\nM205 X{:.5} Z{:.5} S{:.5}",
        xy as f32, z as f32, min as f32
    );
    let ms = report.axis_max_speed;
    let _ = write!(s,
        ";Max cartesian feedrates in mm/sec, S - Seek rate, P - overall max speed:\nM203 X{:.5} Y{:.5} Z{:.5} S{:.5}",
        ms[0] as f32,
        ms[1] as f32,
        ms[2] as f32,
        r.seek_rate / 60.0
    );
    if report.max_speed > 0.1 {
        let _ = writeln!(s, " P{:.5}", report.max_speed as f32);
    } else {
        s.push('\n');
    }
    s.push_str(";Max actuator feedrates in mm/sec:\nM203.1 ");
    for i in (0..n).filter(|i| !is_e(*i)) {
        let _ = write!(s, "{}{:.5} ", axis_letter(i), report.actuator_max_rate[i] as f32);
    }
    s.push('\n');
    if !report.arm_options.is_empty() {
        s.push_str(";NOTE it is recommended to change this in config.ini once values are confirmed\n");
        s.push_str(";Optional arm solution specific settings:\nM665");
        for (letter, value) in &report.arm_options {
            let _ = write!(s, " {letter}{:.4}", *value as f32);
        }
        s.push('\n');
    }
    if subcode == 3 {
        let _ = writeln!(
            s,
            ";Temporary settings S - delta segs/sec, U - mm/line segment:\nM665 S{:.5} U{:.5}",
            report.delta_segments_per_second as f32, report.mm_per_line_segment as f32
        );
    }
    if r.save_wcs {
        s.push_str(";WCS settings\n");
        let _ = writeln!(s, "{}", Robot::wcs_name(r.wcs));
        for (i, o) in r.wcs_offsets.iter().enumerate() {
            if *o != [0.0; 3] {
                let _ = writeln!(
                    s,
                    "G10 L2 P{} X{} Y{} Z{} ; {}",
                    i + 1,
                    cfmt::f(o[0]),
                    cfmt::f(o[1]),
                    cfmt::f(o[2]),
                    Robot::wcs_name(i)
                );
            }
        }
    } else {
        s.push_str(";WCS settings are not saved\n");
    }
    if r.save_g92 && r.g92 != [0.0; 3] {
        let _ = writeln!(s, "G92.3 X{} Y{} Z{}", cfmt::f(r.g92[0]), cfmt::f(r.g92[1]), cfmt::f(r.g92[2]));
    }
    let p = r.park;
    if p[0] != 0.0 || p[1] != 0.0 || (!p[2].is_nan() && p[2] != 0.0) {
        let _ = write!(s, ";predefined park position:\nG28.1 X{:.4} Y{:.4}", p[0], p[1]);
        if !p[2].is_nan() {
            let _ = write!(s, " Z{:.4}", p[2]);
        }
        s.push('\n');
    }
    let sp = r.saved_position;
    if r.nist_g30 && b.grbl && !sp[0].is_nan() && !sp[1].is_nan() {
        let _ = write!(s, ";predefined saved position:\nG30.1 X{:.4} Y{:.4}", sp[0], sp[1]);
        if !sp[2].is_nan() {
            let _ = write!(s, " Z{:.4}", sp[2]);
        }
        s.push('\n');
    }
    s
}
