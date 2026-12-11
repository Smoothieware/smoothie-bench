//! Peripheral model tests (plan 03 step 3.9): spin-up curve, PWM to rpm, heater from `Temp` records, extruder
//! accounting, inverted pins and unbound pin counting.
mod support;

use bench_config::definition::{
    PeripheralDefinition, PinBinding, PinOwner, PinRef, SpindleDefinition, SpindleSpeedSource,
};
use bench_config::MachineDefinition;
use bench_ingest::event::{
    BenchEvent, BenchEventKind, PwmChannel, ThermalChannelDeclaration, ThermalChannelIndex,
};
use bench_machine::peripherals::binding::PinRole;
use bench_machine::peripherals::spindle::SpindleModel;
use bench_machine::peripherals::{PeripheralModel, PinValue};
use bench_machine::{Machine, MachineOutput, PeripheralData};
use bench_types::{ActuatorId, BoardId, LogEvent, NullLogger, PinIndex, RecordingLogger, SimTime};
use std::sync::Arc;
use support::{close, template};

fn spindle_definition(def: &MachineDefinition) -> SpindleDefinition {
    def.peripherals
        .iter()
        .find_map(|p| match p {
            PeripheralDefinition::Spindle(s) => Some(s.clone()),
            _ => None,
        })
        .expect("the mill has a spindle")
}

fn rpm(model: &dyn PeripheralModel) -> (f64, f64, bool) {
    let PeripheralData::Spindle { rpm_target, rpm_actual, cutting_ready, .. } = model.snapshot() else {
        panic!("not a spindle")
    };
    (rpm_target, rpm_actual, cutting_ready)
}

fn event(time: u64, kind: BenchEventKind) -> BenchEvent {
    BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time), kind }
}

fn board0() -> BoardId {
    BoardId::from_index(0)
}

#[test]
fn spindle_spin_up_follows_the_first_order_lag() {
    let definition = spindle_definition(&template("mill_3axis_300"));
    let tau_us = definition.spin_up_time_constant_ms * 1000.0;
    let mut spindle = SpindleModel::new(definition);
    let start = SimTime(1_000);
    assert!(spindle.on_pin(PinRole::SpindleSpeed, PinValue::Duty(0.5), start));
    assert!(spindle.on_pin(PinRole::SpindleEnable, PinValue::Level(true), start));
    for constants in [1.0_f64, 2.0, 5.0] {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = SimTime(start.0 + (constants * tau_us) as u64);
        spindle.advance(at);
        let (target, actual, ready) = rpm(&spindle);
        let expected = 12_000.0 * (1.0 - (-constants).exp());
        assert!(close(target, 12_000.0, 0.0));
        assert!(close(actual, expected, 1e-9), "{constants} τ: {actual} vs {expected}");
        assert_eq!(ready, actual >= 0.9 * 12_000.0, "{constants} τ");
    }
    // Spin-down from 5 τ re-bases the curve at the command.
    let off_at = SimTime(start.0 + 5 * 400_000);
    let before = rpm(&spindle).1;
    assert!(spindle.on_pin(PinRole::SpindleEnable, PinValue::Level(false), off_at));
    spindle.advance(SimTime(off_at.0 + 400_000));
    let (target, actual, ready) = rpm(&spindle);
    assert!(close(target, 0.0, 0.0) && !ready);
    assert!(close(actual, before * (-1.0_f64).exp(), 1e-9), "{actual}");
}

