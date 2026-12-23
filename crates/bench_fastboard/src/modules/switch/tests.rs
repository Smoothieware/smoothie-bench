//! Switch tests: configuration, console texts, G-code matching and output levels (texts from `Switch.cpp` and
//! `CommandShell.cpp`).
use super::instance::{parse_code, Action, Kind};
use super::Switches;
use crate::cfg::Cfg;
use crate::channel::Channel;
use crate::engine::io::{Io, PwmTable};
use crate::gcode::{Gcode, GcodeProcessor};
use crate::pins::{PinSpec, PinTable};

/// An `Io` on an unconnected record socket (the runtime must outlive it).
struct Rig {
    io: Io,
    _rt: tokio::runtime::Runtime,
}

fn rig(cfg: &Cfg) -> Rig {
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

const CONFIG: &str = "[pwm1]\nfrequency = 10000\n\
[switch]\n\
spindle.enable = true\nspindle.input_on_command = M3\nspindle.input_off_command = M5\n\
spindle.output_pin = PI4!\nspindle.output_type = digital\n\
fan.enable = true\nfan.input_on_command = M106\nfan.input_off_command = M107\n\
fan.output_pin = PE1\nfan.output_type = sigmadeltapwm\nfan.max_pwm = 128\n\
pwm.enable = true\npwm.input_on_command = M3\npwm.input_off_command = M5\npwm.output_pin = PWM1_2\n\
pwm.output_type = hwpwm\npwm.startup_value = 10\npwm.default_on_value = 80\n\
button.enable = true\nbutton.input_pin = PB3^\nbutton.output_on_command = M106_S255\n\
button.output_off_command = M107\n\
coolant.enable = true\ncoolant.input_on_command = M8.1\ncoolant.input_off_command = M9\n\
coolant.output_pin = PC5\ncoolant.output_type = digital\ncoolant.startup_state = true\ncoolant.halt_set_to = true\n\
keep.enable = true\nkeep.input_on_command = M80\nkeep.input_off_command = M81\nkeep.output_pin = PC6\n\
keep.output_type = digital\nkeep.ignore_on_halt = true\n";

fn setup(text: &str) -> (Rig, Switches, Vec<String>) {
    let cfg = Cfg::parse(text.as_bytes());
    let mut rig = rig(&cfg);
    let mut log = Vec::new();
    let switches = Switches::configure(&cfg, &mut rig.io, &mut log);
    (rig, switches, log)
}

fn gcode(line: &str) -> Gcode {
    GcodeProcessor::new().parse(line).expect("parse").remove(0)
}

fn pin(name: &str) -> PinSpec {
    PinSpec::parse(name).expect("pin")
}

fn apply(rig: &mut Rig, switches: &mut Switches, line: &str) {
    let gc = gcode(line);
    for (i, action) in switches.matching(&gc) {
        switches.list[i].apply(&mut rig.io, &gc, action);
    }
}

#[test]
fn configures_every_type_and_logs_like_the_firmware() {
    let (rig, switches, log) = setup(CONFIG);
    assert_eq!(log.first().map(String::as_str), Some("DEBUG: configure switches\n"));
    assert_eq!(log.last().map(String::as_str), Some("INFO: 6 switche(s) loaded\n"));
    let names: Vec<&str> = switches.list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["button", "coolant", "fan", "keep", "pwm", "spindle"]);
    // Digital PI4! off: logical 0, electrical 1.
    assert!(rig.io.pins.level(pin("PI4").index));
    assert!(rig.io.pins.get(&pin("PC5")), "coolant starts on");
    assert!((rig.io.pwm.duty[1] - 0.1).abs() < 1e-6, "hwpwm off level is startup_value percent");
    assert!(rig.io.pwm.allocated[1]);
    assert!(rig.io.pins.is_input(pin("PB3").index));
    assert!(!switches.spindle_on());
}

