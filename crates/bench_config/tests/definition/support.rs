//! Shared fixtures: the templates, boards, and a deterministic random definition generator (SplitMix64; the
//! workspace has no proptest).
use bench_config::definition::*;
use bench_config::{
    machine_template, BoardDefinition, DefinitionFinding, MachineDefinition, PortMap, SdBacking,
};
use bench_types::{ActuatorId, AxisId, BoardId, JointId, LinkId, MachineId, ToolId};

pub fn mill() -> MachineDefinition {
    machine_template("mill_3axis_300").expect("mill template").definition().expect("mill parses")
}

pub fn corexy() -> MachineDefinition {
    machine_template("corexy_printer_250").expect("corexy template").definition().expect("corexy parses")
}

pub fn board(index: u8, machine: &str) -> BoardDefinition {
    BoardDefinition {
        board_id: BoardId::from_index(index),
        machine_id: MachineId::new(machine),
        name: format!("Board {index}"),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    }
}

/// Sorted, de-duplicated finding codes.
pub fn codes(findings: &[DefinitionFinding]) -> Vec<&str> {
    let mut codes: Vec<&str> = findings.iter().map(|f| f.code.as_str()).collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// SplitMix64.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn flip(&mut self) -> bool {
        self.next() & 1 == 1
    }

    /// Value in -1000..=1000 with three decimals (TOML-exact).
    pub fn real(&mut self) -> f64 {
        (self.below(2_000_001) as f64 - 1_000_000.0) / 1000.0
    }

    pub fn reals<const N: usize>(&mut self) -> [f64; N] {
        std::array::from_fn(|_| self.real())
    }

    pub fn id(&mut self, prefix: &str) -> String {
        format!("{prefix}_{}", self.below(1000))
    }

    pub fn maybe<T>(&mut self, make: impl FnOnce(&mut Self) -> T) -> Option<T> {
        if self.flip() {
            Some(make(self))
        } else {
            None
        }
    }

    pub fn count(&mut self, max: u64) -> usize {
        self.below(max + 1) as usize
    }

    pub fn axis(&mut self) -> AxisId {
        AxisId(char::from(b"xyzabcuvw"[self.count(8)]))
    }

    pub fn pin(&mut self) -> PinRef {
        let name = match self.below(5) {
            0 => format!("PWM{}_{}", 1 + self.below(2), 1 + self.below(4)),
            1 => format!("ADC1_{}", self.below(10)),
            2 => "nc".to_owned(),
            _ => format!(
                "P{}{}{}",
                char::from(b'A' + self.below(11) as u8),
                self.below(16),
                ["", "!", "^", "!o", "v"][self.count(4)]
            ),
        };
        match self.maybe(|r| BoardId::from_index(r.below(4) as u8)) {
            Some(board) => PinRef::on_board(board, name),
            None => PinRef::new(name),
        }
    }

    pub fn transform(&mut self) -> Transform {
        Transform { translation: self.reals(), rotation_euler_deg: self.reals() }
    }

    pub fn shape(&mut self) -> Shape {
        match self.below(5) {
            0 => Shape::Box { size: self.reals() },
            1 => Shape::Cylinder { radius: self.real(), height: self.real() },
            2 => Shape::Sphere { radius: self.real() },
            3 => Shape::Capsule { radius: self.real(), height: self.real() },
            _ => Shape::MeshFile { path: format!("meshes/{}.stl", self.id("m")), scale: self.real() },
        }
    }
}

fn matrix(rng: &mut Rng) -> LinearMatrixKinematics {
    let n = 1 + rng.count(3);
    LinearMatrixKinematics {
        inputs: (0..n).map(|i| ActuatorId(i as u8)).collect(),
        outputs: (0..n).map(|i| JointId::new(format!("j{i}"))).collect(),
        matrix_actuator_from_joint: (0..n).map(|_| (0..n).map(|_| rng.real()).collect()).collect(),
    }
}

