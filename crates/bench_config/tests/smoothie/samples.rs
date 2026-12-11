//! Key-table test on the four SmoothieV2 sample configs of the pinned firmware.
use super::support::{CONFIG_3D, CONFIG_CNC, CONFIG_DELTA, SAMPLES};
use bench_config::smoothie::reader::CFG_P004;
use bench_config::smoothie::{check_module_policy, ArmSolution, BoardConfig, ConfigDocument};

#[test]
fn samples_have_no_type_errors_and_no_unsupported_modules() {
    for (name, bytes) in SAMPLES {
        let document = ConfigDocument::parse(bytes);
        let p004: Vec<_> = document.diagnostics_with(CFG_P004).collect();
        assert!(p004.is_empty(), "{name}: {p004:?}");
        assert!(check_module_policy(&document).is_empty(), "{name}");
    }
}

#[test]
fn cnc_sample_has_a_spindle_switch_on_pi4_inverted() {
    let config = BoardConfig::from_document(&ConfigDocument::parse(CONFIG_CNC));
    let spindle = config.switches.iter().find(|s| s.name == "spindle").expect("spindle switch");
    assert!(spindle.enable.value);
    assert_eq!(spindle.output_pin.as_ref().unwrap().value, "PI4!");
    assert_eq!(spindle.output_pin.as_ref().unwrap().line, Some(123));
    assert_eq!(spindle.input_on_command.as_ref().unwrap().value, "M2");
    assert_eq!(spindle.output_type.as_ref().unwrap().value, "digital");
    assert_eq!(config.general.grbl_mode.as_ref().map(|v| v.value), Some(true));
    assert_eq!(config.network.enable.as_ref().map(|v| v.value), Some(false));
    assert_eq!(config.motion.kinematics, ArmSolution::Cartesian);
}

#[test]
fn delta_sample_yields_linear_delta_parameters() {
    let config = BoardConfig::from_document(&ConfigDocument::parse(CONFIG_DELTA));
    assert_eq!(config.motion.arm_solution.value, "linear_delta");
    assert_eq!(config.motion.arm_solution.line, Some(34));
    let ArmSolution::LinearDelta(delta) = &config.motion.kinematics else {
        panic!("{:?}", config.motion.kinematics)
    };
    assert!((delta.arm_length.value - 374.0).abs() < 1e-12);
    assert_eq!(delta.arm_length.line, Some(46));
    assert!((delta.arm_radius.value - 185.8862).abs() < 1e-12);
    assert!(config.zprobe.as_ref().is_some_and(|z| z.enable.value));
    let delta_actuator = config.actuator(3).expect("delta actuator");
    assert!((delta_actuator.steps_per_mm.value - 727.65).abs() < 1e-9);
}

#[test]
fn printer_sample_facts() {
    let config = BoardConfig::from_document(&ConfigDocument::parse(CONFIG_3D));
    assert_eq!(config.motion.kinematics, ArmSolution::Cartesian);
    assert!(config.actuators.len() >= 4);
    assert!((config.actuator(3).unwrap().steps_per_mm.value - 700.0).abs() < 1e-9);
    let hotend = config.temperature_control("hotend").expect("hotend");
    assert!(hotend.enable.value && hotend.uses_thermistor());
    let extruder = config.extruders.iter().find(|e| e.name == "hotend").expect("extruder");
    assert!(extruder.enable.value);
    assert_eq!(extruder.tool_id.value, 0);
    let enabled: Vec<_> =
        config.endstops.instances.iter().filter(|e| e.enable.value).map(|e| e.name.as_str()).collect();
    assert!(["minx", "miny", "minz"].iter().all(|n| enabled.contains(n)), "{enabled:?}");
    assert!(config.laser.as_ref().is_some_and(|l| !l.enable.value));
    assert!(config.zprobe.as_ref().is_some_and(|z| !z.enable.value));
    let fan = config.switches.iter().find(|s| s.name == "fan").expect("fan");
    assert_eq!(fan.output_pin.as_ref().unwrap().value, "PE1");
}