#[test]
fn list_and_info_texts() {
    let (mut rig, mut switches, _) = setup(CONFIG);
    let text = switches.command(&mut rig.io, "");
    assert_eq!(
        text,
        "button:\n INPUT:PB3,momentary,OUTPUT_ON_COMMAND:M106 S255,OUTPUT_OFF_COMMAND:M107,\n\
         coolant:\n OUTPUT:PC5,digital,INPUT_ON_COMMAND:M8,INPUT_OFF_COMMAND:M9,SUBCODE:1,\n\
         fan:\n OUTPUT:PE1,sigmadeltapwm,INPUT_ON_COMMAND:M106,INPUT_OFF_COMMAND:M107,\n\
         keep:\n OUTPUT:PC6,digital,INPUT_ON_COMMAND:M80,INPUT_OFF_COMMAND:M81,\n\
         pwm:\n OUTPUT:PWM1_2:10.000000,hwpwm,INPUT_ON_COMMAND:M3,INPUT_OFF_COMMAND:M5,\n\
         spindle:\n OUTPUT:PI4!,digital,INPUT_ON_COMMAND:M3,INPUT_OFF_COMMAND:M5,\n"
    );
    let (mut rig2, mut none, log) = setup("[general]\ngrbl_mode = false\n");
    assert_eq!(log, ["DEBUG: configure switches\n", "INFO: configure-switch: no switch section found\n"]);
    assert_eq!(none.command(&mut rig2.io, ""), "No switches found\n");
}

#[test]
fn get_and_set_texts() {
    let (mut rig, mut switches, _) = setup(CONFIG);
    assert_eq!(switches.command(&mut rig.io, "nope"), "no such switch: nope\n");
    assert_eq!(switches.command(&mut rig.io, "spindle"), "switch spindle is 0\n");
    assert_eq!(switches.command(&mut rig.io, "spindle on"), "switch spindle set to: on\n");
    assert!(switches.spindle_on());
    assert!(!rig.io.pins.level(pin("PI4").index), "inverted pin driven low when on");
    assert_eq!(switches.command(&mut rig.io, "spindle 0"), "switch spindle set to: 0\n");
    assert!(!switches.spindle_on());
    assert_eq!(switches.command(&mut rig.io, "button on"), "unknown command set-state.\n");
    assert_eq!(switches.command(&mut rig.io, "button 1"), "unknown command set-value.\n");
    assert_eq!(switches.command(&mut rig.io, "pwm 55"), "switch pwm set to: 55\n");
    assert!((rig.io.pwm.duty[1] - 0.55).abs() < 1e-6);
    assert_eq!(
        switches.command(&mut rig.io, "pwm"),
        "switch pwm is 0\n",
        "hwpwm set-value quirk: state false"
    );
    assert_eq!(switches.command(&mut rig.io, "pwm on"), "switch pwm set to: on\n");
    assert!((rig.io.pwm.duty[1] - 0.8).abs() < 1e-6, "default_on_value");
    assert_eq!(switches.command(&mut rig.io, "pwm off"), "switch pwm set to: off\n");
    assert!((rig.io.pwm.duty[1] - 0.55).abs() < 1e-6, "off level is the switch value");
    switches.command(&mut rig.io, "fan 64");
    assert_eq!(switches.next_tick_us(), Some(1000));
    rig.io.now_us = 1000;
    switches.tick(&mut rig.io);
    assert!(rig.io.pins.get(&pin("PE1")));
    assert_eq!(switches.next_tick_us(), Some(1500));
    rig.io.now_us = 1500;
    switches.tick(&mut rig.io);
    assert!(!rig.io.pins.get(&pin("PE1")));
}

#[test]
fn poll_query_texts() {
    let (_rig, switches, _) = setup(CONFIG);
    assert_eq!(switches.states("coolant nope spindle"), "switch coolant is 1\nswitch spindle is 0\n");
    assert_eq!(switches.states(""), "");
}

