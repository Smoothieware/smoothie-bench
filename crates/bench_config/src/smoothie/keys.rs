//! The sections and keys the bench reads (spec 08 8.5.1) with their value types, and the parse-level checks
//! built on them: `CFG_P002` (case-only match), `CFG_P004` (wrong type), `CFG_P005` (pin syntax) and `CFG_P006`
//! (unknown section).
use super::reader::{ConfigDiagnostic, ConfigDocument, SectionMap, CFG_P002, CFG_P004, CFG_P005, CFG_P006};
use crate::pin_syntax::SmoothiePin;

/// Value type of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyType {
    /// `strtof` number.
    Number,
    /// `strtol` integer.
    Int,
    /// `true`/`t`/`1` or `false`/`f`/`0`.
    Bool,
    /// SmoothieV2 pin name.
    Pin,
    /// Free text.
    Text,
}

use KeyType::{Bool, Int, Number, Pin, Text};

/// A section the bench reads.
#[derive(Debug, Clone, Copy)]
pub struct SectionSpec {
    /// Header name.
    pub name: &'static str,
    /// Read with sub-sections (`inst.key`).
    pub instanced: bool,
    /// Keys of the section (plain) or of each instance.
    pub keys: &'static [(&'static str, KeyType)],
    /// Keys of the `common` instance (instanced sections only).
    pub common_keys: &'static [(&'static str, KeyType)],
}

const fn plain(name: &'static str, keys: &'static [(&'static str, KeyType)]) -> SectionSpec {
    SectionSpec { name, instanced: false, keys, common_keys: &[] }
}

const fn instanced(
    name: &'static str,
    keys: &'static [(&'static str, KeyType)],
    common_keys: &'static [(&'static str, KeyType)],
) -> SectionSpec {
    SectionSpec { name, instanced: true, keys, common_keys }
}

