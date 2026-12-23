//! Module-support policy (spec 08 8.8, rules `CFG_M001` to `CFG_M009`): the predicate of
//! `firmware/host/v2_module_support.cpp` (`unsupported_native_modules`) over the same `ConfigReader` views, in the
//! same order. The board start (spec 13.3) calls [`check_module_policy`] and refuses to spawn while it returns
//! anything.
use super::reader::{get_bool, ConfigDocument};
use super::writer::ConfigEdit;
use serde::Serialize;

/// One family: code, section, display name.
const FAMILIES: [(&str, &str, &str); 9] = [
    ("CFG_M001", "lathe", "lathe"),
    ("CFG_M002", "els", "electronic leadscrew"),
    ("CFG_M003", "drillingcycles", "drilling cycles"),
    ("CFG_M004", "max7219", "MAX7219 display"),
    ("CFG_M005", "st7920", "ST7920 display"),
    ("CFG_M006", "tm1638", "TM1638 display"),
    ("CFG_M007", "mpg", "manual pulse generator"),
    ("CFG_M008", "dro", "digital readout"),
    ("CFG_M009", "button box", "button box"),
];

/// An enabled module the bench firmware does not contain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModuleFinding {
    /// `CFG_M001` .. `CFG_M009`.
    pub code: &'static str,
    /// `lathe`, or `family.instance` for sub-section families (`dro.x`), as the firmware names it.
    pub module: String,
    /// Section name.
    pub section: &'static str,
    /// Instance, for sub-section families.
    pub instance: Option<String>,
    /// 1-based line of the `enable` key, else of the first line of the instance or the header (default-on).
    pub line: usize,
    /// Explanation.
    pub message: String,
    /// The edit that disables the module.
    pub fix: ConfigEdit,
}

fn header_line(document: &ConfigDocument, section: &str) -> usize {
    document.sections.iter().find(|s| s.name == section).map_or(0, |s| s.line_range.start + 1)
}

/// Every unsupported module `document` enables, in the firmware's order.
#[must_use]
pub fn check_module_policy(document: &ConfigDocument) -> Vec<ModuleFinding> {
    let mut found = Vec::new();
    for (code, section, label) in FAMILIES[..6].iter().copied() {
        let Some(map) = document.section(section) else { continue };
        if section == "lathe" && get_bool(&map, "use_qe", true)
            && map.get("encoder_ppr").is_none_or(|v| v.value.parse::<f64>() == Ok(1000.0))
            && map.get("index_pin").is_none_or(|v| v.value == "PI5" || v.value == "nc")
            && map.get("index_edge").is_none_or(|v| matches!(v.value.as_str(), "rising" | "falling"))
        {
            continue;
        }
        if get_bool(&map, "enable", false) {
            found.push(ModuleFinding {
                code,
                module: section.to_owned(),
                section,
                instance: None,
                line: map.get("enable").map_or_else(|| header_line(document, section), |l| l.line),
                message: if section == "lathe" {
                    "The simulated spindle needs use_qe, 1000 pulses per revolution and optional PI5 index (rising or falling)".to_owned()
                } else { format!(
                    "[{section}] enables the {label} module, which the bench firmware does not contain"
                ) },
                fix: ConfigEdit::SetKey {
                    section: section.to_owned(),
                    key: "enable".into(),
                    value: "false".into(),
                },
            });
        }
    }
    for (code, section, label) in FAMILIES[6..].iter().copied() {
        let groups = document.sub_sections(section);
        if groups.is_empty() {
            continue;
        }
        let is_dro = section == "dro";
        if is_dro && groups.get("common").is_some_and(|common| !get_bool(common, "enable", true)) {
            continue;
        }
        for (instance, map) in &groups {
            if instance == "common" && section != "mpg" {
                continue;
            }
            if !get_bool(map, "enable", section != "mpg") {
                continue;
            }
            let line = map
                .get("enable")
                .or_else(|| map.values().min_by_key(|l| l.line))
                .map_or_else(|| header_line(document, section), |l| l.line);
            let fix_instance = if is_dro { "common" } else { instance.as_str() };
            found.push(ModuleFinding {
                code,
                module: format!("{section}.{instance}"),
                section,
                instance: Some(instance.clone()),
                line,
                message: format!(
                    "[{section}] {instance} enables the {label} module, which the bench firmware does not contain"
                ),
                fix: ConfigEdit::SetKey {
                    section: section.to_owned(),
                    key: format!("{fix_instance}.enable"),
                    value: "false".into(),
                },
            });
        }
    }
    found
}
