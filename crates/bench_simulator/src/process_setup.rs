//! The processes of a machine session (spec 05 5.2.1 and 5.5.9): milling always, then one extrusion process per
//! extruder of the definition, in definition order. Each extrusion process gets its nozzle's fixed offset from
//! the default tool tip (the first `[[tools]]` mount), read from the kinematic tree, its material's print
//! properties from the material library and its spool from the definition.
use bench_config::definition::{HeaterKind, PeripheralDefinition};
use bench_config::definition::{Shape, WorkholdingKind};
use bench_config::MachineDefinition;
use bench_machine::tree::NamedFrameId;
use bench_machine::KinematicTree;
use bench_processes::fdm::spool::SpoolModel;
use bench_processes::fdm::thermal_gate::ThermalGate;
use bench_processes::fdm::{ExtrusionParams, ExtrusionProcess};
use bench_processes::mill::holder::FixtureBox;
use bench_processes::{
    Dispatcher, LaserParams, LaserProcess, MillParams, MillProcess, PlotProcess, ToolLibrary,
};
use bench_types::Isometry3;
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::types::MaterialId;
use glam::DVec3;

/// Runout sensor trigger point, mm of filament left (spec 05 5.11).
pub const RUNOUT_MM: f64 = 0.0;

/// One extruder as the session sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtruderSetup {
    /// Process settings.
    pub params: ExtrusionParams,
    /// Thermal gate limits: minimum extrusion, recommended minimum and maximum, °C.
    pub temps: (f64, f64, f64),
    /// Spool length, mm.
    pub spool_mm: f64,
    /// Spool material name.
    pub spool_material: String,
    /// Spool density, g/cm³.
    pub density_g_cm3: f64,
}

/// The extruders of `def`, with nozzle offsets from `tree` (a nozzle on another link than the default tool tip
/// gets the identity offset: assumption in the M4 report).
#[must_use]
pub fn extruders(
    def: &MachineDefinition,
    tree: &KinematicTree,
    materials: &MaterialTable,
) -> Vec<ExtruderSetup> {
    let tool = tree.named_frame(NamedFrameId::TOOL_TIP);
    let bed_min = |material: Option<&bench_workpiece::materials::Material>| {
        let has_bed = def
            .peripherals
            .iter()
            .any(|p| matches!(p, PeripheralDefinition::Heater(h) if h.kind == HeaterKind::Bed));
        material.and_then(|m| m.print.as_ref()).filter(|_| has_bed).map(|p| p.bed_temp_min_c)
    };
    def.peripherals
        .iter()
        .filter_map(|p| match p {
            PeripheralDefinition::Extruder(e) => Some(e),
            _ => None,
        })
        .enumerate()
        .map(|(index, e)| {
            let material = materials.by_name(&e.spool.material);
            let id = material.map_or(MaterialId(1), |m| m.id);
            let mut params = ExtrusionParams::new(&e.peripheral_id, index, id);
            params.nozzle_mm = e.nozzle_diameter_mm;
            params.filament_mm = e.filament_diameter_mm;
            params.bed_min_c = bed_min(material);
            params.has_heater = def.peripherals.iter().any(|p| p.peripheral_id() == e.hotend);
            params.nozzle_from_tool = tree
                .named(&e.tool_mount)
                .map(|n| tree.named_frame(n))
                .filter(|n| n.link == tool.link)
                .map_or(Isometry3::IDENTITY, |n| tool.offset.inverse().compose(&n.offset));
            let print = material.and_then(|m| m.print.clone());
            let max_c = def
                .peripherals
                .iter()
                .find_map(|p| match p {
                    PeripheralDefinition::Heater(h) if h.peripheral_id == e.hotend => Some(h.max_temp_c),
                    _ => None,
                })
                .unwrap_or(300.0);
            let temps = (
                e.min_extrusion_temp_c,
                print.as_ref().map_or(e.min_extrusion_temp_c, |p| p.recommended_temp_c.0),
                max_c,
            );
            ExtruderSetup {
                params,
                temps,
                spool_mm: e.spool.length_mm,
                spool_material: e.spool.material.clone(),
                density_g_cm3: e.spool.density_g_cm3,
            }
        })
        .collect()
}