/// Sections the typed layer reads (spec 08 8.5.1).
pub const KNOWN_SECTIONS: &[SectionSpec] = &[
    plain("lathe", &[("enable", Bool), ("use_qe", Bool), ("qe_pullup", Bool), ("encoder_ppr", Number),
        ("index_pin", Pin), ("index_edge", Text), ("index_debounce_us", Int), ("index_minimum_us", Int)]),
    plain(
        "kill button",
        &[("enable", Bool), ("pin", Pin), ("toggle_enable", Bool), ("unkill_enable", Bool)],
    ),
    plain("general", &[("grbl_mode", Bool), ("config-override", Bool)]),
    plain(
        "motion control",
        &[
            ("arm_solution", Text),
            ("default_feed_rate", Number),
            ("default_seek_rate", Number),
            ("default_acceleration", Number),
            ("x_axis_max_speed", Number),
            ("y_axis_max_speed", Number),
            ("z_axis_max_speed", Number),
            ("must_be_homed", Bool),
            ("delta_segments_per_second", Number),
        ],
    ),
    instanced(
        "actuator",
        &[
            ("steps_per_mm", Number),
            ("max_rate", Number),
            ("acceleration", Number),
            ("microsteps", Int),
            ("reversed", Bool),
            ("step_pin", Pin),
            ("dir_pin", Pin),
            ("en_pin", Pin),
            ("slaved_to", Text),
            ("backlash_mm", Number),
            ("driver", Text),
        ],
        &[("check_driver_errors", Bool), ("halt_on_driver_alarm", Bool), ("motors_enable_pin", Pin)],
    ),
    plain(
        "linear delta",
        &[
            ("arm_length", Number),
            ("arm_radius", Number),
            ("delta_tower1_offset", Number),
            ("delta_tower2_offset", Number),
            ("delta_tower3_offset", Number),
            ("delta_tower1_angle", Number),
            ("delta_tower2_angle", Number),
            ("delta_tower3_angle", Number),
            ("halt_on_error", Bool),
        ],
    ),
    plain(
        "rotary delta",
        &[
            ("delta_e", Number),
            ("delta_f", Number),
            ("delta_re", Number),
            ("delta_rf", Number),
            ("delta_z_offset", Number),
            ("delta_ee_offs", Number),
            ("delta_tool_offset", Number),
            ("delta_mirror_xy", Bool),
            ("min_angle", Number),
            ("max_angle", Number),
            ("halt_on_error", Bool),
        ],
    ),
    plain(
        "morgan scara",
        &[
            ("arm1_length", Number),
            ("arm2_length", Number),
            ("morgan_offset_x", Number),
            ("morgan_offset_y", Number),
            ("morgan_scaling_x", Number),
            ("morgan_scaling_y", Number),
            ("morgan_undefined_min", Number),
            ("morgan_undefined_max", Number),
        ],
    ),
    plain("corexz", &[("x_reduction", Number), ("z_reduction", Number)]),
    instanced(
        "endstops",
        &[
            ("enable", Bool),
            ("pin", Pin),
            ("axis", Text),
            ("homing_direction", Text),
            ("homing_position", Number),
            ("max_travel", Number),
            ("fast_rate", Number),
            ("slow_rate", Number),
            ("retract", Number),
            ("limit_enable", Bool),
        ],
        &[
            ("debounce_ms", Int),
            ("corexy_homing", Bool),
            ("delta_homing", Bool),
            ("rdelta_homing", Bool),
            ("scara_homing", Bool),
            ("home_z_first", Bool),
            ("homing_order", Text),
            ("move_to_origin_after_home", Bool),
            ("alpha_trim_mm", Number),
            ("beta_trim_mm", Number),
            ("gamma_trim_mm", Number),
        ],
    ),
    plain(
        "zprobe",
        &[
            ("enable", Bool),
            ("probe_pin", Pin),
            ("debounce_ms", Int),
            ("slow_feedrate", Number),
            ("fast_feedrate", Number),
            ("return_feedrate", Number),
            ("probe_height", Number),
            ("max_travel", Number),
            ("reverse_z", Bool),
            ("dwell_before_probing", Number),
            ("leveling", Text),
            ("calibration", Text),
            ("gamma_max", Number),
        ],
    ),
    plain(
        "laser",
        &[
            ("enable", Bool),
            ("pwm_pin", Pin),
            ("inverted_pwm", Bool),
            ("ttl_pin", Pin),
            ("maximum_power", Number),
            ("minimum_power", Number),
            ("maximum_s_value", Number),
            ("default_power", Number),
            ("proportional_power", Bool),
            ("proportional_power_frequency", Number),
        ],
    ),
    instanced(
        "extruder",
        &[
            ("enable", Bool),
            ("tool_id", Int),
            ("filament_diameter", Number),
            ("x_offset", Number),
            ("y_offset", Number),
            ("z_offset", Number),
            ("retract_length", Number),
            ("retract_feedrate", Number),
            ("retract_recover_length", Number),
            ("retract_recover_feedrate", Number),
            ("retract_zlift_length", Number),
            ("retract_zlift_feedrate", Number),
        ],
        &[],
    ),
    instanced(
        "temperature control",
        &[
            ("enable", Bool),
            ("sensor", Text),
            ("thermistor", Text),
            ("thermistor_pin", Pin),
            ("heater_pin", Pin),
            ("designator", Text),
            ("tool_id", Int),
            ("max_temp", Number),
            ("min_temp", Number),
            ("set_m_code", Int),
            ("set_and_wait_m_code", Int),
            ("get_m_code", Int),
            ("bang_bang", Bool),
            ("hysteresis", Number),
            ("max_pwm", Number),
            ("p_factor", Number),
            ("i_factor", Number),
            ("d_factor", Number),
            ("beta", Number),
            ("r0", Number),
            ("t0", Number),
            ("r1", Number),
            ("r2", Number),
            ("readings_per_second", Number),
            ("runaway_range", Number),
            ("runaway_heating_timeout", Number),
            ("runaway_cooling_timeout", Number),
            ("runaway_error_range", Number),
        ],
        &[],
    ),
    instanced(
        "switch",
        &[
            ("enable", Bool),
            ("input_on_command", Text),
            ("input_off_command", Text),
            ("subcode", Int),
            ("output_pin", Pin),
            ("output_type", Text),
            ("input_pin", Pin),
            ("input_pin_behavior", Text),
            ("output_on_command", Text),
            ("output_off_command", Text),
            ("startup_state", Bool),
            ("startup_value", Number),
            ("default_on_value", Number),
            ("max_pwm", Number),
            ("failsafe_set_to", Number),
            ("halt_set_to", Number),
            ("ignore_on_halt", Bool),
        ],
        &[],
    ),
    plain("pwm1", &[("frequency", Number)]),
    plain("pwm2", &[("frequency", Number)]),
    plain(
        "network",
        &[
            ("enable", Bool),
            ("webserver_enable", Bool),
            ("shell_enable", Bool),
            ("ftp_enable", Bool),
            ("ip_address", Text),
            ("hostname", Text),
        ],
    ),
];

/// Legacy host-only thermal section (`CFG_E017` when combined with `simulation.ini [thermal]`).
pub const SIMULATED_THERMAL: &str = "simulated thermal";

/// Sections the bench knows and never validates (spec 08 8.5.1); listed in `ignored_sections`.
pub const IGNORED_SECTIONS: &[&str] = &[
    "system",
    "consoles",
    "uart console",
    "planner",
    "tmc2590",
    "tmc2660",
    "current control",
    "temperature switch",
    "voltage monitor",
    "three point leveling strategy",
    "cartesian grid leveling strategy",
    "delta grid leveling strategy",
    "delta calibration strategy",
];

