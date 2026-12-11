//! Import from config (spec 08 8.7): a generated `config.ini` of each template imports into a valid definition
//! whose generated configuration agrees with the file it came from.
use bench_config::config_import::{import_config, ImportError};
use bench_config::definition::PeripheralDefinition;
use bench_config::machine_templates::machine_template;
use bench_config::smoothie::{generate_config, BoardConfig, ConfigDocument};
use bench_config::validate::validate;
use bench_types::BoardId;

#[test]
fn generated_configs_import_into_valid_definitions() {
    for id in ["mill_3axis_300", "corexy_printer_250", "delta_printer_r120", "laser_corexy_400"] {
        let source = machine_template(id).unwrap().definition().unwrap();
        let board = BoardId::from_index(0);
        let text = generate_config(&source, &board).unwrap();
        let imported = import_config(&text, "imported", "Imported").unwrap_or_else(|e| panic!("{id}: {e}"));
        let findings = validate(&imported, &[]);
        let errors: Vec<_> = findings.iter().filter(|f| format!("{:?}", f.severity) == "Error").collect();
        assert!(errors.is_empty(), "{id}: {errors:#?}");
        assert!(!imported.field_notes.is_empty());
        let again = generate_config(&imported, &board).unwrap_or_else(|e| panic!("{id}: {e}"));
        let typed = |t: &str| BoardConfig::from_document(&ConfigDocument::parse_str(t));
        let (before, after) = (typed(&text), typed(&again));
        assert_eq!(before.motion.arm_solution.value, after.motion.arm_solution.value, "{id}");
        let steps = |c: &BoardConfig| c.actuators.iter().map(|a| a.steps_per_mm.value).collect::<Vec<_>>();
        assert_eq!(steps(&before), steps(&after), "{id}");
        let pins = |c: &BoardConfig| {
            c.endstops
                .instances
                .iter()
                .filter(|e| e.enable.value)
                .map(|e| (e.axis.as_ref().map(|a| a.value.clone()), e.pin.as_ref().map(|p| p.value.clone())))
                .collect::<Vec<_>>()
        };
        assert_eq!(pins(&before), pins(&after), "{id}");
        let count = |d: &bench_config::MachineDefinition, f: fn(&PeripheralDefinition) -> bool| {
            d.peripherals.iter().filter(|p| f(p)).count()
        };
        for kind in [
            (|p| matches!(p, PeripheralDefinition::Extruder(_))) as fn(&PeripheralDefinition) -> bool,
            |p| matches!(p, PeripheralDefinition::Heater(_)),
            |p| matches!(p, PeripheralDefinition::Laser(_)),
        ] {
            assert_eq!(count(&source, kind), count(&imported, kind), "{id}");
        }
    }
}

#[test]
fn an_arm_solution_without_a_skeleton_is_refused() {
    let text = "[motion control]\narm_solution = rotary_delta\n";
    assert!(matches!(import_config(text, "m", "M"), Err(ImportError::ArmSolution(_))));
}
