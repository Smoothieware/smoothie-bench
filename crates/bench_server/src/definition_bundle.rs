//! Part meshes and machine bundles (spec 06 section 6.12). A bundle is a zip with `machine.toml`, `tools.toml`,
//! `materials.toml`, `meshes/...` and optionally a board's configuration files. Import never overwrites.
mod archive;
use crate::definition_library::is_valid_id;
use bench_config::package::Package;
use bench_config::definition::MachineDefinition;
use bench_config::machine_api::{ImportEntry, ImportKind};
use bench_config::tool_library::ToolFile;
use bench_config::{to_toml, ToolLibrary};
use bench_workpiece::materials::MaterialFile;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
#[cfg(test)]
use std::io::{Cursor, Write};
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
    let mut assets = archive::Files::new();
    for (name, content) in files {
        if assets.insert(name, content).is_some() {
            return Err(invalid("duplicate bundle asset"));
        }
    }
    let mut package = Package::split(definition).map_err(failed)?;
    package.bind(&assets).map_err(failed)?;
    for (name, text) in package.documents() {
        if assets.insert(name.into(), text.as_bytes().to_vec()).is_some() {
            return Err(invalid("asset shadows a machine document"));
        }
    }
    archive::write(assets)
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
    /// Board settings retained separately until a board is assigned.
    pub board_files: Vec<(String, Vec<u8>)>,
    /// Meshes by `mesh_file` path.
    pub meshes: Vec<(String, Vec<u8>)>,
}

/// Unpacks a bundle within the size and entry limits; every mesh is checked.
///
/// # Errors
/// `Invalid`.
pub fn unpack(bytes: &[u8]) -> Result<Bundle, BundleError> {
    let mut files = archive::read(bytes)?;
    let mut document = |name: &str| {
        let content = files.remove(name).ok_or_else(|| invalid(format!("missing {name}")))?;
        String::from_utf8(content).map_err(invalid)
    };
    let machine = document("machine.toml")?;
    let mut bundle = Bundle::default();
    bundle.machine = if files.contains_key("manifest.toml") {
        let mut layer = |name: &str| {
            let content = files.remove(name).ok_or_else(|| invalid(format!("missing {name}")))?;
            String::from_utf8(content).map_err(invalid)
        };
        let package = Package {
            machine,
            manifest: layer("manifest.toml")?,
            geometry: layer("geometry.toml")?,
            collision: layer("collision.toml")?,
        };
        to_toml(&package.resolve_with(&files).map_err(invalid)?).map_err(invalid)?
    } else {
        machine
    };
    for (name, content) in files {
        let text = || std::str::from_utf8(&content).map_err(invalid);
        match name.as_str() {
            "tools.toml" => bundle.tools = toml::from_str(text()?).map_err(invalid)?,
            "materials.toml" => bundle.materials = toml::from_str(text()?).map_err(invalid)?,
            "config.ini" | "simulation.ini" => bundle.board_files.push((name, content)),
            _ => {
                let relative = name.strip_prefix("meshes/").ok_or_else(|| invalid(format!("unknown bundle entry {name}")))?;
                check_glb(&content)?;
                bundle.meshes.push((relative.to_owned(), content));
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

#[cfg(test)]
mod tests {
    use super::*;
    use bench_config::parse_definition;

    const TEXT: &str = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml");

    fn archive(names: &[&str]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(TEXT.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn legacy_zip_and_invalid_paths() {
        assert_eq!(unpack(&archive(&["machine.toml"])).unwrap().machine, TEXT);
        for name in ["../other", "MACHINE.toml", "/absolute", "a//b", "cache/file", "a\\b"] {
            assert!(unpack(&archive(&["machine.toml", name])).is_err(), "{name}");
        }
        assert!(unpack(&archive(&["machine.toml", "geometry.toml"])).is_err());
    }

    #[test]
    fn portable_definition_includes_every_layer() {
        let data = tempfile::tempdir().unwrap();
        let model = parse_definition(TEXT).unwrap();
        let bytes = export(data.path(), &model, &[]).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        for name in ["manifest.toml", "machine.toml", "geometry.toml", "collision.toml"] {
            assert!(zip.by_name(name).is_ok(), "{name}");
        }
        assert_eq!(parse_definition(&unpack(&bytes).unwrap().machine).unwrap(), model);
    }
}
