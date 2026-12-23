//! Temperature module tests: configuration, console texts, the heating curve, M109's end condition, runaway
//! faults and halt.
use super::control::{Drive, UNDEFINED};
use super::{gcode, Temperatures};
use crate::cfg::Cfg;
use crate::channel::Channel;
use crate::engine::io::{Io, PwmTable};
use crate::pins::{PinSpec, PinTable};

const THERMAL: &str = "[simulated thermal]\nhotend.heater_pin = PE0\nhotend.sensor_channel = ADC1_1\nhotend.active_level = true\n\
hotend.ambient_c = 20\nhotend.time_constant_seconds = 60\nhotend.full_power_rise_c = 300\nhotend.initial_c = 20\n\
hotend.reference_ohms = 100000\nhotend.reference_c = 25\nhotend.beta_kelvin = 4066\nhotend.parallel_ohms = 0\nhotend.pullup_ohms = 4700\n";

struct Rig {
    _rt: tokio::runtime::Runtime,
    _peer: tokio::net::UnixDatagram,
    io: Io,
    t: Temperatures,
    log: Vec<String>,
}

fn rig(config: &str) -> Rig {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let cfg = Cfg::parse(config.as_bytes());
    let (io, peer) = {
        let _guard = rt.enter();
        let (ours, peer) = tokio::net::UnixDatagram::pair().unwrap();
        let io = Io {
            now_us: 0,
            channel: Channel::new(ours, 1, "test".into()),
            pins: PinTable::default(),
            pwm: PwmTable::from_config(&cfg),
            started: false,
        };
        (io, peer)
    };
    let mut io = io;
    let mut log = Vec::new();
    let t = Temperatures::configure(&cfg, &mut io, &mut log);
    Rig { _rt: rt, _peer: peer, io, t, log }
}

impl Rig {
    /// Runs ticks until `until_us`; returns the fault texts.
    fn run(&mut self, until_us: u64) -> Vec<String> {
        let mut faults = Vec::new();
        while let Some(next) = self.t.next_tick_us(self.io.now_us).filter(|n| *n <= until_us) {
            assert!(next > self.io.now_us || self.io.now_us == 0, "tick does not advance");
            self.io.now_us = next;
            faults.extend(self.t.run_due(&mut self.io, !faults.is_empty()));
        }
        self.io.now_us = until_us;
        faults
    }

    fn set(&mut self, index: usize, value: f32) {
        self.t.change(index, &mut self.io, |c| c.set_desired(value));
    }
}

fn hotend_bed() -> String {
    "[temperature control]\nhotend.enable = true\nbed.enable = true\nchamber.enable = true\nchamber.thermistor_pin = ADC1_4\n".into()
}

#[test]
fn configures_prime_defaults() {
    let r = rig(&hotend_bed());
    let names: Vec<_> =
        r.t.controls
            .iter()
            .map(|c| (c.name.as_str(), c.designator.as_str(), c.tool_id, c.set_m_code, c.set_and_wait_m_code))
            .collect();
    // Name order; the chamber has no default id (255 becomes 253 - count, after the M-code defaults saw 255) and no heater.
    assert_eq!(
        names,
        vec![("bed", "B", 254, 140, 190), ("chamber", "?", 252, 140, 190), ("hotend", "T", 0, 104, 109)]
    );
    assert!(r.t.controls[1].readonly() && !r.t.controls[0].readonly());
    assert!(r.t.controls[2].active && r.t.controls[1].active);
    assert_eq!(r.t.controls[2].heater.as_ref().unwrap().spec, PinSpec::parse("PE0").unwrap());
    assert!(r.log.contains(
        &"INFO: configure-temperature control: NOTE: 3 TemperatureControl(s) configured and enabled\n"
            .to_owned()
    ));
    assert!(r.log.contains(&"INFO: no simulation.ini; no synthetic heaters\n".to_owned()));
    assert!((r.t.controls[2].i - 0.3 * 0.05).abs() < 1e-7 && (r.t.controls[2].d - 200.0 / 0.05).abs() < 1e-2);
    assert!((r.t.controls[2].i_max - 255.0).abs() < f32::EPSILON);
}

#[test]
fn configuration_errors() {
    let r = rig("[temperature control]\nhotend.enable = true\nhotend.heater_pin = PZ9\nbed.enable = true\nbed.thermistor_pin = ADC1_9\n");
    assert!(r.log.contains(&"ERROR: configure-temperature: hotend heater pin is invalid PZ9\n".to_owned()));
    assert!(r
        .log
        .contains(&"ERROR: config-thermistor: Thermistor ADC channel is invalid: ADC1_9\n".to_owned()));
    assert!(r
        .log
        .contains(&"ERROR: configure-temperature: bed sensor thermistor failed to configure\n".to_owned()));
    assert!(r.log.contains(
        &"INFO: configure-temperature control: failed to configure temperature control bed\n".to_owned()
    ));
    assert_eq!(r.t.controls.len(), 1);
    assert!(r.t.controls[0].readonly());
    let none = rig("[general]\ngrbl_mode = false\n");
    assert_eq!(none.log[0], "INFO: configure-temperature control: no section found\n");
    assert_eq!(none.t.next_tick_us(0), None);
}

