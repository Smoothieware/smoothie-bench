//! Random peripherals, sensing, inputs and the remaining lists for `support::random_definition`.
use super::support::Rng;
use bench_config::definition::*;
use bench_config::MachineDefinition;
use bench_types::{ActuatorId, LinkId, ToolId};

fn link(rng: &mut Rng) -> Option<LinkId> {
    rng.maybe(|r| LinkId::new(r.id("l")))
}

fn spindle(rng: &mut Rng) -> PeripheralDefinition {
    PeripheralDefinition::Spindle(SpindleDefinition {
        peripheral_id: rng.id("spindle"),
        name: rng.id("name"),
        attached_to: link(rng),
        enable_pin: rng.maybe(Rng::pin),
        direction_pin: rng.maybe(Rng::pin),
        speed_source: match rng.below(3) {
            0 => SpindleSpeedSource::Pwm {
                pin: rng.pin(),
                rpm_at_full_duty: rng.real(),
                min_duty: rng.real(),
                curve: PwmCurve::Linear,
            },
            1 => SpindleSpeedSource::NamedValue { key: rng.id("key") },
            _ => SpindleSpeedSource::Fixed { rpm: rng.real() },
        },
        max_rpm: rng.real(),
        min_rpm: rng.real(),
        spin_up_time_constant_ms: rng.real(),
        tool_mount: rng.id("m"),
        power_watts: rng.maybe(Rng::real),
    })
}

fn heater(rng: &mut Rng) -> PeripheralDefinition {
    let kind = [HeaterKind::Hotend, HeaterKind::Bed, HeaterKind::Chamber, HeaterKind::Other][rng.count(3)];
    let mut thermal = ThermalModelParameters::defaults_for(kind);
    thermal.ambient_c = rng.real();
    thermal.sensor_lag_seconds = rng.maybe(Rng::real);
    thermal.heater_fault =
        [HeaterFault::Normal, HeaterFault::Disconnected, HeaterFault::StuckOn][rng.count(2)];
    thermal.sensor_fault =
        [SensorFault::Normal, SensorFault::Disconnected, SensorFault::Shorted, SensorFault::Frozen]
            [rng.count(3)];
    PeripheralDefinition::Heater(HeaterDefinition {
        peripheral_id: rng.id("heater"),
        name: String::new(),
        attached_to: link(rng),
        config_name: rng.id("cfg"),
        kind,
        designator: "T".into(),
        tool_id: rng.maybe(|r| r.below(4) as u8),
        heater_pin: rng.pin(),
        sensor_channel: rng.pin(),
        max_temp_c: rng.real(),
        thermal,
    })
}

fn handling(rng: &mut Rng) -> Vec<PeripheralDefinition> {
    vec![
        PeripheralDefinition::ToolChanger(ToolChangerDefinition {
            peripheral_id: rng.id("changer"),
            name: String::new(),
            attached_to: link(rng),
            kind: [ToolChangerKind::Carousel, ToolChangerKind::RackLinear, ToolChangerKind::ManualPause]
                [rng.count(2)],
            slots: (0..rng.count(2))
                .map(|_| ToolSlot {
                    assembly_id: None,
                    workshop_item_id: None,
                    slot_id: rng.id("slot"),
                    position_mm: rng.reals(),
                    tool_id: rng.maybe(|r| ToolId::new(r.id("t"))),
                    occupied: rng.flip(),
                })
                .collect(),
            drawbar_pin: rng.maybe(Rng::pin),
            tool_present_input: rng.maybe(Rng::pin),
            drawbar_motor: None,
            spindle: rng.id("spindle"),
            selection: None,
            fork: None,
            slot_tolerance_mm: rng.maybe(Rng::real),
            release_move_tolerance_mm: rng.maybe(Rng::real),
            tool_present_timeout_s: rng.maybe(Rng::real),
            sequence_hint: if rng.flip() {
                ToolChangeSequence::ToolChangeRecord
            } else {
                ToolChangeSequence::DrawbarCycle
            },
        }),
        PeripheralDefinition::Gripper(GripperDefinition {
            peripheral_id: rng.id("gripper"),
            name: String::new(),
            attached_to: link(rng),
            vacuum_pin: rng.maybe(Rng::pin),
            valve_pin: rng.maybe(Rng::pin),
            nozzle_diameter_mm: rng.real(),
            max_part_mass_g: rng.real(),
            tool_mount: rng.id("m"),
            place_targets_mm: vec![rng.reals()],
            jaw_range_mm: rng.flip().then(|| [rng.real(), rng.real()]),
            place_tolerance_mm: rng.real(),
            max_drop_mm: rng.real(),
            place_target_yaws_deg: vec![rng.real()],
            place_yaw_tolerance_deg: rng.real(),
        }),
        PeripheralDefinition::Feeder(FeederDefinition {
            peripheral_id: rng.id("feeder"),
            name: String::new(),
            attached_to: link(rng),
            kind: if rng.flip() { FeederKind::Tape } else { FeederKind::Tray },
            pick_position_mm: rng.reals(),
            part_count: rng.below(100) as u32,
            advance_pin: rng.maybe(Rng::pin),
            advance_s: rng.real(),
            part_width_mm: rng.maybe(Rng::real),
        }),
        PeripheralDefinition::Sensor(SensorDefinition {
            peripheral_id: rng.id("sensor"),
            name: String::new(),
            attached_to: link(rng),
            kind: [
                SensorKind::DoorSwitch,
                SensorKind::FilamentRunout,
                SensorKind::ToolPresent,
                SensorKind::Other,
            ][rng.count(3)],
            input: InputId::new(rng.id("in")),
        }),
    ]
}

