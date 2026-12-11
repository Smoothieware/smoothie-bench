//! Empty card to bootable card: writes `config.ini` when missing; never overwrites. No `simulation.ini` is written: the firmware treats a missing file as
//! "no synthetic heaters" and rejects an empty `[thermal]` section or a comment-only file.
use crate::ini_io::write_ini_atomic;
use std::fmt::Write;
use std::path::Path;

/// Machine families with a bundled template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// Smallest valid configuration.
    Minimal,
    /// Cartesian 3D printer.
    Printer3d,
    /// Cartesian 3-axis mill.
    Cnc,
    /// Delta printer.
    Delta,
}

impl Template {
    /// Template text from SmoothieV2 `ConfigSamples`.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Minimal => include_str!("templates/minimal.ini"),
            Self::Printer3d => include_str!("templates/config-3d.ini"),
            Self::Cnc => include_str!("templates/config-cnc.ini"),
            Self::Delta => include_str!("templates/config-delta.ini"),
        }
    }
}

/// Writes the missing files of `sd_root`; returns the names it created.
///
/// # Errors
/// Returns a message when a write fails.
pub fn first_boot(sd_root: &Path, template: Template) -> Result<Vec<&'static str>, String> {
    let mut created = Vec::new();
    let config = sd_root.join("config.ini");
    if !config.exists() {
        let text = with_simulation_pins(
            &template.text().replace("[network]\nenable = false", "[network]\nenable = true"),
        );
        write_ini_atomic(&config, &text)?;
        created.push("config.ini");
    }
    Ok(created)
}

/// Step and direction pins given to the simulated board (a real board takes them from its hardware).
const ACTUATOR_PINS: [(&str, &str, &str); 6] = [
    ("alpha", "PA0", "PA1"),
    ("beta", "PB0", "PB1"),
    ("gamma", "PC0", "PC1"),
    ("delta", "PA2", "PA3"),
    ("epsilon", "PB2", "PB3"),
    ("zeta", "PC2", "PC3"),
];

/// Adds `driver = external`, `step_pin` and `dir_pin` for every actuator that has an active `steps_per_mm`
/// line and no `step_pin` yet, so the firmware's bench stream can declare its axes and emit STEP records.
fn with_simulation_pins(text: &str) -> String {
    let mut block = String::new();
    for (name, step, dir) in ACTUATOR_PINS {
        let has_steps =
            text.lines().any(|line| line.trim_start().starts_with(&format!("{name}.steps_per_mm")));
        let has_pin = text.lines().any(|line| line.trim_start().starts_with(&format!("{name}.step_pin")));
        if has_steps && !has_pin {
            let _ =
                write!(block, "{name}.driver = external\n{name}.step_pin = {step}\n{name}.dir_pin = {dir}\n");
        }
    }
    text.replacen("[actuator]\n", &format!("[actuator]\n{block}"), 1)
}
