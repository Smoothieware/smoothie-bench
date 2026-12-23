//! One test per non-pin finding code of spec 03 3.14: each defect yields exactly its code.
use super::support::{codes, corexy, mill};
use bench_config::definition::*;
use bench_config::finding::*;
use bench_config::{check_declared_actuators, check_meshes, validate, MachineDefinition};
use bench_types::{ActuatorId, AxisId, BoardId, JointId, LinkId};

/// Asserts that `definition` (no boards) yields findings of `code` only, and returns how many.
pub fn only(definition: &MachineDefinition, code: &str) -> usize {
    let findings = validate(definition, &[]);
    assert_eq!(codes(&findings), [code], "{findings:#?}");
    findings.len()
}

#[test]
fn code_table_matches_spec_3_14() {
    use FindingSeverity::{Error, Warning};
    let warnings = [
        DEF_ACTUATOR_UNBOUND,
        DEF_INPUT_UNREFERENCED,
        DEF_NO_FIRMWARE_SOLUTION,
        DEF_MESH_MISSING,
        DEF_STEPS_PER_UNIT_MISSING,
        DEF_FIVE_AXIS_UNBALANCED,
        DEF_HEAD_WITHOUT_DEVICE,
    ];
    assert_eq!(ALL_DEFINITION_CODES.len(), 29);
    assert!(ALL_DEFINITION_CODES.contains(&(DEF_CHANGER_PARAMS, Error)));
    for (code, severity) in ALL_DEFINITION_CODES {
        assert_eq!(*severity, if warnings.contains(code) { Warning } else { Error }, "{code}");
        assert_eq!(severity_of(code), *severity);
    }
}

#[test]
fn baseline_templates_have_no_findings() {
    assert!(validate(&mill(), &[]).is_empty());
    assert!(validate(&corexy(), &[]).is_empty());
}

#[test]
fn duplicate_id() {
    let mut d = mill();
    d.axes.push(d.axes[0].clone());
    d.cameras.push(d.cameras[0].clone());
    assert_eq!(only(&d, DEF_DUPLICATE_ID), 2);
    let finding = &validate(&d, &[])[0];
    assert_eq!(finding.path, "/axes/3/axis_id");
    assert!(finding.is_error());
}

#[test]
fn unknown_reference() {
    let mut d = mill();
    d.tools[0].attached_to = LinkId::new("nowhere");
    d.processes[0].tool_mount = Some("nowhere".into());
    d.tree.joints[0].value_source = JointValueSource::Axis { axis: AxisId('q') };
    assert_eq!(only(&d, DEF_UNKNOWN_REFERENCE), 3);
    let mut d = mill();
    d.tree.joints[2].parent_link = LinkId::new("ghost");
    assert_eq!(
        only(&d, DEF_UNKNOWN_REFERENCE),
        1,
        "z_slide behind an unknown parent link is not also an orphan"
    );
    let mut d = mill();
    d.tree.root = LinkId::new("ground");
    assert_eq!(only(&d, DEF_UNKNOWN_REFERENCE), 1, "unknown root only; frame is the end of every chain");
}

#[test]
fn drawbar_motor_must_name_an_actuator() {
    let template = bench_config::MACHINE_TEMPLATES.iter().find(|t| t.template_id == "makera_carvera").unwrap();
    let mut d = template.definition().unwrap();
    assert!(validate(&d, &[]).iter().all(|f| f.code != DEF_UNKNOWN_REFERENCE));
    for peripheral in &mut d.peripherals {
        if let bench_config::definition::PeripheralDefinition::ToolChanger(changer) = peripheral {
            changer.drawbar_motor.as_mut().unwrap().actuator = 9;
        }
    }
    assert_eq!(only(&d, DEF_UNKNOWN_REFERENCE), 1);
}

#[test]
fn tree_cycle() {
    let mut d = mill();
    let mut back = d.tree.joints[2].clone();
    back.joint_id = JointId::new("joint_loop");
    back.parent_link = LinkId::new("z_slide");
    d.tree.joints.push(back);
    d.tree.links[2].parent_joint = Some(JointId::new("joint_loop"));
    assert_eq!(only(&d, DEF_TREE_CYCLE), 1, "x_gantry -> z_slide -> x_gantry is one cycle");
    let mut d = mill();
    d.tree.links[2].parent_joint = Some(JointId::new("joint_y"));
    assert_eq!(only(&d, DEF_TREE_CYCLE), 1, "two links on one joint");
}