#[test]
fn m105_and_reports() {
    let mut r = rig(&hotend_bed());
    r.run(100_000);
    let line: String = r.t.controls.iter().map(gcode::m105_fragment).collect();
    // Host constant ADC 3900/4095 through the default beta 4066 thermistor: 26.4 °C.
    assert_eq!(line, "B:26.4 /0.0 @0 ?:26.4 /0.0 @0 T:26.4 /0.0 @0 ");
    assert_eq!(r.t.status_fields(), "|B:26.4,0.0|?:26.4,0.0|T:26.4,0.0");
    let temp = gcode::get_temp(&r.t, "");
    assert!(temp.starts_with("bed: B (254) temp: 26.3"), "{temp}");
    assert!(temp.ends_with("/0.000000 @0\nchip temp: inf\n"), "{temp}");
    assert_eq!(gcode::get_temp(&r.t, "nozzle"), "nozzle is not a known temperature control");
    assert_eq!(
        gcode::m301_report(&r.t.controls[2]),
        "T(S0): PonM: 0 P: 10.000000 I: 0.300000 D: 200.000000 X(I_max):255.000000 max pwm: 255 O:0\n"
    );
    assert_eq!(
        gcode::m500_text(&mut r.t.controls[2]),
        ";PID settings, i_max, max_pwm, PonM:\nM301 S0 P10.0000 I0.3000 D200.0000 X255.0000 Y255 Z0\n;Max temperature setting:\nM143 S0 P300.0000\n"
    );
    assert_eq!(gcode::f31(f32::INFINITY), "inf");
    assert!(!r.t.heaters_on());
    r.set(0, 60.0);
    assert!(r.t.heaters_on());
}

#[test]
fn heating_curve_rises_and_reaches_target() {
    // Bang-bang drives full power until the target, so the body temperature must rise monotonically until then
    // (PID's derivative-on-measurement legitimately backs off early and lets the body sag slightly).
    let mut r = rig(&format!(
        "[temperature control]\nhotend.enable = true\nhotend.bang_bang = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"
    ));
    assert!(
        r.log.iter().any(|l| l == "INFO: synthetic thermal feedback enabled for 1 channel(s)\n"),
        "{:?}",
        r.log
    );
    assert_eq!(r.t.declarations(), "C ADC1_1 PE0\n");
    assert_eq!(r.t.state_channels(), vec![(0, false)]);
    r.run(1_000_000);
    assert!((r.t.controls[0].last_reading - 20.0).abs() < 0.5, "{}", r.t.controls[0].last_reading);
    r.set(0, 200.0);
    let mut last = 0.0;
    let mut reached_at = None;
    for step in 1..=3000u64 {
        r.run(1_000_000 + step * 100_000);
        let body = r.t.model.as_ref().unwrap().channels[0].body_c;
        if reached_at.is_none() {
            assert!(body >= last - 1e-9, "body temperature fell while heating: {last} -> {body}");
            if r.t.controls[0].last_reading >= 200.0 {
                // M109's loop condition (`reading < target`) ends here.
                reached_at = Some(r.io.now_us);
            }
        }
        last = body;
    }
    let reached = reached_at.expect("never reached 200 C");
    // Full power heats 20 -> 200 of a 320 C asymptote with tau 60 s in about 49 s.
    assert!((40_000_000..120_000_000).contains(&(reached - 1_000_000)), "reached after {reached} us");
    let held = r.t.controls[0].last_reading;
    assert!((held - 200.0).abs() < 3.0, "bang-bang holds near target, got {held}");
    assert_eq!(r.t.state_channels().len(), 1);
    assert!(r.t.state_channels()[0].0 > 19_000);
    let wait = gcode::wait_line(&r.t.controls[0]);
    assert!(wait.starts_with("T:") && wait.contains(" /200.0 @"), "{wait}");
}

