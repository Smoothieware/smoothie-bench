//! Machine definition TOML parsing and files (spec 03 3.2, 3.16). `schema_version` is read first so that a file
//! from a newer bench is rejected with a clear error rather than an unknown-field error; older versions pass
//! through the migration chain.
use crate::definition::{MachineDefinition, CURRENT_SCHEMA_VERSION};
use crate::ini_io;
use std::path::Path;

/// Why a machine definition could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DefinitionIoError {
    /// Not valid TOML.
    #[error("machine definition is not valid TOML: {0}")]
    Syntax(String),
    /// No integer `schema_version` at the top level.
    #[error("machine definition has no integer schema_version")]
    SchemaVersionMissing,
    /// Written by a newer bench.
    #[error("machine definition schema_version {found} is newer than this build supports ({supported})")]
    SchemaVersionTooNew {
        /// Version in the file.
        found: i64,
        /// Newest version this build reads.
        supported: u32,
    },
    /// Older than any version with a migration, or not positive.
    #[error("machine definition schema_version {0} is not supported")]
    SchemaVersionUnsupported(i64),
    /// Valid TOML that does not match the schema (unknown field, wrong type, missing field).
    #[error("machine definition does not match the schema: {0}")]
    Schema(String),
    /// Serialization failed.
    #[error("machine definition could not be serialized: {0}")]
    Serialize(String),
    /// Reading or writing the file failed.
    #[error("machine definition file error: {0}")]
    File(String),
}

/// A migration from `from` to `from + 1`, applied to the raw table.
type Migration = (u32, fn(&mut toml::Table));

/// Migrations by source version, in order. Version 2 adds an optional field.
const MIGRATIONS: &[Migration] = &[(1, |_| {})];

/// Oldest version this build can migrate from.
fn oldest_supported() -> u32 {
    MIGRATIONS.first().map_or(CURRENT_SCHEMA_VERSION, |(from, _)| *from)
}

/// Parses a machine definition from TOML text.
///
/// # Errors
/// Syntax errors, a missing, newer or unsupported `schema_version`, and schema mismatches.
pub fn parse_definition(text: &str) -> Result<MachineDefinition, DefinitionIoError> {
    let mut table: toml::Table =
        text.parse().map_err(|e: toml::de::Error| DefinitionIoError::Syntax(e.to_string()))?;
    let found = table
        .get("schema_version")
        .and_then(toml::Value::as_integer)
        .ok_or(DefinitionIoError::SchemaVersionMissing)?;
    if found > i64::from(CURRENT_SCHEMA_VERSION) {
        return Err(DefinitionIoError::SchemaVersionTooNew { found, supported: CURRENT_SCHEMA_VERSION });
    }
    if found < i64::from(oldest_supported()) {
        return Err(DefinitionIoError::SchemaVersionUnsupported(found));
    }
    if found == i64::from(CURRENT_SCHEMA_VERSION) {
        return toml::from_str(text).map_err(|e: toml::de::Error| DefinitionIoError::Schema(e.to_string()));
    }
    for (from, migrate) in MIGRATIONS {
        if i64::from(*from) >= found {
            migrate(&mut table);
            table.insert("schema_version".to_owned(), toml::Value::Integer(i64::from(*from) + 1));
        }
    }
    table.try_into().map_err(|e: toml::de::Error| DefinitionIoError::Schema(e.to_string()))
}

/// Serializes a definition to TOML text.
///
/// # Errors
/// When the definition holds a value TOML cannot express.
pub fn to_toml(definition: &MachineDefinition) -> Result<String, DefinitionIoError> {
    toml::to_string_pretty(definition).map_err(|e| DefinitionIoError::Serialize(e.to_string()))
}

/// Reads a split package directory or a legacy machine definition file.
///
/// # Errors
/// File errors and every [`parse_definition`] error.
pub fn load_definition(path: &Path) -> Result<MachineDefinition, DefinitionIoError> {
    if path.is_dir() {
        return crate::package::Package::read(path)?.resolve();
    }
    parse_definition(&ini_io::read_ini(path).map_err(DefinitionIoError::File)?)
}

/// Writes a definition atomically (temp file, fsync, rename).
///
/// # Errors
/// Serialization and file errors; the old file stays intact then.
pub fn save_definition(path: &Path, definition: &MachineDefinition) -> Result<(), DefinitionIoError> {
    ini_io::write_ini_atomic(path, &to_toml(definition)?).map_err(DefinitionIoError::File)
}
