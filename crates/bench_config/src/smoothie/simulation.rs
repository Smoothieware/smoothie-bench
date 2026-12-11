//! `simulation.ini` reader (spec 08 8.6): the strict INI of the copied thermal adapter (`model_ini.cpp`).
//! Everything after `#` or `;` is a comment, lines are trimmed, `[name]` opens a section, `key = value` is an
//! entry. The checker uses the sections (`CFG_E018`) and the `[thermal]` bindings (`CFG_E013`, `CFG_E014`,
//! `CFG_E017`, `CFG_E019`, `CFG_W040`).
use super::reader::{sha256, Located};
use serde::Serialize;
use std::collections::BTreeMap;

/// Size limit of the firmware's `simulation.ini` reader, bytes.
pub const MAX_SIMULATION_BYTES: usize = 64 * 1024;

/// One `[thermal]` binding: the keys after `<config_name>.`.
pub type ThermalBinding = BTreeMap<String, Located>;

/// A parsed `simulation.ini`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SimulationDocument {
    /// sha256 of the bytes.
    #[serde(skip)]
    pub source_hash: [u8; 32],
    /// The text (lossy for invalid UTF-8).
    pub text: String,
    /// Section names with their 1-based header lines, in file order.
    pub sections: Vec<(String, usize)>,
    /// `[thermal]` bindings by heater `config_name`.
    pub thermal: BTreeMap<String, ThermalBinding>,
    /// Lines the firmware would reject (1-based line, reason).
    pub problems: Vec<(usize, String)>,
}

impl SimulationDocument {
    /// Parses `bytes`; never fails (problems are listed).
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes).into_owned();
        let mut sections: Vec<(String, usize)> = Vec::new();
        let mut thermal: BTreeMap<String, ThermalBinding> = BTreeMap::new();
        let mut problems = Vec::new();
        if bytes.len() > MAX_SIMULATION_BYTES {
            problems.push((0, format!("the file is larger than {MAX_SIMULATION_BYTES} bytes")));
        }
        if std::str::from_utf8(bytes).is_err() {
            problems.push((0, "the file is not valid UTF-8".to_owned()));
        }
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let body = raw.split(['#', ';']).next().unwrap_or_default().trim();
            if body.is_empty() {
                continue;
            }
            if let Some(name) = body.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                sections.push((name.trim().to_owned(), line));
                continue;
            }
            let Some((key, value)) = body.split_once('=') else {
                problems.push((line, format!("`{body}` is neither a section nor `key = value`")));
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match sections.last() {
                None => problems.push((line, format!("`{key}` is outside any section"))),
                Some((section, _)) if section == "thermal" => match key.split_once('.') {
                    Some((instance, field)) if !instance.is_empty() && !field.is_empty() => {
                        thermal
                            .entry(instance.to_owned())
                            .or_default()
                            .insert(field.to_owned(), Located { value: value.to_owned(), line });
                    }
                    _ => problems.push((line, format!("[thermal] key `{key}` is not `<heater>.<field>`"))),
                },
                Some(_) => {}
            }
        }
        Self { source_hash: sha256(bytes), text, sections, thermal, problems }
    }

    /// Whether a `[thermal]` section exists.
    #[must_use]
    pub fn has_thermal(&self) -> bool {
        self.sections.iter().any(|(name, _)| name == "thermal")
    }

    /// Sections other than `[thermal]` (`CFG_E018`).
    pub fn foreign_sections(&self) -> impl Iterator<Item = &(String, usize)> {
        self.sections.iter().filter(|(name, _)| name != "thermal")
    }
}
