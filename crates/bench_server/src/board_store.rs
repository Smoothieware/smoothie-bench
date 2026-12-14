//! The stored board definitions (`fleet/<board_id>/board.toml`, spec 13 section 13.4).
use bench_config::smoothie::{hex, sha256};
use bench_config::BoardDefinition;
use bench_types::BoardId;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Failures of the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// No such board.
    #[error("no board {0:?}")]
    NotFound(String),
    /// The id is taken.
    #[error("board {0:?} exists")]
    Exists(String),
    /// All 256 ids are taken.
    #[error("at most 256 boards")]
    Full,
    /// A file problem.
    #[error("{0}")]
    Io(String),
}

fn io_at(path: &Path) -> impl Fn(io::Error) -> StoreError + '_ {
    move |e| StoreError::Io(format!("{}: {e}", path.display()))
}

/// The tag of a definition: the hash of its canonical TOML.
///
/// # Errors
/// The definition cannot be serialised.
pub fn etag(definition: &BoardDefinition) -> Result<String, StoreError> {
    let text = definition.to_toml().map_err(StoreError::Io)?;
    Ok(format!("sha256:{}", hex(&sha256(text.as_bytes()))))
}

/// The boards below one data folder; changes take [`BoardStore::lock`].
#[derive(Debug)]
pub struct BoardStore {
    fleet: PathBuf,
    lock: Mutex<()>,
}

impl BoardStore {
    /// The store of `data_dir`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self { fleet: data_dir.join("fleet"), lock: Mutex::new(()) }
    }

    /// Held across a read, check and write.
    pub fn lock(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The folder of `board`.
    #[must_use]
    pub fn folder(&self, board: &BoardId) -> PathBuf {
        self.fleet.join(board.as_str())
    }

    /// One definition.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] or a file problem.
    pub fn read(&self, board: &BoardId) -> Result<BoardDefinition, StoreError> {
        let path = self.folder(board).join("board.toml");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(StoreError::NotFound(board.as_str().into()))
            }
            Err(e) => return Err(io_at(&path)(e)),
        };
        BoardDefinition::from_toml(&text).map_err(|e| StoreError::Io(format!("{}: {e}", path.display())))
    }

    /// Every board, in id order.
    ///
    /// # Errors
    /// A file problem.
    pub fn list(&self) -> Result<Vec<BoardDefinition>, StoreError> {
        let mut boards = Vec::new();
        for index in 0..=u8::MAX {
            let id = BoardId::from_index(index);
            // A board being written or moved by another request can fail one read; a second read settles it.
            let read = match self.read(&id) {
                Err(StoreError::Io(_)) => self.read(&id),
                other => other,
            };
            match read {
                Ok(board) => boards.push(board),
                Err(StoreError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(boards)
    }

    /// The lowest id without a folder.
    ///
    /// # Errors
    /// [`StoreError::Full`].
    pub fn free_id(&self) -> Result<BoardId, StoreError> {
        (0..=u8::MAX).map(BoardId::from_index).find(|id| !self.folder(id).exists()).ok_or(StoreError::Full)
    }

    /// Writes `board.toml` atomically, creating the owner-only board and card folders.
    ///
    /// # Errors
    /// A file problem.
    pub fn write(&self, definition: &BoardDefinition) -> Result<(), StoreError> {
        use std::os::unix::fs::DirBuilderExt;
        let folder = self.folder(&definition.board_id);
        let card = folder.join("sd");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&card).map_err(io_at(&card))?;
        let text = definition.to_toml().map_err(StoreError::Io)?;
        let path = folder.join("board.toml");
        let temporary = folder.join("board.toml.tmp");
        std::fs::write(&temporary, text).map_err(io_at(&temporary))?;
        std::fs::rename(&temporary, &path).map_err(io_at(&path))
    }

    /// Removes the board: its folder moves to `fleet/removed/<id>-<stamp>/`, or is deleted when `purge`.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] or a file problem.
    pub fn remove(&self, board: &BoardId, purge: bool, stamp: &str) -> Result<(), StoreError> {
        self.read(board)?;
        let folder = self.folder(board);
        if purge {
            return std::fs::remove_dir_all(&folder).map_err(io_at(&folder));
        }
        let removed = self.fleet.join("removed");
        std::fs::create_dir_all(&removed).map_err(io_at(&removed))?;
        let mut target = removed.join(format!("{}-{stamp}", board.as_str()));
        let mut next = 1;
        while target.exists() {
            next += 1;
            target = removed.join(format!("{}-{stamp}-{next}", board.as_str()));
        }
        std::fs::rename(&folder, &target).map_err(io_at(&target))
    }
}