#[test]
fn orphan_link() {
    let mut d = mill();
    d.tree.links[1].parent_joint = None;
    assert_eq!(only(&d, DEF_ORPHAN_LINK), 1);
    let mut d = mill();
    d.tree.links[2].parent_joint = None;
    assert_eq!(only(&d, DEF_ORPHAN_LINK), 2, "x_gantry and z_slide below it");
}

#[test]
fn matrix_singular() {
    let mut d = corexy();
    let KinematicsDefinition::LinearMatrix(m) = &mut d.kinematics else { unreachable!() };
    m.matrix_actuator_from_joint[1] = vec![2.0, 2.0, 0.0];
    assert_eq!(only(&d, DEF_MATRIX_SINGULAR), 1);
    let KinematicsDefinition::LinearMatrix(m) = &mut d.kinematics else { unreachable!() };
    m.matrix_actuator_from_joint.pop();
    assert_eq!(only(&d, DEF_MATRIX_SINGULAR), 1, "non-square");
}

#[test]
fn limit_order() {
    let mut d = mill();
    d.axes[0].max = d.axes[0].min;
    d.tree.joints[0].limits = Some((5.0, -5.0));
    assert_eq!(only(&d, DEF_LIMIT_ORDER), 2);
}

#[test]
fn actuator_unbound() {
    let d = mill();
    let declared = [ActuatorId(0), ActuatorId(1), ActuatorId(2), ActuatorId(3)];
    let findings = check_declared_actuators(&d, &BoardId::from_index(0), &declared);
    assert_eq!(codes(&findings), [DEF_ACTUATOR_UNBOUND]);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].severity, FindingSeverity::Warning);
}

#[test]
fn input_unreferenced() {
    let mut d = mill();
    d.endstops[0].input = InputId::new("nothing");
    d.inputs[3].kind = InputKind::Probe { probe_id: "ghost".into() };
    assert_eq!(only(&d, DEF_INPUT_UNREFERENCED), 2);
}

#[test]
fn thermal_params() {
    let mut d = corexy();
    let PeripheralDefinition::Heater(h) = &mut d.peripherals[1] else { unreachable!() };
    h.thermal.beta_kelvin = 0.0;
    h.thermal.time_constant_seconds = f64::NAN;
    h.thermal.ambient_c = f64::INFINITY;
    assert_eq!(only(&d, DEF_THERMAL_PARAMS), 3);
}

#[test]
fn extruder_params() {
    let mut d = corexy();
    let extruder = d
        .peripherals
        .iter_mut()
        .find_map(|p| match p {
            PeripheralDefinition::Extruder(e) => Some(e),
            _ => None,
        })
        .expect("the printer has an extruder");
    extruder.nozzle_diameter_mm = 0.0;
    extruder.filament_diameter_mm = f64::NAN;
    extruder.min_extrusion_temp_c = -1.0;
    extruder.spool.length_mm = -5.0;
    assert_eq!(only(&d, DEF_EXTRUDER_PARAMS), 4);
}

#[test]
fn no_firmware_solution() {
    let mut d = mill();
    d.kinematics = KinematicsDefinition::Polar(PolarKinematics {
        radius_actuator: ActuatorId(0),
        angle_actuator: ActuatorId(1),
        angle_direction_sign: 1,
        angle_zero_offset_deg: 0.0,
    });
    assert_eq!(only(&d, DEF_NO_FIRMWARE_SOLUTION), 1);
    assert!(!validate(&d, &[])[0].is_error());
    let mut d = corexy();
    let KinematicsDefinition::LinearMatrix(matrix) = d.kinematics.clone() else { unreachable!() };
    d.kinematics = KinematicsDefinition::Custom(CustomKinematics { matrix });
    assert_eq!(only(&d, DEF_NO_FIRMWARE_SOLUTION), 1);
}

#[test]
fn tool_mount_missing() {
    let mut d = mill();
    let PeripheralDefinition::Spindle(s) = &mut d.peripherals[0] else { unreachable!() };
    s.tool_mount = "nowhere".into();
    assert_eq!(only(&d, DEF_TOOL_MOUNT_MISSING), 1);
}

