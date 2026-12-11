//! The user's material file (spec 06 section 6.13): built-ins are read-only; a deleted material keeps its place
//! so that no material id moves.
use bench_workpiece::materials::{user_materials_path, MaterialEntry, MaterialFile, MaterialTable};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// Why a material edit failed.
#[derive(Debug, thiserror::Error)]
pub enum MaterialError {
    /// No user material with this name.
    #[error("no material {0:?}")]
    NotFound(String),
    /// Built-in materials cannot be changed.
    #[error("{0:?} is a built-in material")]
    ReadOnly(String),
    /// A workpiece of a running session is made of it.
    #[error("the material is used by session {0}")]
    InUse(String),
    /// A field is invalid.
    #[error("{1}")]
    Invalid(&'static str, &'static str),
    /// The file cannot be read or written.
    #[error("{0}")]
    Io(String),
}

/// Serializes edits of the user file.
#[derive(Debug, Default)]
pub struct MaterialStore {
    lock: Mutex<()>,
}

fn read(data_dir: &Path) -> Result<MaterialFile, MaterialError> {
    MaterialFile::read(data_dir).map_err(|e| MaterialError::Io(e.to_string()))
}

fn write(data_dir: &Path, file: &MaterialFile) -> Result<(), MaterialError> {
    // Refuse a file the table would not load (too many entries, a repeated name).
    MaterialTable::builtin()
        .append(file.material.clone())
        .map_err(|_| MaterialError::Invalid("/name", "the material table is full or the name is taken"))?;
    let path = user_materials_path(data_dir);
    let text = toml::to_string_pretty(file).map_err(|e| MaterialError::Io(e.to_string()))?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|e| MaterialError::Io(format!("{}: {e}", folder.display())))?;
    }
    bench_config::ini_io::write_ini_atomic(&path, &text).map_err(MaterialError::Io)
}

fn is_builtin(name: &str) -> bool {
    MaterialTable::builtin().by_name(name).is_some()
}

impl MaterialStore {
    /// Creates or replaces a user material.
    ///
    /// # Errors
    /// `ReadOnly`, `Invalid` or `Io`.
    pub fn put(&self, data_dir: &Path, mut entry: MaterialEntry) -> Result<(), MaterialError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if is_builtin(&entry.name) {
            return Err(MaterialError::ReadOnly(entry.name));
        }
        entry.check().map_err(|(field, why)| MaterialError::Invalid(field, why))?;
        entry.deleted = false;
        let mut file = read(data_dir)?;
        match file.material.iter_mut().find(|m| m.name == entry.name) {
            Some(existing) => *existing = entry,
            None => file.material.push(entry),
        }
        write(data_dir, &file)
    }

    /// Deletes a user material no running session uses (`user` names such a session).
    ///
    /// # Errors
    /// `ReadOnly`, `NotFound`, `InUse` or `Io`.
    pub fn remove(&self, data_dir: &Path, name: &str, user: Option<String>) -> Result<(), MaterialError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if is_builtin(name) {
            return Err(MaterialError::ReadOnly(name.to_owned()));
        }
        let mut file = read(data_dir)?;
        let Some(entry) = file.material.iter_mut().find(|m| m.name == name && !m.deleted) else {
            return Err(MaterialError::NotFound(name.to_owned()));
        };
        if let Some(session) = user {
            return Err(MaterialError::InUse(session));
        }
        entry.deleted = true;
        write(data_dir, &file)
    }
}
