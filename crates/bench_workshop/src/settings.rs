//! Workshop-wide settings.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Workshop-wide settings (plan 20 section 20.3). Kept in the workshop file so one backup holds everything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[allow(clippy::struct_excessive_bools)] // Independent facts of the wire format.
pub struct WorkshopSettings {
    /// Glue anything put down on a work area.
    pub autoglue: bool,
    /// Deliver orders straight onto the bench, unpacked.
    pub quick_add: bool,
    /// Open parcels with one click.
    pub skip_unboxing: bool,
    /// Skip animations.
    pub reduced_motion: bool,
    /// Play sounds.
    pub sound: bool,
    /// Ask before permanent deletion.
    pub confirm_delete: bool,
    /// Thick, bright outlines around the hovered and selected item.
    #[serde(default)]
    pub high_contrast: bool,
    /// Size of panels and text, in percent.
    #[serde(default = "full_scale")]
    pub interface_scale_percent: u16,
    /// The first-steps checklist items already done.
    #[serde(default)]
    pub steps_done: Vec<String>,
    /// The checklist was dismissed.
    #[serde(default)]
    pub steps_hidden: bool,
}

fn full_scale() -> u16 {
    100
}

impl Default for WorkshopSettings {
    fn default() -> Self {
        Self {
            autoglue: true,
            quick_add: false,
            skip_unboxing: false,
            reduced_motion: false,
            sound: true,
            confirm_delete: true,
            high_contrast: false,
            interface_scale_percent: full_scale(),
            steps_done: Vec::new(),
            steps_hidden: false,
        }
    }
}
