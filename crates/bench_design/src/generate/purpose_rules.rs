//! Advice that follows from what the machine is for and which parts were chosen, whatever its architecture.
//! These are warnings to review, never claims that a machine is safe.
use super::{advice, DesignFinding, ResolvedTool};
use crate::CatalogueMapping;
use bench_config::definition::design::{FrameClass, MachineDesign};
use serde_json::json;

/// Work material answers offered by the Purpose step.
const METALS: [&str; 2] = ["aluminium", "steel"];

/// A part (tool or accessory) and the accessories it does not work without.
/// A water-cooled spindle is left to the wizard's suggested items: the starter router has one.
const SUPPORT: [(&str, &[&str]); 2] = [
    ("laser_co2", &["exhaust_fan", "power_supplies", "chiller"]),
    ("vacuum_table", &["vacuum_pump"]),
];

/// Adds the findings of every purpose and part-combination rule.
pub(super) fn evaluate(design: &MachineDesign, tools: &[ResolvedTool<'_>], findings: &mut Vec<DesignFinding>) {
    let has = |mapping: CatalogueMapping| tools.iter().any(|tool| tool.entry.maps_to == mapping);
    let placed = |id: &str| design.accessories.iter().any(|row| row.catalogue_id == id);
    let mut warn = |code: &'static str, step: &'static str, subject: &str, message: String, inputs: serde_json::Value| {
        findings.push(advice::warning(design, (code, step), subject, message, &inputs, Vec::new(), None));
    };
    let purpose = &design.purpose;
    if has(CatalogueMapping::Laser) && purpose.enclosed != Some(true) && !placed("enclosure") {
        warn(
            "WIZ_ENCLOSURE_ADVISED",
            "purpose",
            "enclosure",
            "A laser is chosen without an enclosure. Plan an enclosure and smoke exhaust.".into(),
            json!([purpose.enclosed]),
        );
    }
    let is_diode = tools.iter().any(|tool| tool.entry.id == "laser_diode");
    if is_diode && purpose.materials.iter().any(|material| material == "clear_acrylic") {
        warn(
            "WIZ_MATERIAL_TOOL",
            "tools",
            "clear_acrylic",
            "A diode laser's light passes through clear acrylic instead of cutting it.".into(),
            json!(["laser_diode", "clear_acrylic"]),
        );
    }
    let cuts_metal = purpose.materials.iter().any(|material| METALS.contains(&material.as_str()));
    if cuts_metal && has(CatalogueMapping::Spindle) && design.frame_class == Some(FrameClass::Light) {
        warn(
            "WIZ_METAL_LIGHT_FRAME",
            "architecture",
            "frame",
            "Milling metal on the light frame is likely to chatter. Consider a heavier frame.".into(),
            json!([purpose.materials, "light"]),
        );
    }
    if has(CatalogueMapping::Laser) && has(CatalogueMapping::Extruder) {
        warn(
            "WIZ_TOOL_CONFLICT",
            "tools",
            "laser",
            "An open laser beside a printing head can ignite filament and fumes coat the optics.".into(),
            json!(["laser", "extruder"]),
        );
    }
    for (part, needs) in SUPPORT {
        let chosen = tools.iter().any(|tool| tool.entry.id.starts_with(part)) || placed(part);
        for need in needs.iter().filter(|need| chosen && !placed(need)) {
            warn(
                "WIZ_SUPPORT_MISSING",
                "accessories",
                need,
                format!("The chosen {} usually needs the accessory {}.", part.replace('_', " "), need.replace('_', " ")),
                json!([part, need]),
            );
        }
    }
}
