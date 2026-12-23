//! Laser tests: configuration, power per piece, M221 and `fire` texts (from `Laser.cpp`).
use super::Laser;
use crate::cfg::Cfg;
use crate::channel::Channel;
use crate::engine::io::{Io, PwmTable};
use crate::gcode::{Gcode, GcodeProcessor};
use crate::motion::{MotionOutput, MovePiece};
use crate::pins::PinTable;
use crate::robot::TagInfo;

/// An `Io` on an unconnected record socket (the runtime must outlive it).
struct Rig {
    io: Io,
    _rt: tokio::runtime::Runtime,
}

fn make_rig(cfg: &Cfg) -> Rig {
    let rt = tokio::runtime::Builder::new_current_thread().enable_io().build().expect("runtime");
    let io = {
        let _guard = rt.enter();
        let (ours, theirs) = tokio::net::UnixDatagram::pair().expect("socket pair");
        std::mem::forget(theirs);
        let channel = Channel::new(ours, 0, String::new());
        Io { now_us: 0, channel, pins: PinTable::default(), pwm: PwmTable::from_config(cfg), started: false }
    };
    Rig { io, _rt: rt }
}

const BASE: &str = "[pwm1]\nfrequency = 5000\n[laser]\nenable = true\npwm_pin = PWM1_1\n";

fn setup(extra: &str) -> (Rig, Option<Laser>, Vec<String>) {
    let cfg = Cfg::parse(format!("{BASE}{extra}").as_bytes());
    let mut rig = make_rig(&cfg);
    let mut log = Vec::new();
    let laser = Laser::configure(&cfg, &mut rig.io, &mut log);
    (rig, laser, log)
}

fn piece(ratio: (f32, f32)) -> MotionOutput {
    MotionOutput::Piece {
        start_us: 0,
        piece: MovePiece { continuing_feed: 0, duration_us: 1000, shape: 1.0, deltas: [10, 0, 0, 0, 0, 0] },
        tag: 1,
        speed_ratio: ratio,
    }
}

/// The tag of a queued G1 block, in the `Option` form the laser API takes.
#[allow(clippy::unnecessary_wraps)]
fn g1(s_value: f32) -> Option<TagInfo> {
    Some(TagInfo { s_value, seek: false })
}