fn kinematics(rng: &mut Rng) -> KinematicsDefinition {
    match rng.below(8) {
        0 => KinematicsDefinition::Cartesian,
        1 => KinematicsDefinition::LinearMatrix(matrix(rng)),
        2 => KinematicsDefinition::Delta(DeltaKinematics {
            arm_length: rng.real(),
            tower_radius: rng.real(),
            tower_radius_trim: rng.reals(),
            tower_angle_trim_deg: rng.reals(),
            carriage_height_offset: rng.reals(),
            print_radius: rng.real(),
            effector_offset: rng.reals(),
        }),
        3 => KinematicsDefinition::RotaryDelta(RotaryDeltaKinematics {
            delta_e: rng.real(),
            mirror_xy: rng.flip(),
            ..Default::default()
        }),
        4 => KinematicsDefinition::Scara(ScaraKinematics { offset: rng.reals(), ..Default::default() }),
        5 => KinematicsDefinition::Polar(PolarKinematics {
            radius_actuator: ActuatorId(0),
            angle_actuator: ActuatorId(1),
            angle_direction_sign: -1,
            angle_zero_offset_deg: rng.real(),
        }),
        6 => {
            let arrangement = match rng.below(3) {
                0 => FiveAxisArrangement::TableTable { tilt_axis: rng.axis(), rotate_axis: rng.axis() },
                1 => FiveAxisArrangement::HeadHead { first_axis: rng.axis(), second_axis: rng.axis() },
                _ => FiveAxisArrangement::HeadTable { head_axis: rng.axis(), table_axis: rng.axis() },
            };
            KinematicsDefinition::FiveAxis(FiveAxisKinematics { arrangement, pivot_offset: rng.reals() })
        }
        _ => KinematicsDefinition::Custom(CustomKinematics { matrix: matrix(rng) }),
    }
}

fn link(rng: &mut Rng, index: usize) -> LinkDefinition {
    LinkDefinition {
        link_id: LinkId::new(format!("l{index}")),
        parent_joint: rng.maybe(|r| JointId::new(r.id("j"))),
        origin: rng.transform(),
        visual: (0..rng.count(2))
            .map(|_| VisualDefinition {
                shape: rng.shape(),
                offset: rng.transform(),
                color: [0.25, 0.5, 0.75, 1.0],
                material_name: rng.maybe(|r| r.id("mat")),
            })
            .collect(),
        collision: (0..rng.count(2))
            .map(|_| CollisionShape { shape: rng.shape(), offset: rng.transform(), conductive: rng.flip() })
            .collect(),
        attachments: (0..rng.count(3))
            .map(|_| match rng.below(5) {
                0 => Attachment::ToolMount {
                    mount_id: rng.id("m"),
                    offset: rng.transform(),
                    tool_axis: rng.reals(),
                },
                1 => Attachment::WorkpieceMount { mount_id: rng.id("w"), offset: rng.transform() },
                2 => {
                    Attachment::CameraMount { camera_id: CameraId::new(rng.id("c")), offset: rng.transform() }
                }
                3 => Attachment::ProbeTip { probe_id: rng.id("p"), offset: rng.transform() },
                _ => Attachment::Marker { name: rng.id("k"), offset: rng.transform() },
            })
            .collect(),
    }
}

fn joint(rng: &mut Rng, index: usize) -> JointDefinition {
    JointDefinition {
        joint_id: JointId::new(format!("j{index}")),
        parent_link: LinkId::new(rng.id("l")),
        kind: [JointKind::Fixed, JointKind::Prismatic, JointKind::Revolute][rng.count(2)],
        axis_in_parent: rng.reals(),
        value_source: match rng.below(4) {
            0 => JointValueSource::SolverOutput { joint: JointId::new(rng.id("j")) },
            1 => JointValueSource::Axis { axis: rng.axis() },
            2 => JointValueSource::Constant { value: rng.real() },
            _ => JointValueSource::Peripheral { peripheral: rng.id("p"), field: "angle".into() },
        },
        limits: rng.maybe(|r| (r.real(), r.real())),
        scale: rng.real(),
        offset: rng.real(),
    }
}