#[test]
fn matching_follows_letter_code_and_subcode() {
    let (_rig, switches, _) = setup(CONFIG);
    let hits = |line: &str| -> Vec<(String, Action)> {
        switches.matching(&gcode(line)).into_iter().map(|(i, a)| (switches.list[i].name.clone(), a)).collect()
    };
    assert_eq!(hits("M3 S1000"), [("pwm".to_owned(), Action::On), ("spindle".to_owned(), Action::On)]);
    assert_eq!(hits("M5"), [("pwm".to_owned(), Action::Off), ("spindle".to_owned(), Action::Off)]);
    assert_eq!(hits("M106"), [("fan".to_owned(), Action::On)]);
    assert!(hits("M106.1").is_empty());
    assert!(hits("M8").is_empty(), "coolant has subcode 1 from M8.1");
    assert_eq!(hits("M8.1"), [("coolant".to_owned(), Action::On)]);
    assert!(hits("M9").is_empty(), "the off command must carry the subcode too");
    assert!(hits("G106").is_empty());
    assert_eq!(parse_code("106.2"), (106, 2));
    assert_eq!(parse_code("7"), (7, 0));
}

#[test]
fn gcode_actions_set_levels() {
    let (mut rig, mut switches, _) = setup(CONFIG);
    apply(&mut rig, &mut switches, "M106 S255");
    let fan = &switches.list[2];
    assert!(fan.state);
    let Kind::Output(o) = &fan.kind else { panic!("output") };
    let super::instance::Output::SigmaDelta(sd) = &o.output else { panic!("sigma-delta") };
    assert_eq!(sd.pwm, 128);
    assert!(!switches.list[2].needs_wait(&gcode("M106 S255"), Action::On), "same value: no wait");
    assert!(switches.list[2].needs_wait(&gcode("M106 S100"), Action::On));
    apply(&mut rig, &mut switches, "M106 S0");
    assert!(!switches.list[2].state);
    assert!(!rig.io.pins.get(&pin("PE1")));
    apply(&mut rig, &mut switches, "M107");
    assert!(!rig.io.pins.get(&pin("PE1")));
    apply(&mut rig, &mut switches, "M3");
    assert!(switches.spindle_on());
    assert!((rig.io.pwm.duty[1] - 0.8).abs() < 1e-6, "no args: default_on_value");
    apply(&mut rig, &mut switches, "M3 S150");
    assert!((rig.io.pwm.duty[1] - 1.0).abs() < 1e-6, "S is a clamped percentage");
    assert!(switches.list[4].state);
    apply(&mut rig, &mut switches, "M3 P25");
    assert!((rig.io.pwm.duty[1] - 0.25).abs() < 1e-6, "25 us at 10 kHz");
    apply(&mut rig, &mut switches, "M3 S5");
    assert!(!switches.list[4].state, "below the off value: state off");
    apply(&mut rig, &mut switches, "M5");
    assert!((rig.io.pwm.duty[1] - 0.1).abs() < 1e-6);
    assert!(!switches.spindle_on());
}

#[test]
fn halt_levels() {
    let (mut rig, mut switches, _) = setup(CONFIG);
    apply(&mut rig, &mut switches, "M80");
    apply(&mut rig, &mut switches, "M3 S50");
    switches.halt(&mut rig.io);
    assert!(rig.io.pins.get(&pin("PC6")), "ignore_on_halt keeps the output");
    assert!(switches.list[3].state);
    assert!(rig.io.pins.get(&pin("PC5")), "halt_set_to = true");
    assert!(!switches.spindle_on());
    assert!((rig.io.pwm.duty[1] - 0.1).abs() < 1e-6, "hwpwm goes to startup_value");
}

#[test]
fn input_switch_queues_commands() {
    let (mut rig, mut switches, _) = setup(CONFIG);
    let index = pin("PB3").index;
    assert!(switches.list[0].state, "pull-up input reads high at boot");
    rig.io.pins.force(index, Some(false));
    assert_eq!(switches.input_changed(&rig.io, index), ["M107"]);
    rig.io.pins.force(index, Some(true));
    assert_eq!(switches.input_changed(&rig.io, index), ["M106 S255"]);
    assert!(switches.input_changed(&rig.io, index).is_empty(), "no change");

    let toggle = "[switch]\nb.enable = true\nb.input_pin = PB4v\nb.input_pin_behavior = toggle\n\
                  b.output_on_command = M3\nb.output_off_command = M5\n";
    let (mut rig, mut switches, _) = setup(toggle);
    let index = pin("PB4").index;
    assert!(!switches.list[0].state);
    rig.io.pins.force(index, Some(true));
    assert_eq!(switches.input_changed(&rig.io, index), ["M3"]);
    rig.io.pins.force(index, Some(false));
    assert!(switches.input_changed(&rig.io, index).is_empty(), "release does nothing in toggle mode");
    rig.io.pins.force(index, Some(true));
    assert_eq!(switches.input_changed(&rig.io, index), ["M5"]);
}