/// The machine's fixed obstacles on the part's link, in the part frame: boxes around the vises, fixtures and
/// chucks, and whether the stock rests on a table (assumptions in `bench_processes::mill::holder`).
#[must_use]
pub fn fixtures(def: &MachineDefinition, tree: &KinematicTree) -> (Vec<FixtureBox>, bool) {
    let part = tree.named_frame(NamedFrameId::PART_FRAME);
    let mut boxes = Vec::new();
    let mut table = false;
    for holder in &def.workholding {
        if tree.link_index(holder.attached_to.as_str()) != Some(part.link) {
            continue;
        }
        match holder.kind {
            WorkholdingKind::Table | WorkholdingKind::VacuumBed | WorkholdingKind::Pallet => table = true,
            WorkholdingKind::Vise | WorkholdingKind::Fixture | WorkholdingKind::Chuck => {
                let half = match holder.footprint {
                    Shape::Box { size } => DVec3::from_array(size) * 0.5,
                    Shape::Cylinder { radius, height } => DVec3::new(radius, radius, 0.5 * height),
                    Shape::Sphere { radius } => DVec3::splat(radius),
                    _ => continue,
                };
                let to_part = part.offset.inverse();
                let (mut min, mut max) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
                for corner in 0..8 {
                    let sign = |bit: u32| if corner & bit == 0 { -1.0 } else { 1.0 };
                    let p = to_part.transform_point(half * DVec3::new(sign(1), sign(2), sign(4)));
                    min = min.min(p);
                    max = max.max(p);
                }
                boxes.push(FixtureBox { id: holder.workholding_id.clone(), min, max });
            }
            WorkholdingKind::TiltTable => {}
        }
    }
    (boxes, table)
}

/// The tool and material libraries of a session.
#[derive(Debug, Clone, PartialEq)]
pub struct Libraries {
    /// Tools by id.
    pub tools: ToolLibrary,
    /// Materials by name and id.
    pub materials: MaterialTable,
    /// The machine's plotter sheet, if it declares one.
    pub plot_sheet: Option<bench_config::definition::PlotSheet>,
}

impl Default for Libraries {
    /// The built-ins.
    fn default() -> Self {
        Self { tools: ToolLibrary::builtin(), materials: MaterialTable::builtin(), plot_sheet: None }
    }
}

/// The machine's lasers.
#[must_use]
pub fn lasers(definition: &MachineDefinition) -> Vec<LaserParams> {
    definition
        .peripherals
        .iter()
        .filter_map(|peripheral| match peripheral {
            PeripheralDefinition::Laser(laser) => Some(LaserParams {
                peripheral_id: laser.peripheral_id.clone(),
                max_power_w: laser.max_power_w,
                spot_diameter_mm: laser.spot_diameter_mm,
                wavelength_nm: laser.wavelength_nm,
                focus_distance_mm: laser.focus_distance_mm,
            }),
            _ => None,
        })
        .collect()
}

/// Whether the machine's simulated (first) laser lets cut-free pieces fall.
#[must_use]
pub fn cutouts_fall(definition: &MachineDefinition) -> bool {
    definition.peripherals.iter().find_map(|peripheral| match peripheral {
        PeripheralDefinition::Laser(laser) => Some(laser.fall_policy),
        _ => None,
    }) == Some(bench_config::definition::FallPolicy::Remove)
}

/// The dispatcher: milling, then every extruder, the plotter and the laser.
#[must_use]
pub fn dispatcher(
    mill: &MillParams,
    extruders: &[ExtruderSetup],
    lasers: &[LaserParams],
    libraries: &Libraries,
) -> Dispatcher {
    let mut d = Dispatcher::default();
    let process = MillProcess::new(libraries.tools.clone(), mill.clone());
    d.add(Box::new(process.with_materials(libraries.materials.clone())));
    for e in extruders {
        let (min, recommended, max) = e.temps;
        let spool =
            SpoolModel::new(e.spool_mm, RUNOUT_MM, e.params.filament_mm, &e.spool_material, e.density_g_cm3);
        d.add(Box::new(ExtrusionProcess::new(
            e.params.clone(),
            ThermalGate::new(min, recommended, max),
            spool,
        )));
    }
    d.add(Box::new(PlotProcess::new(libraries.tools.clone()).with_sheet(libraries.plot_sheet)));
    // A segment carries one beam power, so the first laser is the one simulated.
    if let Some(laser) = lasers.first() {
        d.add(Box::new(LaserProcess::new(laser.clone(), libraries.materials.clone())));
    }
    d
}
