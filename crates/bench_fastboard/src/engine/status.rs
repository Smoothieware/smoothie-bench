//! Instant queries: `?` (`Robot::get_query_string`), `$I` (the `$G` text) and `$S` (switch states). They are
//! answered whenever the command side is waiting or between lines, like `handle_query` in the firmware.
use super::Board;
use crate::console::line::QueryKind;
use crate::modules;
use std::fmt::Write as _;

/// Answers every pending query.
pub fn answer_queries(b: &mut Board) {
    while let Some((console, kind, line)) = b.queries.pop_front() {
        let text = match kind {
            QueryKind::Status => query_string(b),
            QueryKind::Info => crate::robot::report::gcode_state(b),
            QueryKind::Switches => modules::switch_states(b, line.get(2..).unwrap_or("")),
        };
        if let Some(c) = b.consoles.get(&console) {
            c.output.send(text.into_bytes());
        }
    }
}

/// `<State|MPos:..|WPos:..|F:..[|S:..][|L:..][|T:..][|SD:..]>\n`.
pub fn query_string(b: &Board) -> String {
    let feed_hold = b.motion.feed_hold();
    let homing = modules::is_homing(b);
    let (state, running) = if b.halted {
        ("Alarm", false)
    } else if homing {
        ("Home", true)
    } else if feed_hold {
        ("Hold", false)
    } else if b.motion.is_idle() {
        ("Idle", false)
    } else {
        ("Run", true)
    };
    let r = &b.robot;
    let mut s = format!("<{state}");
    let motors = b.motion.axis_count();
    let fro = 6000.0 / r.seconds_per_minute;
    if running || feed_hold {
        let mpos = b.realtime_xyz();
        let _ =
            write!(s, "|MPos:{:.4},{:.4},{:.4}", r.from_mm(mpos[0]), r.from_mm(mpos[1]), r.from_mm(mpos[2]));
        let actuators = b.motion.executed_actuator_position();
        for value in actuators.iter().take(motors).skip(3) {
            let _ = write!(s, ",{:.4}", *value as f32);
        }
        let w = r.mcs_to_wcs(mpos);
        let _ = write!(s, "|WPos:{:.4},{:.4},{:.4}", r.from_mm(w[0]), r.from_mm(w[1]), r.from_mm(w[2]));
        let fr = r.from_mm(b.motion.current_speed_mm_s() as f32 * 60.0);
        let _ = write!(s, "|F:{fr:.1},{:.1},{fro:.1}", r.from_mm(crate::robot::report::modal_feed_rate(b)));
        let _ = write!(s, "|S:{:.4}", r.s_value);
        if let Some(power) = modules::laser_power(b) {
            let _ = write!(s, "|L:{power:.4}");
        }
    } else {
        let mpos = b.machine_xyz();
        let _ =
            write!(s, "|MPos:{:.4},{:.4},{:.4}", r.from_mm(mpos[0]), r.from_mm(mpos[1]), r.from_mm(mpos[2]));
        for value in b.motion.milestone().iter().take(motors).skip(3) {
            let _ = write!(s, ",{:.4}", *value as f32);
        }
        let w = r.mcs_to_wcs(mpos);
        let _ = write!(s, "|WPos:{:.4},{:.4},{:.4}", r.from_mm(w[0]), r.from_mm(w[1]), r.from_mm(w[2]));
        let _ = write!(s, "|F:{:.1},{fro:.1}", r.from_mm(crate::robot::report::modal_feed_rate(b)));
        if b.modules.laser.is_none() {
            let _ = write!(s, "|S:{:.2}", r.s_value);
        }
    }
    s.push_str(&modules::status_fields(b));
    if let Some((elapsed, percent)) = b.player.progress(b.io.now_us) {
        let _ = write!(s, "|SD:{elapsed},{percent}");
    }
    s.push_str(">\n");
    s
}