#[test]
fn pwm_duty_maps_to_rpm() {
    let definition = spindle_definition(&template("mill_3axis_300"));
    let SpindleSpeedSource::Pwm { min_duty, .. } = definition.speed_source else { panic!() };
    assert!(close(min_duty, 0.05, 0.0));
    let spindle = SpindleModel::new(definition);
    for (duty, expected) in
        [(0.0, 0.0), (0.04, 0.0), (0.05, 1_200.0), (0.25, 6_000.0), (0.5, 12_000.0), (1.0, 24_000.0)]
    {
        assert!(close(spindle.rpm_for_duty(duty), expected, 1e-9), "{duty}");
    }
    // Duties above 1 are clamped by the pin value.
    assert!(close(PinValue::Duty(1.5).fraction(), 1.0, 0.0));
    // Below min_rpm (but above min_duty) the speed is raised to min_rpm.
    let mut slow = spindle_definition(&template("mill_3axis_300"));
    slow.min_rpm = 3_000.0;
    assert!(close(SpindleModel::new(slow).rpm_for_duty(0.06), 3_000.0, 0.0));
}

#[test]
fn heater_state_follows_temp_records_exactly() {
    let mut m = Machine::new(Arc::new(template("corexy_printer_250")), &[], Arc::new(NullLogger)).unwrap();
    let channel = ThermalChannelDeclaration {
        channel: ThermalChannelIndex(0),
        sensor: "ADC1_1".into(),
        heater_pin: "PE0".into(),
    };
    m.apply(&board0(), &event(1, BenchEventKind::ThermalChannelDeclared(Box::new(channel))));
    let records =
        [(21.5_f32, false), (21.5, true), (80.25, true), (169.9, true), (170.0, true), (205.125, false)];
    let mut time = 10;
    for (celsius, heater_on) in records {
        time += 1_000;
        let kind = BenchEventKind::Temperature { channel: ThermalChannelIndex(0), celsius, heater_on };
        m.apply(&board0(), &event(time, kind));
        let Some(PeripheralData::Heater { celsius: c, level, target_known, .. }) =
            m.state().peripheral("hotend")
        else {
            panic!()
        };
        assert_eq!(c.to_bits(), celsius.to_bits());
        let expected_level: f32 = if heater_on { 1.0 } else { 0.0 };
        assert_eq!(level.to_bits(), expected_level.to_bits());
        assert_eq!(*target_known, None, "Temp records carry no target");
        let Some(PeripheralData::Extruder { hot, .. }) = m.state().peripheral("extruder") else { panic!() };
        assert_eq!(*hot, celsius >= 170.0, "{celsius}");
    }
}

#[test]
fn extruder_accounts_for_1000_e_steps() {
    let mut m = Machine::new(Arc::new(template("corexy_printer_250")), &[], Arc::new(NullLogger)).unwrap();
    let mut time = 0;
    let mut step = |m: &mut Machine, positive: bool, count: u32| {
        for _ in 0..count {
            time += 10;
            m.apply(&board0(), &event(time, BenchEventKind::Step { actuator: ActuatorId(3), positive }));
        }
        m.refresh_pose();
    };
    step(&mut m, true, 1_000);
    let fed = 1_000.0 / 93.0;
    let Some(PeripheralData::Extruder {
        filament_fed_mm,
        filament_left_mm,
        retracted,
        flow_mm3_per_s,
        cold_extrusion,
        ..
    }) = m.state().peripheral("extruder").cloned()
    else {
        panic!()
    };
    assert!(close(filament_fed_mm, fed, 1e-9), "{filament_fed_mm}");
    assert!(close(filament_left_mm, 330_000.0 - fed, 1e-6));
    assert!(!retracted);
    assert!(cold_extrusion, "feeding below min_extrusion_temp_c sets the flag (the process warns in M4)");
    // 1/93 mm per 10 µs through a 1.75 mm filament.
    let area = std::f64::consts::PI * 0.875 * 0.875;
    assert!(close(flow_mm3_per_s, 1.0 / 93.0 / 10e-6 * area, 1e-6), "{flow_mm3_per_s}");
    // Retract 0.5 mm (47 steps): retracted, the spool gets the filament back.
    step(&mut m, false, 47);
    let Some(PeripheralData::Extruder { filament_fed_mm, filament_left_mm, retracted, .. }) =
        m.state().peripheral("extruder").cloned()
    else {
        panic!()
    };
    assert!(close(filament_fed_mm, 953.0 / 93.0, 1e-9));
    assert!(close(filament_left_mm, 330_000.0 - 953.0 / 93.0, 1e-6));
    assert!(retracted);
    // A new spool is full, then loses only what is fed after it was loaded.
    let loaded = |m: &Machine| match m.state().peripheral("extruder") {
        Some(PeripheralData::Extruder { filament_left_mm, .. }) => *filament_left_mm,
        other => panic!("{other:?}"),
    };
    assert_eq!(m.replace_spool("nope", None), None);
    assert_eq!(m.replace_spool("extruder", Some(100.0)), Some(100.0));
    assert!(close(loaded(&m), 100.0, 1e-9));
    step(&mut m, true, 93);
    assert!(close(loaded(&m), 99.0, 1e-9));
    assert_eq!(m.replace_spool("extruder", None), Some(330_000.0), "the definition's length");
    assert!(close(loaded(&m), 330_000.0, 1e-9));
}

