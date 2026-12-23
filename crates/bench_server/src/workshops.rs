//! Server-side owner of the workshops (plan 20 section 20.7): one engine per workshop, loaded on first use and
//! saved after every accepted change.
use bench_workshop::command::{CommandBatch, CommandOutcome};
use bench_workshop::model::{Workshop, WorkshopId};
use bench_workshop::store::{StoreError, WorkshopStore};
use bench_workshop::{Refusal, WorkshopEngine};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Why a workshop request failed.
#[derive(Debug, thiserror::Error)]
pub enum WorkshopError {
    /// A rule refused the commands.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The file store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The workshops of this data directory.
#[derive(Debug)]
pub struct WorkshopService {
    store: WorkshopStore,
    parts: std::path::PathBuf,
    engines: Mutex<BTreeMap<WorkshopId, WorkshopEngine>>,
}

impl WorkshopService {
    /// A service over `data_dir/workshops`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            store: WorkshopStore::new(data_dir),
            parts: data_dir.join("workshop_parts"),
            engines: Mutex::default(),
        }
    }

    fn parts_folder(&self, id: &WorkshopId) -> std::path::PathBuf {
        self.parts.join(&id.0)
    }

    fn engines(&self) -> MutexGuard<'_, BTreeMap<WorkshopId, WorkshopEngine>> {
        self.engines.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with_engine<T>(
        &self,
        id: &WorkshopId,
        action: impl FnOnce(&mut WorkshopEngine) -> Result<T, WorkshopError>,
    ) -> Result<T, WorkshopError> {
        let mut engines = self.engines();
        if !engines.contains_key(id) {
            let engine = match self.store.load(id) {
                Ok(shop) => {
                    let mut engine = WorkshopEngine::new(shop);
                    engine.power_off_after_restart();
                    self.store.save(engine.workshop())?;
                    engine
                }
                Err(StoreError::NotFound(_)) if id.0 == "default" => {
                    WorkshopEngine::new(self.store.create_starter(id)?)
                }
                Err(error) => return Err(error.into()),
            };
            engines.insert(id.clone(), engine);
        }
        let engine = engines.get_mut(id).ok_or_else(|| StoreError::NotFound(id.clone()))?;
        action(engine)
    }

    /// Keep a failed disk write from publishing a pose, journal entry or idempotency result.
    fn mutate(
        &self,
        id: &WorkshopId,
        action: impl FnOnce(&mut WorkshopEngine) -> Result<CommandOutcome, WorkshopError>,
    ) -> Result<CommandOutcome, WorkshopError> {
        self.with_engine(id, |engine| {
            let mut candidate = engine.clone();
            let result = action(&mut candidate)?;
            // Every accepted change advances the revision. A cached reply
            // to a retried command has no new state to publish or persist.
            if candidate.workshop().revision == engine.workshop().revision {
                return Ok(result);
            }
            self.store.save(candidate.workshop())?;
            *engine = candidate;
            Ok(result)
        })
    }

    /// Ids of every stored workshop.
    ///
    /// # Errors
    /// When the folder cannot be listed.
    pub fn list(&self) -> Result<Vec<WorkshopId>, WorkshopError> {
        Ok(self.store.list()?)
    }

    /// Creates the starter workshop.
    ///
    /// # Errors
    /// When the id is taken or invalid.
    pub fn create(&self, id: &WorkshopId) -> Result<Workshop, WorkshopError> {
        let shop = self.store.create_starter(id)?;
        self.engines().insert(id.clone(), WorkshopEngine::new(shop.clone()));
        Ok(shop)
    }

    /// The current state, creating the starter when `id` is the default workshop and none exists yet.
    ///
    /// # Errors
    /// When the workshop does not exist or its file is damaged.
    pub fn get(&self, id: &WorkshopId) -> Result<Workshop, WorkshopError> {
        self.with_engine(id, |e| Ok(e.workshop().clone()))
    }

    /// A player snapshot includes history from the same revision.
    ///
    /// # Errors
    /// The workshop could not be loaded.
    pub fn snapshot(&self, id: &WorkshopId) -> Result<Workshop, WorkshopError> {
        self.with_engine(id, |engine| Ok(engine.snapshot()))
    }

    /// Deletes a workshop.
    ///
    /// # Errors
    /// When it does not exist.
    pub fn delete(&self, id: &WorkshopId) -> Result<(), WorkshopError> {
        self.store.delete(id)?;
        // Saved part shapes belong to this workshop; a new one with the same id restarts item ids.
        let _ = std::fs::remove_dir_all(self.parts_folder(id));
        self.engines().remove(id);
        Ok(())
    }

    /// Applies a batch.
    ///
    /// # Errors
    /// A refusal or a store failure.
    pub fn apply(
        &self,
        id: &WorkshopId,
        batch: &CommandBatch,
        expected: Option<u64>,
    ) -> Result<CommandOutcome, WorkshopError> {
        self.mutate(id, |e| Ok(e.apply(batch, expected)?))
    }

    /// Dry run of a batch.
    ///
    /// # Errors
    /// The refusal the batch would get.
    pub fn check(&self, id: &WorkshopId, batch: &CommandBatch) -> Result<(), WorkshopError> {
        self.with_engine(id, |e| Ok(e.check(batch)?))
    }

    /// Undoes the last batch.
    ///
    /// # Errors
    /// `NotUndoable` or a store failure.
    pub fn undo(&self, id: &WorkshopId) -> Result<CommandOutcome, WorkshopError> {
        self.undo_at(id, None)
    }

    /// Apply undo only to the journal shown to the player.
    ///
    /// # Errors
    /// A stale revision, empty journal or storage failure.
    pub fn undo_at(&self, id: &WorkshopId, expected: Option<u64>) -> Result<CommandOutcome, WorkshopError> {
        self.mutate(id, |e| {
            e.require_revision(expected)?;
            Ok(e.undo()?)
        })
    }

    /// Redoes the last undone batch.
    ///
    /// # Errors
    /// `NotUndoable` or a store failure.
    pub fn redo(&self, id: &WorkshopId) -> Result<CommandOutcome, WorkshopError> {
        self.redo_at(id, None)
    }

    /// Apply redo only to the journal shown to the player.
    ///
    /// # Errors
    /// A stale revision, empty journal or storage failure.
    pub fn redo_at(&self, id: &WorkshopId, expected: Option<u64>) -> Result<CommandOutcome, WorkshopError> {
        self.mutate(id, |e| {
            e.require_revision(expected)?;
            Ok(e.redo()?)
        })
    }
}