fn gcode(line: &str) -> Gcode {
    GcodeProcessor::new().parse(line).expect("parse").remove(0)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn configuration_and_boot_log() {
    let (rig, laser, log) = setup("");
    let laser = laser.expect("laser");
    assert_eq!(
        log,
        [
            "DEBUG: configure laser\n",
            "INFO: configure-laser: setting proportional power frequency to 5000Hz\n"
        ]
    );
    assert!(close(laser.default_power(), 0.8));
    assert_eq!(laser.us_per_tick, 200);
    assert!(close(laser.current_power(), 0.0));
    assert!(rig.io.pwm.allocated[0]);

    let cfg = Cfg::parse(b"[laser]\nenable = true\npwm_pin = PWM1_1\n");
    let mut rig = make_rig(&cfg);
    let mut log = Vec::new();
    assert!(Laser::configure(&cfg, &mut rig.io, &mut log).is_none(), "no [pwm1] timer: invalid pin");
    assert_eq!(
        log,
        [
            "DEBUG: configure laser\n",
            "ERROR: laser-config: Specified pin is not a valid PWM pin.\n",
            "INFO: No laser configured\n"
        ]
    );
    let (_, laser, log) = setup("enable = false\n");
    assert!(laser.is_none());
    assert_eq!(log, ["DEBUG: configure laser\n", "INFO: No laser configured\n"]);
}

#[test]
fn inverted_pwm_and_ttl() {
    let (rig, laser, _) = setup("inverted_pwm = true\nttl_pin = PB2!\n");
    let laser = laser.expect("laser");
    assert!(close(rig.io.pwm.duty[0], 1.0), "inverted off level is full duty");
    assert!(close(laser.current_power(), 0.0));
    let ttl = laser.ttl_pin().expect("ttl");
    assert!(rig.io.pins.level(ttl.index), "TTL allocated off (inverted: electrical high)");
}

#[test]
fn power_follows_pieces() {
    let (mut rig, laser, _) =
        setup("proportional_power_frequency = 20000\nminimum_power = 0.1\nmaximum_power = 0.9\n");
    let mut laser = laser.expect("laser");
    assert_eq!(laser.us_per_tick, 200, "min(20 kHz, PWM 5 kHz)");
    let io = &mut rig.io;
    // S0.5, mean ratio 0.5: power 0.25, mapped (0.9 - 0.1) * 0.25 + 0.1 = 0.3.
    laser.motion(io, &piece((0.25, 0.75)), g1(0.5), false, false);
    assert!(close(io.pwm.duty[0], 0.3));
    assert!(close(laser.current_power(), 30.0));
    // Full speed, S1: maximum power.
    laser.motion(io, &piece((1.0, 1.0)), g1(1.0), false, false);
    assert!(close(io.pwm.duty[0], 0.9));
    // G0 piece and unknown tag: off (duty 0, below minimum power).
    laser.motion(io, &piece((1.0, 1.0)), Some(TagInfo { s_value: 1.0, seek: true }), false, false);
    assert!(close(io.pwm.duty[0], 0.0));
    laser.motion(io, &piece((1.0, 1.0)), g1(1.0), false, false);
    laser.motion(io, &piece((1.0, 1.0)), None, false, false);
    assert!(close(io.pwm.duty[0], 0.0));
    // Feed hold turns it off.
    laser.motion(io, &piece((1.0, 1.0)), g1(1.0), true, false);
    assert!(close(io.pwm.duty[0], 0.0));
    // The last block finishing turns it off; a block finishing with more queued keeps it.
    laser.motion(io, &piece((1.0, 1.0)), g1(1.0), false, false);
    laser.motion(io, &MotionOutput::BlockFinished { at_us: 5, tag: 1 }, None, false, false);
    assert!(close(io.pwm.duty[0], 0.9));
    laser.motion(io, &MotionOutput::BlockFinished { at_us: 5, tag: 1 }, None, false, true);
    assert!(close(io.pwm.duty[0], 0.0));
}

#[test]
fn s_value_fixed_point_and_scales() {
    let (mut rig, laser, _) = setup("maximum_s_value = 2\nproportional_power = false\n");
    let mut laser = laser.expect("laser");
    assert!(laser.disable_auto_power);
    // maximum_s_value 2: S1 is half power; no proportional power so the ratio is ignored.
    laser.motion(&mut rig.io, &piece((0.1, 0.1)), g1(1.0), false, false);
    assert!(close(rig.io.pwm.duty[0], 0.5));
    // S2.0 wraps to 0 in the 12-bit 1.11 field.
    laser.motion(&mut rig.io, &piece((1.0, 1.0)), g1(2.0), false, false);
    assert!(close(rig.io.pwm.duty[0], 0.0));
    // M221 S50 halves the power.
    assert_eq!(laser.m221(&mut rig.io, &gcode("M221 S50")), "");
    laser.motion(&mut rig.io, &piece((1.0, 1.0)), g1(1.0), false, false);
    assert!(close(rig.io.pwm.duty[0], 0.25));
}

#[test]
fn m221_texts() {
    let (mut rig, laser, _) = setup("");
    let mut laser = laser.expect("laser");
    assert_eq!(
        laser.m221(&mut rig.io, &gcode("M221")),
        "Laser power: 100.00 %, disable auto power: 0, PWM frequency: 5000 Hz\n"
    );
    laser.m221(&mut rig.io, &gcode("M221 S7.5 P1 R2000"));
    assert_eq!(
        laser.m221(&mut rig.io, &gcode("M221")),
        "Laser power:   7.50 %, disable auto power: 1, PWM frequency: 2000 Hz\n"
    );
}

#[test]
fn fire_texts_and_timing() {
    let (mut rig, laser, _) = setup("");
    let mut laser = laser.expect("laser");
    let io = &mut rig.io;
    assert_eq!(laser.fire(io, ""), ("Usage: fire power% [durationms]|off|status\n".into(), None));
    assert_eq!(laser.fire(io, "-5"), ("Usage: fire power% [durationms]|off|status\n".into(), None));
    assert_eq!(laser.fire(io, "status"), ("laser manual state: off\n".into(), None));
    let (text, wait) = laser.fire(io, "150");
    assert_eq!(
        text,
        "WARNING: Firing laser at 100.00% power, entering manual mode use fire off to return to auto mode\n"
    );
    assert_eq!(wait, None);
    assert!(close(io.pwm.duty[0], 1.0));
    assert_eq!(laser.fire(io, "status").0, "laser manual state: on\n");
    // Manual mode ignores motion.
    laser.motion(io, &piece((1.0, 1.0)), None, false, true);
    assert!(close(io.pwm.duty[0], 1.0));
    assert_eq!(laser.fire(io, "off"), ("turning laser off and returning to auto mode\n".into(), None));
    assert!(!laser.manual_fire);
    assert!(close(io.pwm.duty[0], 0.0));
    assert_eq!(laser.fire(io, "50 0"), ("WARNING: Minimal duration is 200 us, not firing\n".into(), None));
    let (text, wait) = laser.fire(io, "12.345 250");
    assert_eq!(
        text,
        "WARNING: Firing laser at 12.35% power, for 250 ms, use fire off to stop test fire earlier\n"
    );
    assert_eq!(wait, Some(250_000));
    assert!(close(io.pwm.duty[0], 0.12345));
    io.now_us = 249_999;
    laser.expire(io);
    assert!(laser.manual_fire);
    io.now_us = 250_000;
    laser.expire(io);
    assert!(!laser.manual_fire);
    assert!(close(io.pwm.duty[0], 0.0));
}

#[test]
fn halt_turns_off() {
    let (mut rig, laser, _) = setup("");
    let mut laser = laser.expect("laser");
    laser.fire(&mut rig.io, "40");
    laser.halt(&mut rig.io);
    assert!(!laser.manual_fire);
    assert!(close(rig.io.pwm.duty[0], 0.0));
    assert!(close(laser.current_power(), 0.0));
}
