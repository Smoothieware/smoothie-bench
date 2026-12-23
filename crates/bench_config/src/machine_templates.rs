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
        template_id: "lathe_desktop",
        machine_toml: include_str!("../templates/lathe_desktop/machine.toml"),
        config_ini: include_str!("../templates/lathe_desktop/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "lathe_bench",
        machine_toml: include_str!("../templates/lathe_bench/machine.toml"),
        config_ini: include_str!("../templates/lathe_bench/config.ini"),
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
    MachineTemplate {
        template_id: "bedslinger_220",
        machine_toml: include_str!("../templates/bedslinger_220/machine.toml"),
        config_ini: include_str!("../templates/bedslinger_220/config.ini"),
        simulation_ini: Some(include_str!("../templates/bedslinger_220/simulation.ini")),
    },
    MachineTemplate {
        template_id: "laser_co2_600",
        machine_toml: include_str!("../templates/laser_co2_600/machine.toml"),
        config_ini: include_str!("../templates/laser_co2_600/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "mill_atc_300",
        machine_toml: include_str!("../templates/mill_atc_300/machine.toml"),
        config_ini: include_str!("../templates/mill_atc_300/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "pick_place_gantry",
        machine_toml: include_str!("../templates/pick_place_gantry/machine.toml"),
        config_ini: include_str!("../templates/pick_place_gantry/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "prusa_mk4s",
        machine_toml: include_str!("../templates/prusa_mk4s/machine.toml"),
        config_ini: include_str!("../templates/prusa_mk4s/config.ini"),
        simulation_ini: Some(include_str!("../templates/prusa_mk4s/simulation.ini")),
    },
    MachineTemplate {
        template_id: "prusa_core_one",
        machine_toml: include_str!("../templates/prusa_core_one/machine.toml"),
        config_ini: include_str!("../templates/prusa_core_one/config.ini"),
        simulation_ini: Some(include_str!("../templates/prusa_core_one/simulation.ini")),
    },
    MachineTemplate {
        template_id: "ultimaker_s5",
        machine_toml: include_str!("../templates/ultimaker_s5/machine.toml"),
        config_ini: include_str!("../templates/ultimaker_s5/config.ini"),
        simulation_ini: Some(include_str!("../templates/ultimaker_s5/simulation.ini")),
    },
    MachineTemplate {
        template_id: "glowforge_pro",
        machine_toml: include_str!("../templates/glowforge_pro/machine.toml"),
        config_ini: include_str!("../templates/glowforge_pro/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "epilog_zing_24",
        machine_toml: include_str!("../templates/epilog_zing_24/machine.toml"),
        config_ini: include_str!("../templates/epilog_zing_24/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "universal_vls660",
        machine_toml: include_str!("../templates/universal_vls660/machine.toml"),
        config_ini: include_str!("../templates/universal_vls660/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "trotec_speedy_400",
        machine_toml: include_str!("../templates/trotec_speedy_400/machine.toml"),
        config_ini: include_str!("../templates/trotec_speedy_400/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "haas_vf2",
        machine_toml: include_str!("../templates/haas_vf2/machine.toml"),
        config_ini: include_str!("../templates/haas_vf2/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "haas_mini_mill",
        machine_toml: include_str!("../templates/haas_mini_mill/machine.toml"),
        config_ini: include_str!("../templates/haas_mini_mill/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "tormach_pcnc_1100",
        machine_toml: include_str!("../templates/tormach_pcnc_1100/machine.toml"),
        config_ini: include_str!("../templates/tormach_pcnc_1100/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "shapeoko_5_pro",
        machine_toml: include_str!("../templates/shapeoko_5_pro/machine.toml"),
        config_ini: include_str!("../templates/shapeoko_5_pro/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "onefinity_journeyman",
        machine_toml: include_str!("../templates/onefinity_journeyman/machine.toml"),
        config_ini: include_str!("../templates/onefinity_journeyman/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "shopbot_prsalpha",
        machine_toml: include_str!("../templates/shopbot_prsalpha/machine.toml"),
        config_ini: include_str!("../templates/shopbot_prsalpha/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "signstech_1060",
        machine_toml: include_str!("../templates/signstech_1060/machine.toml"),
        config_ini: include_str!("../templates/signstech_1060/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "makera_carvera",
        machine_toml: include_str!("../templates/makera_carvera/machine.toml"),
        config_ini: include_str!("../templates/makera_carvera/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "makera_carvera_air",
        machine_toml: include_str!("../templates/makera_carvera_air/machine.toml"),
        config_ini: include_str!("../templates/makera_carvera_air/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "makera_z1",
        machine_toml: include_str!("../templates/makera_z1/machine.toml"),
        config_ini: include_str!("../templates/makera_z1/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "makera_z1_pro",
        machine_toml: include_str!("../templates/makera_z1_pro/machine.toml"),
        config_ini: include_str!("../templates/makera_z1_pro/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "makera_a1s",
        machine_toml: include_str!("../templates/makera_a1s/machine.toml"),
        config_ini: include_str!("../templates/makera_a1s/config.ini"),
        simulation_ini: None,
    },
    MachineTemplate {
        template_id: "makera_a1s_atc",
        machine_toml: include_str!("../templates/makera_a1s_atc/machine.toml"),
        config_ini: include_str!("../templates/makera_a1s_atc/config.ini"),
        simulation_ini: None,
    },
];

/// Looks up a template by id.
#[must_use]
pub fn machine_template(template_id: &str) -> Option<&'static MachineTemplate> {
    MACHINE_TEMPLATES.iter().find(|t| t.template_id == template_id)
}