#[test]
fn configuration_errors() {
    let text = "[switch]\n\
                a.enable = true\na.output_pin = PA1\na.output_type = digital\n\
                b.enable = true\nb.input_on_command = M3\nb.output_type = swpwm\n\
                c.enable = true\nc.input_on_command = M3\nc.output_type = hwpwm\nc.output_pin = PWM1_1\n\
                d.enable = true\nd.input_pin = nc\n\
                e.enable = true\ne.input_on_command = X\ne.output_type = digital\ne.output_pin = PA2\n\
                f.enable = false\n";
    let (_rig, switches, log) = setup(text);
    assert_eq!(
        log,
        [
            "DEBUG: configure switches\n",
            "ERROR: switch-config - output pin has no command to trigger it\n",
            "INFO: configure-switch: failed to configure switch a\n",
            "ERROR: switch-config - output pin type is not valid: swpwm\n",
            "INFO: configure-switch: failed to configure switch b\n",
            "ERROR: switch-config - Selected HWPWM output pin is not valid\n",
            "INFO: configure-switch: failed to configure switch c\n",
            "ERROR: switch-config - illegal pin: nc\n",
            "INFO: configure-switch: failed to configure switch d\n",
            "WARNING: switch-config - input_on_command is not legal\n",
            "WARNING: switch-config - input_off_command is not legal\n",
            "INFO: 1 switche(s) loaded\n",
        ]
    );
    assert_eq!(switches.list.len(), 1);
    let dup = "[pwm1]\nfrequency = 5000\n[switch]\n\
               a.enable = true\na.input_on_command = M3\na.output_type = hwpwm\na.output_pin = PWM1_1\n\
               b.enable = true\nb.input_on_command = M4\nb.output_type = hwpwm\nb.output_pin = PWM1_1\n";
    let (_rig, switches, log) = setup(dup);
    assert_eq!(switches.list.len(), 1, "a PWM channel is allocated once");
    assert!(log.contains(&"ERROR: switch-config - Selected HWPWM output pin is not valid\n".to_owned()));
}

#[test]
fn scheduled_edges_match_the_firmware_ticks_across_duty_changes() {
    // Change the requested duty between ticks and before some pending edges.
    // The accumulator and direction survive both PWM changes and direct pin writes.
    let config = CONFIG.replace("fan.max_pwm = 128", "fan.max_pwm = 255");
    let (mut rig, mut switches, _) = setup(&config);
    let pin = pin("PE1");
    let (mut accumulator, mut direction) = (0_i32, false);
    for value in (0..256).map(|i| (i * 73) % 256) {
        rig.io.now_us += 125;
        switches.command(&mut rig.io, &format!("fan {value}"));
        for _ in 0..19 {
            let time = (rig.io.now_us / 500 + 1) * 500;
            if switches.next_tick_us() == Some(time) {
                rig.io.now_us = time;
                switches.tick(&mut rig.io);
            }
            rig.io.now_us = time;
            let output = match value {
                0 => false,
                255 => true,
                _ => {
                    if direction {
                        accumulator -= 256 - value;
                        direction = accumulator > 0;
                    } else {
                        accumulator += value;
                        direction = accumulator >= 128;
                    }
                    direction
                }
            };
            assert_eq!(rig.io.pins.get(&pin), output, "fan duty {value} at {time} us");
        }
        if value % 23 == 0 {
            apply(&mut rig, &mut switches, "M107");
            assert_eq!(switches.next_tick_us(), None);
            assert!(!rig.io.pins.get(&pin));
        }
    }
}