#[test]
fn inverted_pins_are_handled() {
    // The mill's enable pin is `PI4!`: low enables the spindle.
    let mut def = template("mill_3axis_300");
    let pi4 = PinIndex(8 * 16 + 4);
    let mut m = Machine::new(Arc::new(def.clone()), &[], Arc::new(NullLogger)).unwrap();
    m.apply(&board0(), &event(1, BenchEventKind::PinLevel { pin: pi4, level: false }));
    let Some(PeripheralData::Spindle { on, .. }) = m.state().peripheral("spindle") else { panic!() };
    assert!(*on);
    m.apply(&board0(), &event(2, BenchEventKind::PinLevel { pin: pi4, level: true }));
    let Some(PeripheralData::Spindle { on, .. }) = m.state().peripheral("spindle") else { panic!() };
    assert!(!*on);
    // An inverted PWM pin (hardware PWM names take no `!`: the pin binding's `inverted` flag) inverts the duty:
    // 0.25 on the wire is 75 % on the device.
    def.pin_bindings.push(PinBinding {
        pin: PinRef::new("PWM1_2"),
        owner: PinOwner::Peripheral { id: "spindle".into(), role: "pwm".into() },
        inverted: true,
        shared: false,
    });
    let mut m = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
    m.apply(&board0(), &event(1, BenchEventKind::PinLevel { pin: pi4, level: false }));
    m.apply(
        &board0(),
        &event(2, BenchEventKind::Duty { channel: PwmChannel(1), duty: 0.25, frequency_hz: 1000 }),
    );
    let Some(PeripheralData::Spindle { rpm_target, .. }) = m.state().peripheral("spindle") else { panic!() };
    assert!(close(*rpm_target, 18_000.0, 1e-3), "{rpm_target}");
}

#[test]
fn unbound_pins_are_counted_and_logged_once() {
    let logger = Arc::new(RecordingLogger::default());
    let mut m = Machine::new(Arc::new(template("mill_3axis_300")), &[], logger.clone()).unwrap();
    for (time, pin) in [(1, 5), (2, 5), (3, 6), (4, 5)] {
        let out =
            m.apply(&board0(), &event(time, BenchEventKind::PinLevel { pin: PinIndex(pin), level: true }));
        assert!(!out.iter().any(|o| matches!(o, MachineOutput::Warning(_))), "Info only, never a warning");
    }
    let runtime = m.state().board(&board0()).unwrap();
    assert_eq!(runtime.unbound_pin_events, 4);
    assert_eq!(runtime.unbound_pins, [PinIndex(5), PinIndex(6)]);
    let logged = logger
        .events()
        .iter()
        .filter(|(_, e)| matches!(e, LogEvent::Decision { topic, .. } if topic == "machine.unbound_pin"))
        .count();
    assert_eq!(logged, 2);
}
