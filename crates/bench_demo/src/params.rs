//! Cutting parameters of the demo files. They are plausible numbers for a hobby machine, chosen per material from
//! a small table: a demonstration, never a verified recipe.

/// Parameters of one material.
#[derive(Clone, Copy, Debug)]
pub struct Material {
    /// Spindle speed (rpm).
    pub rpm: f64,
    /// Chip load per tooth per millimetre of tool diameter (mm).
    pub chip_per_mm: f64,
    /// Depth of one pass as a multiple of the tool diameter.
    pub doc: f64,
    /// Fraction of the tool diameter between two parallel passes.
    pub stepover: f64,
}

/// Parameters for a workpiece-library material id (a middling default for unknown ones).
#[must_use]
pub fn material(id: &str) -> Material {
    let m = |rpm, chip_per_mm, doc, stepover| Material { rpm, chip_per_mm, doc, stepover };
    match id {
        "aluminum_6061" | "aluminum_7075" => m(18000.0, 0.012, 0.4, 0.4),
        "steel_mild" => m(8000.0, 0.008, 0.15, 0.25),
        "stainless_304" => m(6000.0, 0.006, 0.1, 0.2),
        "brass" | "copper" => m(12000.0, 0.01, 0.3, 0.35),
        "mdf" | "plywood" | "hardwood_oak" => m(18000.0, 0.02, 0.8, 0.5),
        "acrylic" | "abs" | "petg" | "pla" => m(16000.0, 0.018, 0.5, 0.45),
        "foam_xps" | "machining_wax" => m(16000.0, 0.03, 1.2, 0.6),
        "paper" | "cardboard" => m(12000.0, 0.02, 1.0, 0.6),
        _ => m(12000.0, 0.012, 0.4, 0.4),
    }
}

/// Feed rate (mm/min) of two-flute tools, kept within what a hobby machine can follow.
#[must_use]
pub fn feed(m: &Material, tool_diameter: f64) -> f64 {
    (m.rpm * 2.0 * m.chip_per_mm * tool_diameter).clamp(120.0, 3000.0).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feeds_are_bounded_for_every_material_and_tool() {
        for id in ["aluminum_6061", "steel_mild", "stainless_304", "mdf", "foam_xps", "paper", "zzz"] {
            for d in [1.0, 3.0, 5.0, 10.0] {
                let f = feed(&material(id), d);
                assert!((120.0..=3000.0).contains(&f), "{id} {d} {f}");
            }
        }
    }
}
