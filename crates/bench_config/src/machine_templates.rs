//! Machine templates shipped with the product (spec 03 3.15, spec 08 8.13). Each is embedded from
//! `crates/bench_config/templates/<template_id>/`: `machine.toml` and the board's `config.ini` and
//! `simulation.ini` pair, produced by the generator (plan step 3.2b) and pinned by a golden test.
use crate::definition::MachineDefinition;
use crate::toml_io::{parse_definition, DefinitionIoError};

/// One embedded template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineTemplate {
    /// Template id, equal to the definition's `machine_id`.
    pub template_id: &'static str,
    /// `machine.toml` text.
    pub machine_toml: &'static str,
    /// `config.ini` of the template's single board.
    pub config_ini: &'static str,
    /// `simulation.ini` of the template's single board (`None`: no heaters, so no file).
    pub simulation_ini: Option<&'static str>,
}

impl MachineTemplate {
    /// Parses the embedded definition.
    ///
    /// # Errors
    /// Only if the embedded file is broken, which the template tests rule out.
    pub fn definition(&self) -> Result<MachineDefinition, DefinitionIoError> {
        parse_definition(self.machine_toml)
    }
}

/// Every embedded template.
pub const MACHINE_TEMPLATES: &[MachineTemplate] = &[
    MachineTemplate {
        template_id: "mill_3axis_300",
        machine_toml: include_str!("../templates/mill_3axis_300/machine.toml"),
        config_ini: include_str!("../templates/mill_3axis_300/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "corexy_printer_250",
        machine_toml: include_str!("../templates/corexy_printer_250/machine.toml"),
        config_ini: include_str!("../templates/corexy_printer_250/config.ini"),
        simulation_ini: Some(include_str!("../templates/corexy_printer_250/simulation.ini")),
    },
    MachineTemplate {
        template_id: "delta_printer_r120",
        machine_toml: include_str!("../templates/delta_printer_r120/machine.toml"),
        config_ini: include_str!("../templates/delta_printer_r120/config.ini"),
        simulation_ini: Some(include_str!("../templates/delta_printer_r120/simulation.ini")),
    },
    MachineTemplate {
        template_id: "router_1300",
        machine_toml: include_str!("../templates/router_1300/machine.toml"),
        config_ini: include_str!("../templates/router_1300/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "delta_spindle",
        machine_toml: include_str!("../templates/delta_spindle/machine.toml"),
        config_ini: include_str!("../templates/delta_spindle/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "plotter_a3",
        machine_toml: include_str!("../templates/plotter_a3/machine.toml"),
        config_ini: include_str!("../templates/plotter_a3/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "plotter_corexy_400",
        machine_toml: include_str!("../templates/plotter_corexy_400/machine.toml"),
        config_ini: include_str!("../templates/plotter_corexy_400/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "laser_corexy_400",
        machine_toml: include_str!("../templates/laser_corexy_400/machine.toml"),
        config_ini: include_str!("../templates/laser_corexy_400/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "mill_5axis_trunnion",
        machine_toml: include_str!("../templates/mill_5axis_trunnion/machine.toml"),
        config_ini: include_str!("../templates/mill_5axis_trunnion/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "mill_5axis_head",
        machine_toml: include_str!("../templates/mill_5axis_head/machine.toml"),
        config_ini: include_str!("../templates/mill_5axis_head/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "hybrid_mill_extruder",
        machine_toml: include_str!("../templates/hybrid_mill_extruder/machine.toml"),
        config_ini: include_str!("../templates/hybrid_mill_extruder/config.ini"),
        simulation_ini: Some(include_str!("../templates/hybrid_mill_extruder/simulation.ini")),
    },
    MachineTemplate {
        template_id: "pick_place_scara",
        machine_toml: include_str!("../templates/pick_place_scara/machine.toml"),
        config_ini: include_str!("../templates/pick_place_scara/config.ini"),
        simulation_ini: None,
    },
];

/// Looks up a template by id.
#[must_use]
pub fn machine_template(template_id: &str) -> Option<&'static MachineTemplate> {
    MACHINE_TEMPLATES.iter().find(|t| t.template_id == template_id)
}
