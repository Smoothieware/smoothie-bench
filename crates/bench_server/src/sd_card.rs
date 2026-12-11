//! File access inside a board's SD folder (spec 06 section 6.6.4): relative `/`-separated paths, no symlink is
//! followed, writes are atomic. The firmware may change the same files at any time; the last writer wins.
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Longest component in bytes.
const MAX_COMPONENT: usize = 255;

/// Failures of a card operation.
#[derive(Debug, thiserror::Error)]
pub enum CardError {
    /// The path breaks the rules.
    #[error("invalid SD path: {0}")]
    PathInvalid(String),
    /// Nothing there.
    #[error("{0:?} is not on the card")]
    NotFound(String),
    /// A folder still has entries.
    #[error("{0:?} is not empty")]
    NotEmpty(String),
    /// A file is where a folder is needed, or the reverse.
    #[error("{0:?} exists with another kind")]
    WrongKind(String),
    /// A file problem.
    #[error("{0}")]
    Io(String),
}

/// One directory entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardEntry {
    /// Name.
    pub name: String,
    /// Path from the card root.
    pub path: String,
    /// Folder.
    pub is_directory: bool,
    /// File size (0 for folders).
    pub size_bytes: u64,
    /// Last change.
    pub modified_at: SystemTime,
}

/// The SD folder of one board.
#[derive(Debug, Clone)]
pub struct Card {
    root: PathBuf,
}

fn io_error(path: &str) -> impl Fn(io::Error) -> CardError + '_ {
    move |e| match e.kind() {
        io::ErrorKind::NotFound => CardError::NotFound(path.into()),
        io::ErrorKind::DirectoryNotEmpty => CardError::NotEmpty(path.into()),
        _ => CardError::Io(format!("{path}: {e}")),
    }
}

impl Card {
    /// The card stored in `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The host path of `path` (`""`: the root), after checking every existing component is not a symlink.
    fn resolve(&self, path: &str) -> Result<PathBuf, CardError> {
        let invalid = |why: &str| CardError::PathInvalid(format!("{path:?} {why}"));
        let mut host = self.root.clone();
        if path.is_empty() {
            return Ok(host);
        }
        for component in path.split('/') {
            if component.is_empty() || component == "." || component == ".." {
                return Err(invalid("has an empty, . or .. component"));
            }
            if component.len() > MAX_COMPONENT || component.contains(['\0', '\\']) {
                return Err(invalid("has a component that is too long or has a forbidden character"));
            }
            host.push(component);
            match std::fs::symlink_metadata(&host) {
                Ok(meta) if meta.file_type().is_symlink() => return Err(invalid("passes a symbolic link")),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) if e.kind() == io::ErrorKind::NotADirectory => {
                    return Err(CardError::WrongKind(path.into()))
                }
                Err(e) => return Err(io_error(path)(e)),
            }
        }
        Ok(host)
    }

    /// The entries of folder `path`: folders first, then by name. Symbolic links are left out.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn list(&self, path: &str) -> Result<Vec<CardEntry>, CardError> {
        let folder = self.resolve(path)?;
        if !path.is_empty() && !folder.is_dir() && folder.exists() {
            return Err(CardError::WrongKind(path.into()));
        }
        let mut entries = Vec::new();
        for item in std::fs::read_dir(&folder).map_err(io_error(path))? {
            let item = item.map_err(io_error(path))?;
            let meta = item.metadata().map_err(io_error(path))?;
            let Ok(name) = item.file_name().into_string() else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            let full = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
            entries.push(CardEntry {
                name,
                path: full,
                is_directory: meta.is_dir(),
                size_bytes: if meta.is_dir() { 0 } else { meta.len() },
                modified_at: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
        entries.sort_by(|a, b| b.is_directory.cmp(&a.is_directory).then_with(|| a.name.cmp(&b.name)));
        Ok(entries)
    }

    /// The content of file `path`.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn read(&self, path: &str) -> Result<Vec<u8>, CardError> {
        let file = self.resolve(path)?;
        if file.is_dir() {
            return Err(CardError::WrongKind(path.into()));
        }
        std::fs::read(file).map_err(io_error(path))
    }

    /// Replaces file `path` atomically, creating missing folders.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn write(&self, path: &str, bytes: &[u8]) -> Result<(), CardError> {
        let file = self.resolve(path)?;
        if path.is_empty() || file.is_dir() {
            return Err(CardError::WrongKind(path.into()));
        }
        let parent = file.parent().unwrap_or(&self.root);
        std::fs::create_dir_all(parent).map_err(io_error(path))?;
        let temporary = parent.join(format!(".bench-write-{}", std::process::id()));
        // A leftover (or planted) entry of that name is removed, never written through.
        let _ = std::fs::remove_file(&temporary);
        let result = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .and_then(|mut out| io::Write::write_all(&mut out, bytes).and_then(|()| out.sync_all()))
            .and_then(|()| std::fs::rename(&temporary, &file));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result.map_err(io_error(path))
    }

    /// Creates folder `path` and its parents.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn make_directory(&self, path: &str) -> Result<(), CardError> {
        let folder = self.resolve(path)?;
        if path.is_empty() || (folder.exists() && !folder.is_dir()) {
            return Err(CardError::WrongKind(path.into()));
        }
        std::fs::create_dir_all(folder).map_err(io_error(path))
    }

    /// Deletes a file or an empty folder.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn delete(&self, path: &str) -> Result<(), CardError> {
        if path.is_empty() {
            return Err(CardError::PathInvalid("the root cannot be deleted".into()));
        }
        let target = self.resolve(path)?;
        let meta = std::fs::symlink_metadata(&target).map_err(io_error(path))?;
        let removed =
            if meta.is_dir() { std::fs::remove_dir(&target) } else { std::fs::remove_file(&target) };
        removed.map_err(io_error(path))
    }

    /// The entry of `path`.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn entry(&self, path: &str) -> Result<CardEntry, CardError> {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        self.list(parent)?
            .into_iter()
            .find(|e| e.name == name)
            .ok_or_else(|| CardError::NotFound(path.into()))
    }

    /// File bytes on the card, each file rounded up to 4 KiB.
    ///
    /// # Errors
    /// [`CardError`].
    pub fn used_bytes(&self) -> Result<u64, CardError> {
        let mut folders = vec![String::new()];
        let mut total = 0;
        while let Some(folder) = folders.pop() {
            for entry in self.list(&folder)? {
                if entry.is_directory {
                    folders.push(entry.path);
                } else {
                    total += entry.size_bytes.div_ceil(4096) * 4096;
                }
            }
        }
        Ok(total)
    }

    /// The card root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}
