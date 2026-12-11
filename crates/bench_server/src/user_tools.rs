//! The user's tool file (spec 06 section 6.13): built-in tools are read-only, edits are checked and written
//! atomically under one lock.
use bench_config::tool_library::{user_tools_path, ToolFile};
use bench_config::{ToolDefinition, ToolLibrary};
use bench_types::ToolId;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// Why a tool edit failed.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// No user or built-in tool with this id.
    #[error("no tool {0:?}")]
    NotFound(String),
    /// Built-in tools cannot be changed.
    #[error("{0:?} is a built-in tool")]
    ReadOnly(String),
    /// A machine mounts it.
    #[error("the tool is the default tool of {0}")]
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
pub struct ToolStore {
    lock: Mutex<()>,
}

fn is_builtin(id: &ToolId) -> bool {
    ToolLibrary::builtin().get(id).is_some()
}

fn write(data_dir: &Path, tools: Vec<ToolDefinition>) -> Result<(), ToolError> {
    let path = user_tools_path(data_dir);
    let text = toml::to_string_pretty(&ToolFile { tool: tools }).map_err(|e| ToolError::Io(e.to_string()))?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| ToolError::Io(format!("{}: {e}", folder.display())))?;
    }
    bench_config::ini_io::write_ini_atomic(&path, &text).map_err(ToolError::Io)
}

fn user(data_dir: &Path) -> Result<Vec<ToolDefinition>, ToolError> {
    Ok(ToolLibrary::user(data_dir).map_err(ToolError::Io)?.iter().cloned().collect())
}

impl ToolStore {
    /// Creates or replaces a user tool.
    ///
    /// # Errors
    /// `ReadOnly`, `Invalid` or `Io`.
    pub fn put(&self, data_dir: &Path, tool: ToolDefinition) -> Result<(), ToolError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if is_builtin(&tool.id) {
            return Err(ToolError::ReadOnly(tool.id.as_str().to_owned()));
        }
        tool.check().map_err(|(field, why)| ToolError::Invalid(field, why))?;
        let mut tools = user(data_dir)?;
        tools.retain(|t| t.id != tool.id);
        tools.push(tool);
        write(data_dir, tools)
    }

    /// Deletes a user tool unless `users` (machines mounting it) is not empty.
    ///
    /// # Errors
    /// `ReadOnly`, `NotFound`, `InUse` or `Io`.
    pub fn remove(&self, data_dir: &Path, id: &ToolId, users: &[String]) -> Result<(), ToolError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if is_builtin(id) {
            return Err(ToolError::ReadOnly(id.as_str().to_owned()));
        }
        let mut tools = user(data_dir)?;
        let before = tools.len();
        tools.retain(|t| &t.id != id);
        if tools.len() == before {
            return Err(ToolError::NotFound(id.as_str().to_owned()));
        }
        if !users.is_empty() {
            return Err(ToolError::InUse(users.join(", ")));
        }
        write(data_dir, tools)
    }

    /// Adds every tool whose id is free; returns the ids imported and the ids left alone. Nothing is written
    /// when any tool is invalid.
    ///
    /// # Errors
    /// `Invalid` or `Io`.
    pub fn import(
        &self,
        data_dir: &Path,
        incoming: Vec<ToolDefinition>,
    ) -> Result<(Vec<ToolId>, Vec<ToolId>), ToolError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        for tool in &incoming {
            tool.check().map_err(|(field, why)| ToolError::Invalid(field, why))?;
        }
        let mut tools = user(data_dir)?;
        let (mut imported, mut collisions) = (Vec::new(), Vec::new());
        for tool in incoming {
            if is_builtin(&tool.id) || tools.iter().any(|t| t.id == tool.id) {
                collisions.push(tool.id);
            } else {
                imported.push(tool.id.clone());
                tools.push(tool);
            }
        }
        write(data_dir, tools)?;
        Ok((imported, collisions))
    }
}
