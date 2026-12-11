//! Part meshes and machine bundles (spec 06 section 6.12). A bundle is a zip with `machine.toml`, `tools.toml`,
//! `materials.toml`, `meshes/...` and optionally a board's configuration files. Import never overwrites.
use crate::definition_library::is_valid_id;
use bench_config::definition::MachineDefinition;
use bench_config::machine_api::{ImportEntry, ImportKind};
use bench_config::tool_library::ToolFile;
use bench_config::{to_toml, ToolLibrary};
use bench_workpiece::materials::MaterialFile;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

/// Largest mesh, and largest unpacked bundle, bytes.
pub const MAX_MESH_BYTES: usize = 64 * 1024 * 1024;
/// Most entries in a bundle.
const MAX_ENTRIES: usize = 256;

/// Why a mesh or bundle is refused.
#[derive(Debug, thiserror::Error)]
pub enum BundleError {
    /// The content is not what it claims to be.
    #[error("{0}")]
    Invalid(String),
    /// Reading or writing failed.
    #[error("{0}")]
    Io(String),
}

fn invalid(error: impl std::fmt::Display) -> BundleError {
    BundleError::Invalid(error.to_string())
}

fn failed(error: impl std::fmt::Display) -> BundleError {
    BundleError::Io(error.to_string())
}

/// A relative mesh path of plain components.
fn mesh_file(data_dir: &Path, relative: &str) -> Option<PathBuf> {
    let plain = !relative.is_empty()
        && relative.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        });
    plain.then(|| data_dir.join("meshes").join(relative))
}

/// Checks the binary glTF 2 header.
///
/// # Errors
/// `Invalid`.
pub fn check_glb(bytes: &[u8]) -> Result<(), BundleError> {
    let word =
        |at: usize| bytes.get(at..at + 4).and_then(|s| <[u8; 4]>::try_from(s).ok()).map(u32::from_le_bytes);
    let is_whole = word(8).and_then(|n| usize::try_from(n).ok()) == Some(bytes.len());
    if bytes.starts_with(b"glTF") && word(4) == Some(2) && is_whole && bytes.len() <= MAX_MESH_BYTES {
        Ok(())
    } else {
        Err(invalid("not a complete binary glTF 2 file of at most 64 MiB"))
    }
}

/// The id of a mesh: the first 16 bytes of its SHA-256.
fn mesh_id(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(16).fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Creates `path` with `bytes` unless it exists; `false` when it exists with other content.
fn create_file(path: &Path, bytes: &[u8]) -> Result<Option<bool>, BundleError> {
    if let Ok(existing) = std::fs::read(path) {
        return Ok((existing != bytes).then_some(false));
    }
    let parent = path.parent().ok_or_else(|| failed("no parent directory"))?;
    std::fs::create_dir_all(parent).map_err(failed)?;
    let temporary = path.with_extension("part");
    std::fs::write(&temporary, bytes).map_err(failed)?;
    std::fs::rename(&temporary, path).map_err(failed)?;
    Ok(Some(true))
}

/// Stores a mesh of a machine and returns its id and `mesh_file` path.
///
/// # Errors
/// [`BundleError`].
pub fn store_mesh(data_dir: &Path, machine_id: &str, bytes: &[u8]) -> Result<(String, String), BundleError> {
    check_glb(bytes)?;
    let id = mesh_id(bytes);
    let relative = format!("{machine_id}/{id}.glb");
    let path = mesh_file(data_dir, &relative).ok_or_else(|| invalid("machine id"))?;
    create_file(&path, bytes)?;
    Ok((id, relative))
}

/// The bytes of a stored mesh; `None` when there is none.
#[must_use]
pub fn read_mesh(data_dir: &Path, machine_id: &str, id: &str) -> Option<Vec<u8>> {
    if !is_valid_id(machine_id) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    std::fs::read(mesh_file(data_dir, &format!("{machine_id}/{id}.glb"))?).ok()
}

/// Every string under a key in `keys`, anywhere in `value`.
fn strings(value: &Value, keys: &[&str], found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                match inner {
                    Value::String(text) if keys.contains(&key.as_str()) => {
                        found.insert(text.clone());
                    }
                    _ => strings(inner, keys, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|inner| strings(inner, keys, found)),
        _ => {}
    }
}

/// Mesh paths (`mesh_file.path`) anywhere in `value`.
fn mesh_paths(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(path) = map.get("mesh_file").and_then(|m| m.get("path")).and_then(Value::as_str) {
                found.insert(path.to_owned());
            }
            map.values().for_each(|inner| mesh_paths(inner, found));
        }
        Value::Array(items) => items.iter().for_each(|inner| mesh_paths(inner, found)),
        _ => {}
    }
}