/// A random definition: every enum variant is reachable, ids and references are random (often dangling), so it
/// exercises serialization rather than validity.
pub fn random_definition(seed: u64) -> MachineDefinition {
    let rng = &mut Rng::new(seed);
    let mut definition = mill();
    definition.machine_id = MachineId::new(rng.id("machine"));
    definition.description = format!("seed {seed}");
    definition.kinematics = kinematics(rng);
    definition.axes = (0..rng.count(5))
        .map(|_| AxisDefinition {
            axis_id: rng.axis(),
            kind: if rng.flip() { AxisKind::Linear } else { AxisKind::Rotary },
            min: rng.real(),
            max: rng.real(),
            home_position: rng.real(),
            home_direction: [HomeDirection::Min, HomeDirection::Max, HomeDirection::None][rng.count(2)],
            max_speed: rng.real(),
            max_acceleration: rng.real(),
            rotary_wraps: rng.flip(),
        })
        .collect();
    definition.actuators = (0..rng.count(5))
        .map(|i| ActuatorBinding {
            board: rng.maybe(|r| BoardId::from_index(r.below(3) as u8)),
            actuator: ActuatorId(i as u8),
            role: match rng.below(4) {
                0 => ActuatorRole::Motion { axis: rng.axis() },
                1 => ActuatorRole::Coupled { solver_input: rng.below(3) as u8 },
                2 => ActuatorRole::Extruder { extruder_id: rng.id("e") },
                _ => ActuatorRole::Auxiliary { name: rng.id("aux") },
            },
            steps_per_unit: rng.maybe(Rng::real),
            direction_sign: if rng.flip() { 1 } else { -1 },
            unit: if rng.flip() { ActuatorUnit::Millimetre } else { ActuatorUnit::Degree },
            gear_ratio: rng.real(),
        })
        .collect();
    definition.power_on = PowerOnDefinition {
        actuator_positions: (0..rng.count(3)).map(|i| (ActuatorId(i as u8), rng.real())).collect(),
        seeded_actuator_positions: None,
        homed: rng.flip(),
        assumed_firmware_zero: rng.flip(),
    };
    definition.tree.links = (0..=rng.count(4)).map(|i| link(rng, i)).collect();
    definition.tree.joints = (0..rng.count(4)).map(|i| joint(rng, i)).collect();
    definition.tools = (0..rng.count(2))
        .map(|_| ToolMount {
            mount_id: rng.id("m"),
            attached_to: LinkId::new(rng.id("l")),
            accepts: vec![ToolKind::Endmill, ToolKind::VBit, ToolKind::ProbeTip][..rng.count(3)].to_vec(),
            default_tool: rng.maybe(|r| ToolId::new(r.id("t"))),
            tool_axis: rng.reals(),
            selected_when: rng.maybe(|r| ToolSelector { pin: r.pin(), level: r.flip() }),
        })
        .collect();
    definition.peripherals = super::support_peripherals::peripherals(rng);
    super::support_peripherals::sensing(rng, &mut definition);
    definition.design = rng.maybe(random_design);
    definition
}

/// A saved wizard answer set with random numbers, optional fields and acknowledgements-free progress.
fn random_design(rng: &mut Rng) -> design::MachineDesign {
    use design::{DesignPriority, FrameClass, MachineDesign, PurposeAnswers, WizardProgress};
    let priority = match rng.count(2) {
        0 => DesignPriority::Speed,
        1 => DesignPriority::Balanced,
        _ => DesignPriority::Rigidity,
    };
    MachineDesign {
        starting_tool: None,
        first_workpiece: None,
        design_version: design::DESIGN_VERSION,
        catalogue_version: rng.id("cat"),
        purpose: PurposeAnswers {
            processes: vec![ProcessKind::Milling, ProcessKind::Laser][..rng.count(2)].to_vec(),
            materials: (0..rng.count(3)).map(|_| rng.id("mat")).collect(),
            part_size_mm: rng.reals(),
            part_mass_kg: rng.real(),
            tolerance_mm: rng.real(),
            priority,
            footprint_limit_mm: rng.maybe(Rng::reals),
            mains_power_w: rng.maybe(Rng::real),
            enclosed: rng.maybe(Rng::flip),
        },
        tools: Vec::new(),
        heads: Vec::new(),
        architecture: None,
        frame_class: rng.maybe(|r| match r.count(2) {
            0 => FrameClass::Light,
            1 => FrameClass::Medium,
            _ => FrameClass::Heavy,
        }),
        axes: Vec::new(),
        accessories: Vec::new(),
        electronics: design::ElectronicsChoice::default(),
        acknowledgements: Vec::new(),
        generated_fields: (0..rng.count(3)).map(|_| (rng.id("k"), rng.id("v"))).collect(),
        progress: WizardProgress { current_step: rng.id("step"), completed_steps: vec![rng.id("done")] },
    }
}
