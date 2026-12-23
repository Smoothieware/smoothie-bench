//! The machine definition library (spec 06 section 6.12): `<data_dir>/machines/<id>/` or legacy `<id>.toml`, with a sidecar
//! `<id>.meta.json` holding the revision, the template of origin and the hash of the bytes the revision names.
//! A file edited outside the bench gets the next revision the first time it is read, so a stale writer is
//! refused. Writes are atomic and serialized by one lock.
mod storage;
use bench_config::smoothie::reader::{hex, sha256};
use bench_config::{
    save_definition, BoardDefinition, DefinitionIoError, MachineDefinition,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// True for an identifier of spec 06 section 6.2 (`^[a-z][a-z0-9_]{0,47}$`).
#[must_use]
pub fn is_valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    id.len() <= 48
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// An identifier made from a display name (`My mill (2)` becomes `my_mill_2`); `machine` when nothing is left.
#[must_use]
pub fn id_from_name(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars().map(|c| c.to_ascii_lowercase()) {
        if c.is_ascii_alphanumeric() {
            if id.is_empty() && c.is_ascii_digit() {
                id.push_str("m_");
            }
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('_') {
            id.push('_');
        }
    }
    id.truncate(48);
    let id = id.trim_end_matches('_');
    if id.is_empty() {
        "machine".to_owned()
    } else {
        id.to_owned()
    }
}

/// Why a library operation failed.
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    /// No definition with this id.
    #[error("no machine {0:?}")]
    NotFound(String),
    /// The id is in use.
    #[error("a machine {0:?} already exists")]
    IdTaken(String),
    /// The caller's revision is not the stored one.
    #[error("the definition changed: revision {current} is stored")]
    Stale {
        /// The stored revision.
        current: u64,
    },
    /// A board or a running session refers to the machine.
    #[error("the machine is used by {0}")]
    InUse(String),
    /// The stored file does not load.
    #[error("{0}")]
    Unreadable(DefinitionIoError),
    /// Reading or writing failed.
    #[error("{0}")]
    Io(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Meta {
    revision: u64,
    hash: String,
    #[serde(default)]
    template_of: Option<String>,
}

/// One stored definition.
#[derive(Debug, Clone)]
pub struct Stored {
    /// The definition.
    pub definition: MachineDefinition,
    /// Bumped on each successful write.
    pub revision: u64,
    /// File modification time.
    pub updated_at: SystemTime,
    /// Template it was created from.
    pub template_of: Option<String>,
}

/// One parsed definition for a reader that repeatedly checks the same machine.
#[derive(Default)]
pub(crate) struct DefinitionReadCache {
    entry: Option<(String, Vec<u8>, MachineDefinition)>,
}

/// The library under one data directory.
#[derive(Debug)]
pub struct DefinitionLibrary {
    data_dir: PathBuf,
    lock: Mutex<()>,
}

fn io(path: &Path, error: &std::io::Error) -> LibraryError {
    LibraryError::Io(format!("{}: {error}", path.display()))
}

impl DefinitionLibrary {
    /// The library of `data_dir`.
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir, lock: Mutex::new(()) }
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        // The lock protects files, which stay consistent when a holder panics.
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dir(&self) -> PathBuf {
        self.data_dir.join("machines")
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.toml"))
    }

    fn meta_file(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.meta.json"))
    }

    /// List each identity once. Reads report collisions between storage formats.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.dir()) else { return Vec::new() };
        let mut ids: Vec<String> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter_map(|p| {
                let name = if p.is_dir() {
                    p.file_name()?
                } else if p.extension()? == "toml" {
                    p.file_stem()?
                } else {
                    return None;
                };
                name.to_str().map(str::to_owned)
            })
            .filter(|id| is_valid_id(id))
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// Reads a definition.
    ///
    /// # Errors
    /// `NotFound`, `Unreadable` or `Io`.
    pub fn read(&self, id: &str) -> Result<Stored, LibraryError> {
        let _guard = self.guard();
        self.read_locked(id)
    }

    /// Reuse a parsed definition only when the file's bytes are still identical.
    pub(crate) fn read_cached<'a>(
        &self,
        id: &str,
        cache: &'a mut DefinitionReadCache,
    ) -> Result<&'a MachineDefinition, LibraryError> {
        let _guard = self.guard();
        let (path, source) = self.source(id)?;
        let bytes = source.bytes();
        if cache.entry.as_ref().is_none_or(|(key, previous, _)| key != id || *previous != bytes) {
            let stored = self.parse_locked(id, &path, &bytes, &source)?;
            cache.entry = Some((id.to_owned(), bytes, stored.definition));
        }
        Ok(&cache.entry.as_ref().expect("definition just loaded").2)
    }

    fn read_locked(&self, id: &str) -> Result<Stored, LibraryError> {
        let (path, source) = self.source(id)?;
        let bytes = source.bytes();
        self.parse_locked(id, &path, &bytes, &source)
    }

    fn parse_locked(
        &self,
        id: &str,
        path: &Path,
        bytes: &[u8],
        source: &storage::Source,
    ) -> Result<Stored, LibraryError> {
        let mut definition = source.parse(id)?;
        let mut meta: Meta = std::fs::read(self.meta_file(id))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        bench_config::rack_upgrade::upgrade(&mut definition, meta.template_of.as_deref());
        let hash = hex(&sha256(bytes));
        if meta.hash != hash {
            meta.revision += 1;
            meta.hash = hash;
            self.write_meta(id, &meta)?;
        }
        let updated_at = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| io(path, &e))?;
        Ok(Stored { definition, revision: meta.revision, updated_at, template_of: meta.template_of })
    }

    fn write_meta(&self, id: &str, meta: &Meta) -> Result<(), LibraryError> {
        let path = self.meta_file(id);
        let text = serde_json::to_string(meta).map_err(|e| LibraryError::Io(e.to_string()))?;
        bench_config::ini_io::write_ini_atomic(&path, &text).map_err(LibraryError::Io)
    }

    /// Writes the file and the meta naming `revision`.
    fn write_locked(
        &self,
        definition: &MachineDefinition,
        revision: u64,
        template_of: Option<String>,
    ) -> Result<Stored, LibraryError> {
        let id = definition.machine_id.as_str();
        std::fs::create_dir_all(self.dir()).map_err(|e| io(&self.dir(), &e))?;
        let bytes = match self.location(id) {
            Ok(path) if path.is_dir() => storage::publish(&path, definition)?,
            Ok(_) | Err(LibraryError::NotFound(_)) => {
                let path = self.file(id);
                save_definition(&path, definition).map_err(LibraryError::Unreadable)?;
                std::fs::read(&path).map_err(|e| io(&path, &e))?
            }
            Err(error) => return Err(error),
        };
        self.write_meta(id, &Meta { revision, hash: hex(&sha256(&bytes)), template_of })?;
        self.read_locked(id)
    }

    /// Stores a new definition at revision 1.
    ///
    /// # Errors
    /// `IdTaken` or a write error.
    pub fn create(
        &self,
        definition: &MachineDefinition,
        template_of: Option<String>,
    ) -> Result<Stored, LibraryError> {
        let _guard = self.guard();
        let id = definition.machine_id.as_str();
        if !is_valid_id(id) || !matches!(self.location(id), Err(LibraryError::NotFound(_))) {
            return Err(LibraryError::IdTaken(id.to_owned()));
        }
        self.write_locked(definition, 1, template_of)
    }

    /// Replaces a stored definition when `base_revision` is the stored one.
    ///
    /// # Errors
    /// `NotFound`, `Stale` or a write error.
    pub fn replace(
        &self,
        definition: &MachineDefinition,
        base_revision: u64,
    ) -> Result<Stored, LibraryError> {
        let _guard = self.guard();
        let stored = self.read_locked(definition.machine_id.as_str())?;
        if stored.revision != base_revision {
            return Err(LibraryError::Stale { current: stored.revision });
        }
        self.write_locked(definition, stored.revision + 1, stored.template_of)
    }

    /// The boards whose `board.toml` names `machine_id`, by board id.
    #[must_use]
    pub fn board_definitions(&self, machine_id: &str) -> Vec<BoardDefinition> {
        let Ok(entries) = std::fs::read_dir(self.data_dir.join("fleet")) else { return Vec::new() };
        let mut boards: Vec<BoardDefinition> = entries
            .filter_map(|e| std::fs::read_to_string(e.ok()?.path().join("board.toml")).ok())
            .filter_map(|text| BoardDefinition::from_toml(&text).ok())
            .filter(|board| board.machine_id.as_str() == machine_id)
            .collect();
        boards.sort_by(|a, b| a.board_id.as_str().cmp(b.board_id.as_str()));
        boards
    }

    /// Deletes a definition no board refers to.
    ///
    /// # Errors
    /// `NotFound`, `InUse` or an I/O error.
    pub fn remove(&self, id: &str) -> Result<(), LibraryError> {
        let _guard = self.guard();
        let path = self.location(id)?;
        let boards: Vec<String> =
            self.board_definitions(id).iter().map(|b| b.board_id.as_str().to_owned()).collect();
        if !boards.is_empty() {
            return Err(LibraryError::InUse(boards.join(", ")));
        }
        if path.is_dir() {
            storage::retire(&path)?;
        } else {
            std::fs::remove_file(&path).map_err(|e| io(&path, &e))?;
        }
        match std::fs::remove_file(self.meta_file(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(&self.meta_file(id), &e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_library_tracks_all_layers_and_refuses_duplicate_ids() {
        const ID: &str = "mill_3axis_300";
        const TEXT: &str = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml");
        let data = tempfile::tempdir().unwrap();
        let library = DefinitionLibrary::new(data.path().into());
        let root = library.dir().join(ID);
        std::fs::create_dir_all(&root).unwrap();
        let mut model = bench_config::parse_definition(TEXT).unwrap();
        let package = bench_config::package::Package::split(&model).unwrap();
        for (name, value) in package.documents() {
            std::fs::write(root.join(name), value).unwrap();
        }
        assert_eq!(library.ids(), [ID]);
        let mut cache = DefinitionReadCache::default();
        assert_eq!(library.read_cached(ID, &mut cache).unwrap(), &model);
        assert!(matches!(library.create(&model, None), Err(LibraryError::IdTaken(_))));
        std::fs::write(root.join("geometry.toml"), "").unwrap();
        assert!(library.read_cached(ID, &mut cache).is_err());
        std::fs::write(root.join("geometry.toml"), package.geometry).unwrap();
        std::fs::write(root.join("assembly.step"), "original").unwrap();
        model.cameras[0].name = "Side view".into();
        assert_eq!(library.replace(&model, 1).unwrap().revision, 2);
        assert_eq!(library.read_cached(ID, &mut cache).unwrap(), &model);
        assert_eq!(std::fs::read_to_string(root.join("assembly.step")).unwrap(), "original");
        assert!(matches!(library.replace(&model, 1), Err(LibraryError::Stale { .. })));
        std::fs::write(library.file(ID), TEXT).unwrap();
        assert!(library.read(ID).is_err());
        assert!(library.remove(ID).is_err());
        std::fs::remove_file(library.file(ID)).unwrap();
        library.remove(ID).unwrap();
        assert!(library.ids().is_empty());
    }

    #[test]
    fn camera_definition_cache_observes_external_edits_and_removal() {
        const ID: &str = "mill_3axis_300";
        const ORIGINAL: &str = include_str!("../../bench_config/templates/mill_3axis_300/machine.toml");
        let data = std::env::temp_dir().join(format!("sb-camera-definition-cache-{}", std::process::id()));
        let library = DefinitionLibrary::new(data.clone());
        std::fs::create_dir_all(library.dir()).unwrap();
        let path = library.file(ID);
        std::fs::write(&path, ORIGINAL).unwrap();
        let mut cache = DefinitionReadCache::default();
        assert_eq!(library.read_cached(ID, &mut cache).unwrap().cameras[0].name, "Overview");
        assert_eq!(library.read_cached(ID, &mut cache).unwrap().cameras[0].name, "Overview");

        let updated = ORIGINAL.replace("Overview", "Side view");
        std::fs::write(&path, &updated).unwrap();
        assert_eq!(library.read_cached(ID, &mut cache).unwrap().cameras[0].name, "Side view");
        assert_eq!(library.read(ID).unwrap().revision, 2);

        std::fs::write(&path, "invalid TOML").unwrap();
        assert!(matches!(library.read_cached(ID, &mut cache), Err(LibraryError::Unreadable(_))));
        std::fs::write(&path, updated).unwrap();
        assert_eq!(library.read_cached(ID, &mut cache).unwrap().cameras[0].name, "Side view");

        library.remove(ID).unwrap();
        assert!(matches!(library.read_cached(ID, &mut cache), Err(LibraryError::NotFound(_))));
        std::fs::remove_dir(library.dir()).unwrap();
        std::fs::remove_dir(data).unwrap();
    }
}