#[test]
fn runaway_timeout_and_mintemp_messages() {
    let mut r = rig("[temperature control]\nhotend.enable = true\nhotend.runaway_heating_timeout = 5\n");
    r.run(500_000);
    r.set(0, 200.0);
    let faults = r.run(10_000_000);
    assert_eq!(
        faults,
        vec!["ERROR: Temperature took too long to be reached on T, HALT asserted, TURN POWER OFF IMMEDIATELY - reset or M999 required\n".to_owned()]
    );
    let mut r = rig(&format!("[temperature control]\nhotend.enable = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"));
    r.run(500_000);
    r.set(0, 200.0);
    let json = r.t.model.as_mut().unwrap().command("fault ADC1_1 normal disconnected", 0.5);
    assert!(
        json.starts_with(
            "{\"synthetic\":true,\"ok\":true,\"healthy\":true,\"channels\":[{\"sensor_channel\":\"ADC1_1\""
        ),
        "{json}"
    );
    assert!(json.contains("\"adc\":4095") && json.contains("\"sensor_fault\":\"disconnected\""), "{json}");
    assert_eq!(r.t.model.as_mut().unwrap().command("bogus", 0.5), super::model::REJECTED);
    let faults = r.run(2_000_000);
    assert_eq!(
        faults,
        vec!["ERROR: MINTEMP or MAXTEMP triggered on T. Check your temperature sensors!\nHALT asserted - reset or M999 required\n".to_owned()]
    );
    assert!((r.t.controls[0].target - UNDEFINED).abs() < f32::EPSILON);
}

#[test]
fn runaway_delta_message() {
    let mut r = rig(&format!("[temperature control]\nhotend.enable = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"));
    r.set(0, 60.0);
    assert!(r.run(60_000_000).is_empty());
    r.t.model.as_mut().unwrap().command("fault ADC1_1 stuck_on normal", 60.0);
    let faults = r.run(200_000_000);
    assert_eq!(faults.len(), 1);
    let delta: f32 = faults[0]
        .strip_prefix("ERROR: Temperature runaway on T (delta temp ")
        .and_then(|t| t.split(')').next())
        .unwrap()
        .parse()
        .unwrap();
    // Out of the 20 C range for more than 5 one-second checks while the stuck heater climbs.
    assert!(delta > 20.0 && delta < 80.0, "{}", faults[0]);
    assert!(faults[0].ends_with(
        "), HALT asserted, TURN POWER OFF IMMEDIATELY - reset or M999 required\nWARNING: All mosfets have been turned off until HALT is cleared\n"
    ));
}

#[test]
fn halt_turns_heaters_off() {
    let mut r = rig(&format!("[temperature control]\nhotend.enable = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"));
    r.io.started = true;
    r.set(0, 200.0);
    r.run(1_000_000);
    let pin = PinSpec::parse("PE0").unwrap().index;
    assert!(r.io.pins.level(pin), "heater on while heating");
    assert!(r.t.controls[0].o > 0);
    for index in 0..r.t.controls.len() {
        r.t.change(index, &mut r.io, super::control::Control::on_halt);
    }
    let c = &r.t.controls[0];
    assert_eq!((c.o, c.heater.as_ref().unwrap().drive), (0, Drive::Level(false)));
    assert!((c.target - UNDEFINED).abs() < f32::EPSILON);
    assert!(!r.io.pins.level(pin));
    assert!(!r.t.heaters_on());
}

#[test]
fn sigma_delta_level_and_max_pwm() {
    assert!(Drive::Pwm(128).level() && Drive::Pwm(255).level() && !Drive::Pwm(0).level());
    let mut h = super::control::Heater {
        spec: PinSpec::parse("PE0").unwrap(),
        max: 255,
        drive: Drive::Level(true),
        sd: super::sigma::SdState::default(),
    };
    h.set_max(100);
    assert_eq!(h.drive, Drive::Pwm(0));
}

#[test]
fn thermistor_options_and_list() {
    let list = super::thermistor::predefined_list();
    assert!(list.starts_with("S/H table\n1 - EPCOS100K\n") && list.contains("Beta table\n129 - EPCOS100K\n"));
    let r = rig("[temperature control]\nhotend.enable = true\nhotend.thermistor = Semitec\n");
    let opts = r.t.controls[0].sensor.options().unwrap();
    assert_eq!(opts.get(&'P').copied(), Some(4.0));
}

#[test]
fn pid_reaches_and_holds_target() {
    // With the default D (200) this fast synthetic heater (one 50 ms full-power tick moves it about one ADC count
    // near 180 C) limit-cycles: every count step kicks the output to 0 and the loop settles near 183 C. That is
    // the firmware algorithm on a noiseless ADC, so the test uses a smaller D suited to the model.
    let mut r = rig(&format!(
        "[temperature control]\nhotend.enable = true\nhotend.d_factor = 20\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"
    ));
    r.set(0, 200.0);
    let mut reached = None;
    for step in 1..=3000u64 {
        r.run(step * 100_000);
        if reached.is_none() && r.t.controls[0].last_reading >= 200.0 {
            reached = Some(r.io.now_us);
        }
    }
    assert!(
        reached.is_some_and(|t| t < 200_000_000),
        "PID never reached 200 C: {}",
        r.t.controls[0].last_reading
    );
    let held = r.t.controls[0].last_reading;
    assert!((held - 200.0).abs() < 2.0, "PID holds near target, got {held}");
}