pub fn peripherals(rng: &mut Rng) -> Vec<PeripheralDefinition> {
    let mut all = vec![
        spindle(rng),
        PeripheralDefinition::Extruder(ExtruderDefinition {
            peripheral_id: rng.id("extruder"),
            name: String::new(),
            attached_to: link(rng),
            actuator: ActuatorId(rng.below(6) as u8),
            filament_diameter_mm: rng.real(),
            nozzle_diameter_mm: rng.real(),
            hotend: rng.id("heater"),
            min_extrusion_temp_c: rng.real(),
            spool: SpoolDefinition {
                length_mm: rng.real(),
                material: "pla".into(),
                density_g_cm3: rng.real(),
            },
            tool_mount: rng.id("m"),
            retraction_detection_mm: rng.real(),
        }),
        heater(rng),
        PeripheralDefinition::Fan(FanDefinition {
            peripheral_id: rng.id("fan"),
            name: String::new(),
            attached_to: link(rng),
            pwm_pin: rng.pin(),
            max_rpm: rng.real(),
        }),
        PeripheralDefinition::Laser(LaserDefinition {
            peripheral_id: rng.id("laser"),
            name: String::new(),
            attached_to: link(rng),
            enable_pin: rng.maybe(Rng::pin),
            power_source: if rng.flip() {
                LaserPowerSource::Pwm { pin: rng.pin(), frequency_hz_hint: rng.maybe(Rng::real) }
            } else {
                LaserPowerSource::NamedValue { key: rng.id("key") }
            },
            max_power_w: rng.real(),
            spot_diameter_mm: rng.real(),
            wavelength_nm: rng.real(),
            tool_mount: rng.id("m"),
            focus_distance_mm: rng.maybe(Rng::real),
            safety_interlock: rng.maybe(Rng::pin),
            fall_policy: bench_config::definition::FallPolicy::default(),
        }),
        PeripheralDefinition::Relay(RelayDefinition {
            peripheral_id: rng.id("relay"),
            name: String::new(),
            attached_to: link(rng),
            output_pin: rng.pin(),
            purpose: [
                RelayPurpose::Coolant,
                RelayPurpose::VacuumPump,
                RelayPurpose::DustCollector,
                RelayPurpose::Lights,
                RelayPurpose::PenSolenoid,
                RelayPurpose::Other,
            ][rng.count(4)],
        }),
        PeripheralDefinition::Servo(ServoDefinition {
            peripheral_id: rng.id("servo"),
            name: String::new(),
            attached_to: link(rng),
            pwm_pin: rng.pin(),
            angle_at_duty: (0..rng.count(3)).map(|_| (rng.real(), rng.real())).collect(),
            pen_down_range_deg: rng.maybe(|r| [r.real(), r.real()]),
            purpose: [ServoPurpose::PenLift, ServoPurpose::ProbeDeploy, ServoPurpose::Other][rng.count(2)],
        }),
    ];
    all.extend(handling(rng));
    // Keep a random subset in a random order.
    let keep = rng.count(all.len() as u64);
    let mut picked = Vec::new();
    for _ in 0..keep {
        let index = rng.below(all.len() as u64) as usize;
        picked.push(all.swap_remove(index));
    }
    picked
}