/// The eight module families the bench firmware leaves out (spec 08 8.8).
pub const UNSUPPORTED_SECTIONS: &[&str] =
    &["els", "drillingcycles", "max7219", "st7920", "tm1638", "mpg", "dro", "button box"];

/// The spec of a known section.
#[must_use]
pub fn section_spec(name: &str) -> Option<&'static SectionSpec> {
    KNOWN_SECTIONS.iter().find(|spec| spec.name == name)
}

/// Whether `name` is a section the bench recognises (read, ignored, unsupported or legacy thermal).
#[must_use]
pub fn is_recognised(name: &str) -> bool {
    section_spec(name).is_some()
        || name == SIMULATED_THERMAL
        || IGNORED_SECTIONS.contains(&name)
        || UNSUPPORTED_SECTIONS.contains(&name)
}

fn all_section_names() -> impl Iterator<Item = &'static str> {
    KNOWN_SECTIONS
        .iter()
        .map(|spec| spec.name)
        .chain(IGNORED_SECTIONS.iter().copied())
        .chain(UNSUPPORTED_SECTIONS.iter().copied())
        .chain(std::iter::once(SIMULATED_THERMAL))
}

/// Whether `value` is a `strtof` number the firmware reads in full.
#[must_use]
pub fn is_number(value: &str) -> bool {
    value.parse::<f64>().is_ok()
}

/// Whether `value` is a whole `strtol(.., 0)` integer (decimal, `0x` hex).
#[must_use]
pub fn is_int(value: &str) -> bool {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        Some(hex) => !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()),
        None => !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()),
    }
}

/// The type problem of `value`, if any: `(code, message)`.
#[must_use]
pub fn type_problem(kind: KeyType, value: &str) -> Option<(&'static str, String)> {
    match kind {
        Number if !is_number(value) => {
            Some((CFG_P004, format!("`{value}` is not a number (the firmware reads it as 0)")))
        }
        Int if !is_int(value) => {
            Some((CFG_P004, format!("`{value}` is not a whole number (the firmware reads it as 0)")))
        }
        Bool if !matches!(value, "true" | "false" | "t" | "f" | "1" | "0") => {
            Some((CFG_P004, format!("`{value}` is not a boolean (only true, t and 1 are true)")))
        }
        Pin => SmoothiePin::parse(value).err().map(|reason| (CFG_P005, reason)),
        _ => None,
    }
}

fn check_keys(
    section: &str,
    map: &SectionMap,
    keys: &[(&'static str, KeyType)],
    prefix: &str,
    out: &mut Vec<ConfigDiagnostic>,
) {
    for (key, located) in map {
        if let Some((_, kind)) = keys.iter().find(|(known, _)| known == key) {
            if let Some((code, message)) = type_problem(*kind, &located.value) {
                out.push(ConfigDiagnostic::new(
                    located.line,
                    code,
                    format!("[{section}] {prefix}{key}: {message}"),
                ));
            }
        } else if let Some((known, _)) = keys.iter().find(|(known, _)| known.eq_ignore_ascii_case(key)) {
            out.push(ConfigDiagnostic::new(
                located.line,
                CFG_P002,
                format!("[{section}] {prefix}{key}: the firmware reads `{known}` (names are case sensitive)"),
            ));
        }
    }
}

/// Key-table diagnostics for `document`.
pub(crate) fn check_document(document: &ConfigDocument) -> Vec<ConfigDiagnostic> {
    let mut out = Vec::new();
    for name in document.section_names() {
        let header = document.sections.iter().find(|s| s.name == name).map_or(0, |s| s.line_range.start + 1);
        if !is_recognised(name) {
            match all_section_names().find(|known| known.eq_ignore_ascii_case(name)) {
                Some(known) => out.push(ConfigDiagnostic::new(
                    header,
                    CFG_P002,
                    format!("[{name}]: the firmware reads [{known}] (names are case sensitive)"),
                )),
                None => out.push(ConfigDiagnostic::new(
                    header,
                    CFG_P006,
                    format!("[{name}] is unknown to the bench"),
                )),
            }
            continue;
        }
        let Some(spec) = section_spec(name) else { continue };
        if spec.instanced {
            for (instance, map) in document.sub_sections(name) {
                let keys = if instance == "common" && !spec.common_keys.is_empty() {
                    spec.common_keys
                } else {
                    spec.keys
                };
                check_keys(name, &map, keys, &format!("{instance}."), &mut out);
            }
        } else if let Some(map) = document.section(name) {
            check_keys(name, &map, spec.keys, "", &mut out);
        }
    }
    out
}
