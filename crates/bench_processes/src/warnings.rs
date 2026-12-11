//! Process warning codes (spec 05 5.3 and the catalogue of spec 05 5.12). Codes are upper snake case with a
//! process prefix; `raised` says which ones the current processes can raise (the others are catalogued so the
//! UI can describe them, and are listed as not implemented in the milestone reports).
use bench_types::{Warning, WarningSeverity};

/// One catalogue entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessWarningCode {
    /// Code.
    pub code: &'static str,
    /// Default severity.
    pub severity: WarningSeverity,
    /// What it means.
    pub meaning: &'static str,
    /// Whether this version raises it.
    pub raised: bool,
}

/// The catalogue's own copy of a saved code.
pub(crate) fn intern(code: &str) -> Option<&'static str> {
    [MILL_CODES, FDM_CODES].concat().iter().find(|entry| entry.code == code).map(|entry| entry.code)
}

pub(crate) fn intern_all(codes: &[String]) -> Option<std::collections::BTreeSet<&'static str>> {
    codes.iter().map(|code| intern(code)).collect()
}

macro_rules! codes {
    ($table:ident, $doc:literal: $( $ident:ident = $sev:ident, $raised:literal, $meaning:literal; )*) => {
        $( #[doc = $meaning] pub const $ident: &str = stringify!($ident); )*
        #[doc = $doc]
        pub const $table: &[ProcessWarningCode] = &[
            $( ProcessWarningCode { code: stringify!($ident), severity: WarningSeverity::$sev, meaning: $meaning, raised: $raised } ),*
        ];
    };
}

codes! { MILL_CODES, "The milling catalogue.":
    MILL_NO_TOOL = Caution, true, "Spindle running with no tool loaded (or a tool missing from the library).";
    MILL_CUT_WITHOUT_SPINDLE = Problem, true, "Tool moved through material with the spindle off.";
    MILL_SPINDLE_NOT_AT_SPEED = Caution, true, "Cutting before the spindle reached 90 percent speed.";
    MILL_WRONG_SPINDLE_DIRECTION = Caution, true, "Spindle direction opposite to the tool's requirement.";
    MILL_RAPID_IN_MATERIAL = Problem, true, "Rapid move cut or collided with material.";
    MILL_SHANK_COLLISION = Problem, true, "Shank above the flutes touched material.";
    MILL_HOLDER_COLLISION = Problem, true, "Tool holder or spindle nose touched material.";
    MILL_TABLE_COLLISION = Problem, true, "Tool reached the table body or a fixture body.";
    MILL_CHIP_LOAD_HIGH = Caution, true, "Chip load above the tool's advisory range.";
    MILL_CHIP_LOAD_LOW = Info, true, "Chip load low (rubbing).";
    MILL_PLUNGE_TOO_FAST = Caution, true, "Plunge feed above the limit.";
    MILL_PLUNGE_NON_CENTER_CUTTING = Caution, true, "Axial plunge with a non-center-cutting tool.";
    MILL_DEPTH_EXCEEDS_FLUTE = Caution, true, "Depth beyond the cutting length.";
    MILL_FULL_SLOT = Info, true, "Full-width slot with a small tool.";
    MILL_MIXED_MATERIAL = Info, true, "The material at the tool tip differs from the material above it.";
    MILL_AIR_CUTTING = Info, true, "Feed moves removing nothing.";
    MILL_TOOL_WORN = Caution, true, "Tool life below 10 percent (optional model).";
    MILL_REPORTS_BATCHED = Info, true, "Optimized resolution merged runs of collinear cutting segments: their edit reports and warnings are batched per run (Full resolution never merges).";
}

codes! { FDM_CODES, "The FDM extrusion catalogue (spec 05 5.12).":
    FDM_COLD_EXTRUSION = Problem, true, "Filament feed with nozzle below the minimum extrusion temperature.";
    FDM_FILAMENT_GRIND = Caution, true, "Cold feed continued for more than 2 s.";
    FDM_OVERTEMP = Problem, true, "Nozzle above its maximum.";
    FDM_TEMP_LOW = Caution, true, "Below the recommended temperature (flow reduced).";
    FDM_TEMP_UNKNOWN = Caution, true, "Filament fed before the firmware reported any hot-end temperature; deposited as if hot.";
    FDM_FLOW_CLAMPED = Caution, true, "Required bead width outside the allowed range; volume not placed.";
    FDM_OVERLAP_HIGH = Caution, true, "Much of the commanded volume overlapped existing material.";
    FDM_FILAMENT_LOW = Caution, true, "Spool below 10 percent.";
    FDM_FILAMENT_RUNOUT = Problem, true, "Spool empty or runout point reached.";
    FDM_UNSUPPORTED_BEAD = Caution, true, "Bead printed over air.";
    FDM_FIRST_LAYER_FLOATING = Problem, true, "First layer printed above the plate.";
    FDM_NOZZLE_DRAGGING = Caution, true, "Nozzle pushed into printed material.";
    FDM_TRAVEL_THROUGH_PART = Caution, true, "Travel move through printed material.";
    FDM_BED_TEMP_LOW = Caution, true, "Bed below the adhesion temperature for the material.";
}

codes! { LASER_CODES, "The laser catalogue (spec 05 5.6.3).":
    LASER_NO_MATERIAL = Info, true, "Beam on with no surface below.";
    LASER_OUT_OF_FOCUS = Caution, true, "Spot at the surface more than 50 percent wider than at focus.";
    LASER_OVERPOWER_STATIONARY = Caution, true, "Beam above half power held on one spot for more than 1 s.";
    LASER_ON_DURING_RAPID = Caution, true, "Beam on during a rapid move.";
}

codes! { PLOT_CODES, "The plotter catalogue (spec 05 5.7).":
    PLOT_PEN_DOWN_RAPID = Caution, true, "Travel-speed move made with the pen down.";
    PLOT_OFF_SHEET = Caution, true, "Pen down outside the sheet.";
    PLOT_PAPER_TEAR = Caution, true, "Pen drawn faster than the paper bears.";
    PLOT_PEN_DRY = Caution, true, "The pen has used its ink; it no longer draws.";
}

/// The catalogue entry of `code`.
#[must_use]
pub fn lookup(code: &str) -> Option<&'static ProcessWarningCode> {
    MILL_CODES.iter().chain(FDM_CODES).chain(LASER_CODES).chain(PLOT_CODES).find(|c| c.code == code)
}

/// A warning of `code` with its catalogue severity, about `subject`.
#[must_use]
pub fn warning(code: &'static str, subject: &str, message: String) -> Warning {
    let severity = lookup(code).map_or(WarningSeverity::Caution, |c| c.severity);
    Warning { code: code.to_owned(), severity, subject: Some(subject.to_owned()), message }
}
