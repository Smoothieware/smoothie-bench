//! User machine templates (spec 06 section 6.12): `<data_dir>/templates/<template_id>.toml` is a definition,
//! `<template_id>.tags.json` its tags. Built-in ids are reserved.
use crate::definition_library::{is_valid_id, LibraryError};
use bench_config::{machine_template, parse_definition, save_definition, MachineDefinition};
use bench_types::MachineId;
use std::path::{Path, PathBuf};

/// One stored user template.
#[derive(Debug, Clone)]
pub struct UserTemplate {
    /// The definition; its `machine_id` is the template id.
    pub definition: MachineDefinition,
    /// User tags.
    pub tags: Vec<String>,
}

fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("templates")
}

/// Reads one user template; `None` when absent or unreadable.
#[must_use]
pub fn read(data_dir: &Path, id: &str) -> Option<UserTemplate> {
    if !is_valid_id(id) {
        return None;
    }
    let text = std::fs::read_to_string(dir(data_dir).join(format!("{id}.toml"))).ok()?;
    let definition = parse_definition(&text).ok()?;
    let tags = std::fs::read(dir(data_dir).join(format!("{id}.tags.json")))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    Some(UserTemplate { definition, tags })
}

/// Every readable user template, by id.
#[must_use]
pub fn list(data_dir: &Path) -> Vec<UserTemplate> {
    let Ok(entries) = std::fs::read_dir(dir(data_dir)) else { return Vec::new() };
    let mut ids: Vec<String> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(str::to_owned))
        .collect();
    ids.sort();
    ids.iter().filter_map(|id| read(data_dir, id)).collect()
}

/// Stores `definition` as the new template `id` named `name`.
///
/// # Errors
/// `IdTaken` for a built-in or existing id, or a write error.
pub fn create(
    data_dir: &Path,
    mut definition: MachineDefinition,
    id: &str,
    name: String,
    tags: &[String],
) -> Result<(), LibraryError> {
    let folder = dir(data_dir);
    let path = folder.join(format!("{id}.toml"));
    if machine_template(id).is_some() || path.exists() {
        return Err(LibraryError::IdTaken(id.to_owned()));
    }
    std::fs::create_dir_all(&folder).map_err(|e| LibraryError::Io(format!("{}: {e}", folder.display())))?;
    definition.machine_id = MachineId::new(id);
    definition.name = name;
    let text = serde_json::to_string(tags).map_err(|e| LibraryError::Io(e.to_string()))?;
    bench_config::ini_io::write_ini_atomic(&folder.join(format!("{id}.tags.json")), &text)
        .map_err(LibraryError::Io)?;
    save_definition(&path, &definition).map_err(LibraryError::Unreadable)
}
