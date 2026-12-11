//! `simulation.ini` holds only a `[thermal]` section (mechanical model removed, spec 13.6).

/// Checks `text`; the returned error names the first unsupported section.
///
/// # Errors
/// Returns the rejection message for `[axis]`, `[switch]`, `[probe]` or any other section.
pub fn validate_simulation_ini(text: &str) -> Result<(), String> {
    for line in text.lines() {
        let body = line.split('#').next().unwrap_or("").trim();
        if body.starts_with('[') && body.ends_with(']') {
            let name = body[1..body.len() - 1].trim().to_ascii_lowercase();
            if name != "thermal" {
                return Err(format!("mechanical model sections are not supported (spec 13.6): [{name}]"));
            }
        }
    }
    Ok(())
}