#[test]
fn mesh_missing() {
    let mut d = mill();
    d.tree.links[0].visual[0].shape = Shape::MeshFile { path: "meshes/frame.stl".into(), scale: 1.0 };
    d.environment.enclosure = Some(Shape::MeshFile { path: "meshes/box.stl".into(), scale: 1.0 });
    let findings = check_meshes(&d, &|path| path == "meshes/box.stl");
    assert_eq!(codes(&findings), [DEF_MESH_MISSING]);
    assert_eq!(findings[0].path, "/tree/links/0/visual/0/shape");
    assert_eq!(findings.len(), 1);
    assert!(validate(&d, &[]).is_empty(), "validate itself never touches the file system");
}

#[test]
fn kinematics_geometry() {
    let mut d = mill();
    d.kinematics = KinematicsDefinition::Delta(DeltaKinematics {
        arm_length: 100.0,
        tower_radius: 120.0,
        tower_radius_trim: [0.0; 3],
        tower_angle_trim_deg: [0.0; 3],
        carriage_height_offset: [0.0; 3],
        print_radius: 80.0,
        effector_offset: [0.0; 2],
    });
    assert_eq!(only(&d, DEF_KINEMATICS_GEOMETRY), 1);
    let KinematicsDefinition::Delta(delta) = &mut d.kinematics else { unreachable!() };
    delta.arm_length = 215.0;
    delta.tower_radius = 100.0;
    assert!(validate(&d, &[]).is_empty(), "L = 215 > R = 100 is valid");
}

#[test]
fn steps_per_unit_missing() {
    let mut d = mill();
    d.actuators[0].steps_per_unit = None;
    assert_eq!(only(&d, DEF_STEPS_PER_UNIT_MISSING), 1);
}

#[test]
fn five_axis_unbalanced() {
    let mut d = mill();
    let arrangement = FiveAxisArrangement::TableTable { tilt_axis: AxisId('x'), rotate_axis: AxisId('y') };
    d.kinematics = KinematicsDefinition::FiveAxis(FiveAxisKinematics { arrangement, pivot_offset: [0.0; 3] });
    assert_eq!(only(&d, DEF_FIVE_AXIS_UNBALANCED), 2, "x and y are linear axes on prismatic joints");
    // Make x rotary and drive a revolute joint with it: only y stays unbalanced.
    d.axes[0].kind = AxisKind::Rotary;
    d.tree.joints[1].kind = JointKind::Revolute;
    assert_eq!(only(&d, DEF_FIVE_AXIS_UNBALANCED), 1);
}

#[test]
fn schema_version() {
    let mut d = mill();
    d.schema_version = 7;
    assert_eq!(only(&d, DEF_SCHEMA_VERSION), 1);
}

#[test]
fn all_findings_are_returned_together() {
    let mut d = corexy();
    d.schema_version = CURRENT_SCHEMA_VERSION + 1;
    d.axes.push(d.axes[0].clone());
    d.axes[1].min = 999.0;
    d.tools[0].attached_to = LinkId::new("nowhere");
    d.tree.links[1].parent_joint = None;
    d.actuators[2].steps_per_unit = None;
    d.endstops[0].input = InputId::new("nothing");
    d.inputs[1].pin = PinRef::new("PD0");
    d.inputs[2].pin = PinRef::new("1.25");
    let KinematicsDefinition::LinearMatrix(m) = &mut d.kinematics else { unreachable!() };
    m.matrix_actuator_from_joint[2] = vec![0.0; 3];
    let PeripheralDefinition::Extruder(e) = &mut d.peripherals[0] else { unreachable!() };
    e.tool_mount = "gone".into();
    let PeripheralDefinition::Heater(h) = &mut d.peripherals[2] else { unreachable!() };
    h.thermal.pullup_ohms = -1.0;
    assert_eq!(
        codes(&validate(&d, &[])),
        [
            DEF_DUPLICATE_ID,
            DEF_INPUT_UNREFERENCED,
            DEF_LIMIT_ORDER,
            DEF_MATRIX_SINGULAR,
            DEF_ORPHAN_LINK,
            DEF_PIN_CONFLICT,
            DEF_PIN_SYNTAX,
            DEF_SCHEMA_VERSION,
            DEF_STEPS_PER_UNIT_MISSING,
            DEF_THERMAL_PARAMS,
            DEF_TOOL_MOUNT_MISSING,
            DEF_UNKNOWN_REFERENCE,
        ]
    );
}

