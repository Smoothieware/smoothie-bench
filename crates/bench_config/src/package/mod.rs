//! Versioned storage documents. The simulator still consumes a resolved MachineDefinition.
mod disk;
use crate::{DefinitionIoError, MachineDefinition, CURRENT_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use toml::{Table, Value};

type Error = DefinitionIoError;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    package_version: u32,
    machine_id: String,
    files: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dependencies: BTreeMap<String, Asset>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Asset {
    size: usize,
    sha256: String,
}

fn assets(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Asset> {
    files.iter().map(|(name, bytes)| {
        let asset = Asset { size: bytes.len(), sha256: format!("{:x}", Sha256::digest(bytes)) };
        (name.clone(), asset)
    }).collect()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    schema_version: u32,
    links: BTreeMap<String, Vec<Value>>,
}

/// A consistent set of UTF-8 documents, independent of disk or ZIP storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Integrity and ownership of the three source documents.
    pub manifest: String,
    /// Mechanics, attachments and controller settings.
    pub machine: String,
    /// Ordered visual shapes by rigid link.
    pub geometry: String,
    /// Ordered contact shapes by rigid link.
    pub collision: String,
}

fn encode(value: &impl Serialize) -> Result<String, Error> {
    toml::to_string(value).map_err(|e| Error::Serialize(e.to_string()))
}

fn decode<T: serde::de::DeserializeOwned>(name: &str, text: &str) -> Result<T, Error> {
    toml::from_str(text).map_err(|e| Error::Schema(format!("{name}: {e}")))
}

fn links(machine: &mut Table) -> Result<&mut Vec<Value>, Error> {
    machine
        .get_mut("tree")
        .and_then(|tree| tree.get_mut("links"))
        .and_then(Value::as_array_mut)
        .ok_or_else(|| Error::Schema("machine.toml: missing tree.links".into()))
}

fn link_id(link: &Table) -> Result<String, Error> {
    link.get("link_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::Schema("machine.toml: missing link_id".into()))
}

fn shape_list(link: &mut Table, field: &str) -> Result<Vec<Value>, Error> {
    match link.remove(field) {
        Some(Value::Array(entries)) => Ok(entries),
        None => Ok(Vec::new()),
        _ => Err(Error::Schema(format!("expected {field} array"))),
    }
}

impl Package {
    fn hashes(&self) -> BTreeMap<String, String> {
        [
            ("machine.toml", &self.machine),
            ("geometry.toml", &self.geometry),
            ("collision.toml", &self.collision),
        ]
        .into_iter()
        .map(|(name, text)| (name.to_owned(), format!("{:x}", Sha256::digest(text.as_bytes()))))
        .collect()
    }

    /// Split the resolved model without changing the order of shapes within a link.
    ///
    /// # Errors
    /// Rejects duplicate owners, unsupported versions and serialization failures.
    pub fn split(model: &MachineDefinition) -> Result<Self, Error> {
        if model.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(Error::Schema("expected a resolved machine definition".into()));
        }
        let mut machine: Table = decode("machine.toml", &encode(model)?)?;
        machine.insert("schema_version".into(), Value::Integer(3));
        let mut geometry = Layer { schema_version: 1, links: BTreeMap::new() };
        let mut collision = Layer { schema_version: 1, links: BTreeMap::new() };
        for value in links(&mut machine)? {
            let link = value.as_table_mut().ok_or_else(|| Error::Schema("invalid link".into()))?;
            let id = link_id(link)?;
            if geometry.links.insert(id.clone(), shape_list(link, "visual")?).is_some() {
                return Err(Error::Schema(format!("duplicate link {id}")));
            }
            collision.links.insert(id, shape_list(link, "collision")?);
        }
        let mut package = Self {
            manifest: String::new(),
            machine: encode(&machine)?,
            geometry: encode(&geometry)?,
            collision: encode(&collision)?,
        };
        package.manifest = encode(&Manifest {
            package_version: 1,
            machine_id: model.machine_id.as_str().to_owned(),
            files: package.hashes(),
            dependencies: BTreeMap::new(),
        })?;
        Ok(package)
    }

    /// Verify the complete revision before binding either layer.
    ///
    /// # Errors
    /// Rejects mismatched documents, unsupported versions and ambiguous or missing owners.
    pub fn resolve(&self) -> Result<MachineDefinition, Error> {
        self.resolve_with(&BTreeMap::new())
    }

    /// Bind an archive's complete auxiliary file set to a freshly split package.
    ///
    /// # Errors
    /// Refuses a malformed manifest or an already bound revision.
    pub fn bind(&mut self, files: &BTreeMap<String, Vec<u8>>) -> Result<(), Error> {
        let mut manifest: Manifest = decode("manifest.toml", &self.manifest)?;
        if !manifest.dependencies.is_empty() {
            return Err(Error::Schema("dependencies already bound".into()));
        }
        manifest.dependencies = assets(files);
        self.manifest = encode(&manifest)?;
        Ok(())
    }

    /// Verify auxiliary file membership, sizes and digests before resolving.
    ///
    /// # Errors
    /// Rejects missing, changed or unexpected files and invalid definition layers.
    pub fn resolve_with(&self, files: &BTreeMap<String, Vec<u8>>) -> Result<MachineDefinition, Error> {
        let manifest: Manifest = decode("manifest.toml", &self.manifest)?;
        if manifest.dependencies != assets(files) {
            return Err(Error::Schema("manifest.toml: dependency mismatch".into()));
        }
        if manifest.package_version != 1 {
            return Err(Error::Schema("manifest.toml: unsupported package version".into()));
        }
        let hashes = self.hashes();
        for (name, hash) in &hashes {
            if manifest.files.get(name) != Some(hash) {
                return Err(Error::Schema(format!("{name}: digest mismatch")));
            }
        }
        if hashes.len() != manifest.files.len() {
            return Err(Error::Schema("manifest.toml: unresolved dependency".into()));
        }
        let mut machine: Table = decode("machine.toml", &self.machine)?;
        if machine.get("schema_version").and_then(Value::as_integer) != Some(3)
            || machine.get("machine_id").and_then(Value::as_str) != Some(manifest.machine_id.as_str())
        {
            return Err(Error::Schema("machine.toml: invalid version or identity".into()));
        }
        machine.insert("schema_version".into(), Value::Integer(i64::from(CURRENT_SCHEMA_VERSION)));
        let mut owners = BTreeSet::new();
        for value in links(&mut machine)? {
            let link = value.as_table().ok_or_else(|| Error::Schema("invalid link".into()))?;
            let id = link_id(link)?;
            if !owners.insert(id.clone()) {
                return Err(Error::Schema(format!("duplicate link {id}")));
            }
        }
        for (name, field, document) in [
            ("geometry.toml", "visual", &self.geometry),
            ("collision.toml", "collision", &self.collision),
        ] {
            let mut layer: Layer = decode(name, document)?;
            if layer.schema_version != 1 {
                return Err(Error::Schema(format!("{name}: unsupported version")));
            }
            for value in links(&mut machine)? {
                let link = value.as_table_mut().ok_or_else(|| Error::Schema("invalid link".into()))?;
                let id = link_id(link)?;
                let entries = layer.links.remove(&id).ok_or_else(|| Error::Schema(format!("{name}: missing {id}")))?;
                if link.insert(field.into(), Value::Array(entries)).is_some() {
                    return Err(Error::Schema(format!("machine.toml: inline {field} on {id}")));
                }
            }
            if let Some(id) = layer.links.keys().next() {
                return Err(Error::Schema(format!("{name}: unknown link {id}")));
            }
        }
        machine.try_into().map_err(|e: toml::de::Error| Error::Schema(e.to_string()))
    }
}