pub fn sensing(rng: &mut Rng, definition: &mut MachineDefinition) {
    definition.endstops = (0..rng.count(3))
        .map(|_| EndstopDefinition {
            endstop_id: rng.id("es"),
            axis: rng.axis(),
            end: if rng.flip() { AxisEnd::Min } else { AxisEnd::Max },
            input: InputId::new(rng.id("in")),
            config_instance: rng.maybe(|r| r.id("minx")),
            trigger_position: rng.real(),
            hysteresis: rng.real(),
            position_basis: if rng.flip() { EndstopBasis::Axis } else { EndstopBasis::Actuator },
            actuator: rng.maybe(|r| ActuatorId(r.below(6) as u8)),
        })
        .collect();
    definition.probes = (0..rng.count(2))
        .map(|_| ProbeDefinition {
            probe_id: rng.id("probe"),
            kind: match rng.below(5) {
                0 => ProbeKind::Mechanical,
                1 => ProbeKind::Conductive,
                2 => ProbeKind::ToolSetter,
                3 => ProbeKind::Optical { threshold_mm: rng.real() },
                _ => ProbeKind::Inductive { threshold_mm: rng.real() },
            },
            input: InputId::new(rng.id("in")),
            tip: match rng.below(3) {
                0 => ProbeTip::Sphere { radius: rng.real() },
                1 => ProbeTip::Cylinder { radius: rng.real(), height: rng.real() },
                _ => ProbeTip::Point,
            },
            attached_to: rng.id("m"),
            tool_length_gauge_offset_mm: None,
            trigger_travel_mm: rng.real(),
            deploy_pin: rng.maybe(Rng::pin),
            repeatability_mm: rng.real(),
            overtravel_mm: rng.real(),
            debounce_us: rng.below(1000) as u32,
        })
        .collect();
    definition.inputs = (0..rng.count(4))
        .map(|_| InputDefinition {
            input_id: InputId::new(rng.id("in")),
            pin: rng.pin(),
            active_level: rng.flip(),
            latency_us: rng.maybe(|r| r.below(500) as u32),
            kind: match rng.below(8) {
                0 => InputKind::Endstop { endstop_id: rng.id("es") },
                1 => InputKind::Probe { probe_id: rng.id("probe") },
                2 => InputKind::ToolPresent { changer_id: rng.id("changer") },
                3 => InputKind::ToolClamped { changer_id: rng.id("changer") },
                4 => InputKind::FilamentRunout { extruder_id: rng.id("extruder") },
                5 => InputKind::VacuumPressure { gripper_id: rng.id("gripper") },
                6 => InputKind::DoorClosed,
                _ => InputKind::Static { level: rng.flip() },
            },
        })
        .collect();
    definition.workholding = (0..rng.count(2))
        .map(|_| WorkholdingDefinition {
            workholding_id: rng.id("wh"),
            kind: [
                WorkholdingKind::Table,
                WorkholdingKind::Vise,
                WorkholdingKind::Fixture,
                WorkholdingKind::Chuck,
                WorkholdingKind::TiltTable,
                WorkholdingKind::VacuumBed,
                WorkholdingKind::Pallet,
            ][rng.count(6)],
            attached_to: LinkId::new(rng.id("l")),
            footprint: rng.shape(),
            conductive: rng.flip(),
            mount_offset: rng.transform(),
        })
        .collect();
    definition.cameras = (0..rng.count(2))
        .map(|_| CameraDefinition {
            id: CameraId::new(rng.id("cam")),
            name: rng.id("n"),
            mount: CameraMount::Link { link: LinkId::new(rng.id("l")), offset: rng.transform() },
            lens: Lens::Pinhole {
                fov_vertical_deg: Some(rng.real()),
                intrinsics: None,
                distortion: None,
                near_mm: 1.0,
                far_mm: 5000.0,
            },
            image: ImageSettings::default(),
            effects: Vec::new(),
            lighting: LightingOverride::default(),
            enabled: true,
        })
        .collect();
    definition.environment = EnvironmentDefinition {
        floor: rng.flip(),
        enclosure: rng.maybe(Rng::shape),
        light_direction: rng.reals(),
    };
    definition.processes = (0..rng.count(3))
        .map(|_| ProcessSelection {
            process: [
                ProcessKind::Milling,
                ProcessKind::Extrusion,
                ProcessKind::Laser,
                ProcessKind::Plotting,
                ProcessKind::PickAndPlace,
                ProcessKind::Probing,
                ProcessKind::ToolChanging,
                ProcessKind::Custom,
            ][rng.count(7)],
            tool_mount: rng.maybe(|r| r.id("m")),
        })
        .collect();
    definition.pin_bindings = (0..rng.count(3))
        .map(|_| PinBinding {
            pin: rng.pin(),
            owner: match rng.below(3) {
                0 => PinOwner::Peripheral { id: rng.id("p"), role: "enable".into() },
                1 => PinOwner::Input { id: InputId::new(rng.id("in")) },
                _ => PinOwner::Unused,
            },
            inverted: rng.flip(),
            shared: rng.flip(),
        })
        .collect();
    definition.field_notes = (0..rng.count(2))
        .map(|i| FieldNote {
            path: format!("/axes/{i}/max"),
            origin: if rng.flip() { FieldOrigin::Imported } else { FieldOrigin::Defaulted },
            note: rng.id("note"),
        })
        .collect();
}
