//! Workshop files under `data_dir/workshops/<workshop_id>.toml`, written atomically.
use crate::model::{Workshop, WorkshopId};
use std::path::{Path, PathBuf};

/// Why a file operation failed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The id would not be a safe file name.
    #[error("workshop id {0:?} must be 1 to 64 letters, digits, '-' or '_'")]
    BadId(String),
    /// No such workshop.
    #[error("no workshop {0}")]
    NotFound(WorkshopId),
    /// A workshop with this id exists.
    #[error("workshop {0} already exists")]
    Exists(WorkshopId),
    /// The file could not be read, written or parsed.
    #[error("{0}")]
    Io(String),
}

/// Reads and writes workshop files in one folder.
#[derive(Debug, Clone)]
pub struct WorkshopStore {
    folder: PathBuf,
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl WorkshopStore {
    /// A store under `data_dir/workshops`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self { folder: data_dir.join("workshops") }
    }

    fn path(&self, id: &WorkshopId) -> Result<PathBuf, StoreError> {
        if valid_id(&id.0) {
            Ok(self.folder.join(format!("{}.toml", id.0)))
        } else {
            Err(StoreError::BadId(id.0.clone()))
        }
    }

    /// Ids of every stored workshop, sorted.
    ///
    /// # Errors
    /// `Io` when the folder cannot be listed.
    pub fn list(&self) -> Result<Vec<WorkshopId>, StoreError> {
        let Ok(entries) = std::fs::read_dir(&self.folder) else { return Ok(Vec::new()) };
        let mut ids: Vec<WorkshopId> = entries
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".toml").map(str::to_owned))
            .filter(|n| valid_id(n))
            .map(WorkshopId)
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// Loads a workshop and checks that its content is consistent.
    ///
    /// # Errors
    /// `NotFound`, `BadId` or `Io` (also when the file breaks an invariant).
    pub fn load(&self, id: &WorkshopId) -> Result<Workshop, StoreError> {
        let path = self.path(id)?;
        let text = std::fs::read_to_string(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                StoreError::NotFound(id.clone())
            } else {
                StoreError::Io(format!("{}: {e}", path.display()))
            }
        })?;
        let mut shop: Workshop =
            toml::from_str(&text).map_err(|e| StoreError::Io(format!("{}: {e}", path.display())))?;
        // Catalogue sizes change between versions: put misplaced items back instead of refusing the workshop.
        crate::repair::fit_to_catalogue(&mut shop);
        crate::plates::give_missing(&mut shop);
        crate::invariants::check_loaded(&shop).map_err(|e| StoreError::Io(format!("{}: {e}", path.display())))?;
        Ok(shop)
    }

    /// Writes a workshop atomically (temporary file, fsync, rename).
    ///
    /// # Errors
    /// `BadId` or `Io`; the old file stays intact then.
    pub fn save(&self, shop: &Workshop) -> Result<(), StoreError> {
        let path = self.path(&shop.workshop_id)?;
        std::fs::create_dir_all(&self.folder)
            .map_err(|e| StoreError::Io(format!("{}: {e}", self.folder.display())))?;
        let text = toml::to_string_pretty(shop).map_err(|e| StoreError::Io(e.to_string()))?;
        bench_config::ini_io::write_ini_atomic(&path, &text).map_err(StoreError::Io)
    }

    /// Creates the starter workshop under a new id.
    ///
    /// # Errors
    /// `Exists`, `BadId` or `Io`.
    pub fn create_starter(&self, id: &WorkshopId) -> Result<Workshop, StoreError> {
        if self.path(id)?.exists() {
            return Err(StoreError::Exists(id.clone()));
        }
        let shop = Workshop::starter(id.clone());
        self.save(&shop)?;
        Ok(shop)
    }

    /// Deletes a workshop file.
    ///
    /// # Errors
    /// `NotFound`, `BadId` or `Io`.
    pub fn delete(&self, id: &WorkshopId) -> Result<(), StoreError> {
        let path = self.path(id)?;
        std::fs::remove_file(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                StoreError::NotFound(id.clone())
            } else {
                StoreError::Io(format!("{}: {e}", path.display()))
            }
        })
    }
}