/// Through the real dispatcher and engine loop (the module test rig of `endstops::tests`).
#[test]
fn m109_waits_until_reached_then_m105_and_halt() {
    use crate::modules::endstops::tests::{board, run_line};
    let config = format!(
        "[temperature control]\nhotend.enable = true\nhotend.bang_bang = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"
    );
    let (mut rig, _log) = board(&config);
    let text = run_line(&mut rig, "M109 S100");
    let reading = rig.board.borrow().modules.temperatures.controls[0].last_reading;
    assert!(reading >= 100.0, "M109 returned at {reading}: {text}");
    // 20 -> 100 C on a 320 C asymptote with tau 60 s: about 19 s, so the 1 s progress line printed many times.
    let waits = text.lines().filter(|l| l.starts_with("T:") && l.contains(" /100.0 @")).count();
    assert!(waits >= 10, "{text}");
    let now = rig.board.borrow().io.now_us;
    assert!((15_000_000..40_000_000).contains(&now), "M109 took {now} us");
    let m105 = run_line(&mut rig, "M105");
    assert!(m105.contains("T:1") && m105.contains(" /100.0 @"), "{m105}");
    rig.board.borrow_mut().halt();
    let b = rig.board.borrow();
    let c = &b.modules.temperatures.controls[0];
    assert_eq!(c.o, 0);
    assert!((c.target - UNDEFINED).abs() < f32::EPSILON);
    assert!(!b.io.pins.level(PinSpec::parse("PE0").unwrap().index));
}

#[test]
fn m303_autotune_oscillates_then_loads_factors() {
    use crate::modules::endstops::tests::{board, run_line};
    let config = format!(
        "[temperature control]\nhotend.enable = true\nhotend.heater_pin = PE0\nhotend.thermistor_pin = ADC1_1\n{THERMAL}"
    );
    let (mut rig, _log) = board(&config);
    let usage = run_line(&mut rig, "M303");
    assert!(usage.starts_with("To run autopid for (T) hotend, select tool id with P0"), "{usage}");
    let before = rig.board.borrow().modules.temperatures.controls[0].p;
    let text = run_line(&mut rig, "M303 P0 S100 L1");
    assert!(
        text.starts_with("// Running autopid on (T) hotend, toolid 0, control X to abort\nTarget: 100.0\n"),
        "{text}"
    );
    assert!(text.contains("T: Starting PID Autotune, 8 max cycles, control X aborts\n"), "{text}");
    assert!(text.contains("// Autopid Status - "), "{text}");
    assert!(text.contains("\tKu: ") && text.contains("\tTrying:\n\tKp: "), "{text}");
    assert!(text.contains("PID Autotune Complete!"), "{text}");
    let b = rig.board.borrow();
    let c = &b.modules.temperatures.controls[0];
    assert!((c.p - before).abs() > 1e-3, "Kp not loaded: {}", c.p);
    assert!(c.target.abs() < f32::EPSILON, "target left at {}", c.target);
    assert!(!b.io.pins.level(PinSpec::parse("PE0").unwrap().index), "heater left on");
}

#[test]
fn max31855_reads_zero_then_infinity_and_checks_its_bus() {
    let cfg = "[temperature control]\nhotend.enable = true\nhotend.sensor = max31855\nhotend.spi_channel = 0\n\
hotend.spi_select_pin = PD1\nbed.enable = true\nbed.sensor = max31855\nbed.spi_channel = 1\nbed.spi_select_pin = PD2\n";
    let mut r = rig(cfg);
    // Sections load in name order: the bed sets up bus 1, the hot end then asks for bus 0.
    assert!(r.log.contains(&"DEBUG: configure-MAX31855: spi cs pin: PD2\n".to_owned()), "{:?}", r.log);
    assert!(r
        .log
        .contains(&"ERROR: MAX31855 must use the same SPI channel for all max31855 sensors\n".to_owned()));
    assert_eq!(r.t.controls.len(), 1);
    let c = &mut r.t.controls[0];
    let reads: Vec<f32> = (0..5).map(|_| c.sensor.read(0)).collect();
    assert_eq!(reads[..3], [0.0; 3]);
    assert!(reads[3].is_infinite() && reads[4].is_infinite());
    assert_eq!(c.sensor.raw_text(0), "error reading from spi\n");
    let bad = rig("[temperature control]\nhotend.enable = true\nhotend.sensor = max31855\n");
    assert!(bad.log.contains(&"ERROR: MAX31855 illegal SPI channel -1\n".to_owned()));
    assert!(bad.t.controls.is_empty());
}