/// The zip of `definition` with the user's tools, materials and meshes it refers to, plus `extra` files.
///
/// # Errors
/// [`BundleError`].
pub fn export(
    data_dir: &Path,
    definition: &MachineDefinition,
    extra: &[(&str, Vec<u8>)],
) -> Result<Vec<u8>, BundleError> {
    let value = serde_json::to_value(definition).map_err(failed)?;
    let (mut tool_ids, mut material_names, mut meshes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    strings(&value, &["default_tool", "tool_id"], &mut tool_ids);
    strings(&value, &["material"], &mut material_names);
    mesh_paths(&value, &mut meshes);
    let tools = ToolLibrary::with_user(data_dir).map_err(failed)?;
    let tools =
        ToolFile { tool: tools.iter().filter(|t| tool_ids.contains(t.id.as_str())).cloned().collect() };
    // Built-in materials exist in every bench; only the user's need to travel.
    let mut materials = MaterialFile::read(data_dir).map_err(failed)?;
    materials.material.retain(|m| !m.deleted && material_names.contains(&m.name));
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("machine.toml".into(), to_toml(definition).map_err(failed)?.into_bytes()),
        ("tools.toml".into(), toml::to_string(&tools).map_err(failed)?.into_bytes()),
        ("materials.toml".into(), toml::to_string(&materials).map_err(failed)?.into_bytes()),
    ];
    for relative in meshes {
        // Meshes shipped with the bench are not under the data directory and need no copy.
        if let Some(bytes) = mesh_file(data_dir, &relative).and_then(|p| std::fs::read(p).ok()) {
            files.push((format!("meshes/{relative}"), bytes));
        }
    }
    files.extend(extra.iter().map(|(name, bytes)| ((*name).to_owned(), bytes.clone())));
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer.start_file(name, SimpleFileOptions::default()).map_err(failed)?;
        writer.write_all(&bytes).map_err(failed)?;
    }
    Ok(writer.finish().map_err(failed)?.into_inner())
}

/// An unpacked bundle.
#[derive(Debug, Default)]
pub struct Bundle {
    /// Text of `machine.toml`.
    pub machine: String,
    /// Tools it carries.
    pub tools: ToolFile,
    /// Materials it carries.
    pub materials: MaterialFile,
    /// Meshes by `mesh_file` path.
    pub meshes: Vec<(String, Vec<u8>)>,
}

/// Unpacks a bundle within the size and entry limits; every mesh is checked.
///
/// # Errors
/// `Invalid`.
pub fn unpack(bytes: &[u8]) -> Result<Bundle, BundleError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    if archive.len() > MAX_ENTRIES {
        return Err(invalid("too many entries"));
    }
    let mut bundle = Bundle::default();
    let mut left = MAX_MESH_BYTES;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(invalid)?;
        let name = entry.name().to_owned();
        let mut content = Vec::new();
        let limit = u64::try_from(left).map_err(invalid)?;
        entry.take(limit + 1).read_to_end(&mut content).map_err(invalid)?;
        left = left.checked_sub(content.len()).ok_or_else(|| invalid("the bundle unpacks past 64 MiB"))?;
        let text = || String::from_utf8(content.clone()).map_err(invalid);
        match name.as_str() {
            "machine.toml" => bundle.machine = text()?,
            "tools.toml" => bundle.tools = toml::from_str(&text()?).map_err(invalid)?,
            "materials.toml" => bundle.materials = toml::from_str(&text()?).map_err(invalid)?,
            _ => {
                if let Some(relative) = name.strip_prefix("meshes/") {
                    check_glb(&content)?;
                    if mesh_file(Path::new(""), relative).is_none() {
                        return Err(invalid(format!("mesh path {relative:?}")));
                    }
                    bundle.meshes.push((relative.to_owned(), content));
                }
            }
        }
    }
    if bundle.machine.is_empty() {
        return Err(invalid("the bundle has no machine.toml"));
    }
    Ok(bundle)
}

/// Creates the missing meshes of a bundle, recording what was created and what differs.
///
/// # Errors
/// `Io`.
pub fn install_meshes(
    data_dir: &Path,
    meshes: &[(String, Vec<u8>)],
    created: &mut Vec<ImportEntry>,
    collisions: &mut Vec<ImportEntry>,
) -> Result<(), BundleError> {
    for (relative, bytes) in meshes {
        let path = mesh_file(data_dir, relative).ok_or_else(|| invalid("mesh path"))?;
        let entry = ImportEntry { kind: ImportKind::Mesh, id: relative.clone() };
        match create_file(&path, bytes)? {
            Some(true) => created.push(entry),
            Some(false) => collisions.push(entry),
            None => {}
        }
    }
    Ok(())
}