#[test]
fn a_gripper_with_negative_limits_or_a_reversed_jaw_range_is_refused() {
    let mut definition = bench_config::machine_template("pick_place_scara").unwrap().definition().unwrap();
    let gripper = definition
        .peripherals
        .iter_mut()
        .find_map(|p| match p {
            PeripheralDefinition::Gripper(gripper) => Some(gripper),
            _ => None,
        })
        .expect("gripper");
    gripper.place_tolerance_mm = -0.1;
    gripper.jaw_range_mm = Some([5.0, 1.0]);
    assert_eq!(only_repeated(&definition, DEF_GRIPPER_PARAMS), 2);
}

#[test]
fn milling_options_round_trip_and_a_zero_tool_life_is_refused() {
    let mut definition = bench_config::machine_template("mill_3axis_300").unwrap().definition().unwrap();
    definition.milling = Some(MillingOptions { crash_policy: CrashPolicy::Pause, tool_life_mm3: Some(0.0) });
    let text = bench_config::to_toml(&definition).unwrap();
    assert_eq!(bench_config::parse_definition(&text).unwrap().milling, definition.milling);
    assert_eq!(only_repeated(&definition, DEF_MILLING_PARAMS), 1);
    definition.milling = None;
    definition.plot_sheet =
        Some(PlotSheet { origin_mm: [0.0, 0.0], size_mm: [0.0, 10.0], max_feed_mm_s: None });
    assert_eq!(only_repeated(&definition, DEF_PLOT_SHEET), 1);
}

/// Like [`only`] for a defect found more than once.
fn only_repeated(definition: &MachineDefinition, code: &str) -> usize {
    let findings = validate(definition, &[]);
    assert!(findings.iter().all(|finding| finding.code == code), "{findings:#?}");
    findings.len()
}

#[test]
fn selection_maps_survive_reordering_and_separate_probe_from_unload() {
    for name in ["makera_carvera", "makera_a1s_atc"] {
        let mut def = bench_config::machine_template(name).unwrap().definition().unwrap();
        for peripheral in &mut def.peripherals {
            if let PeripheralDefinition::ToolChanger(rack) = peripheral {
                rack.slots.reverse();
                let probe = rack.slots.last_mut().unwrap();
                probe.slot_id = "wireless".into();
                let numbers = &mut rack.selection.as_mut().unwrap().numbers;
                assert_eq!(numbers.remove("t0"), Some(0));
                numbers.insert("wireless".into(), 0);
            }
        }
        let text = bench_config::to_toml(&def).unwrap();
        let restored = bench_config::parse_definition(&text).unwrap();
        assert_eq!(restored, def);
        let rack = restored.peripherals.iter().find_map(|p| match p {
            PeripheralDefinition::ToolChanger(rack) => Some(rack),
            _ => None,
        }).unwrap();
        assert_eq!(rack.selected_pocket(0), Some(rack.slots.len() - 1));
        assert!(!rack.is_unload(0));
        assert!(rack.is_unload(-1));
        assert_eq!(rack.selected_pocket(-1), None);
        let card = bench_config::smoothie::makera_tool_slots(&restored).unwrap();
        assert!(card.lines().last().unwrap().starts_with("0 "));
    }
}

#[test]
fn selection_rejects_missing_duplicate_unknown_negative_and_unload_numbers() {
    let source = bench_config::machine_template("mill_atc_300").unwrap().definition().unwrap();
    for case in 0..5 {
        let mut def = source.clone();
        for peripheral in &mut def.peripherals {
            let PeripheralDefinition::ToolChanger(rack) = peripheral else { continue };
            let map = rack.selection.as_mut().unwrap();
            match case {
                0 => { map.numbers.remove("t1"); }
                1 => { map.numbers.insert("t1".into(), 2); }
                2 => { map.numbers.insert("missing".into(), 7); }
                3 => { map.numbers.insert("t1".into(), -2); }
                _ => map.unload = 1,
            }
        }
        assert_eq!(only(&def, DEF_CHANGER_PARAMS), 1);
    }
}
