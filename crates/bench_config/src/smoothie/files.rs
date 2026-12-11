//! Board files on disk (spec 08 8.2): reading with hashes, and the atomic write with backup of 8.2.1 that every
//! bench write goes through (hash check, `<name>.bak-YYYYMMDD-HHMMSS` backup, temporary file, `fsync`, rename,
//! folder `fsync`, history line, pruning beyond the 10 newest bench-made backups, restore).
use super::reader::{hex, sha256, ConfigDocument};
use super::simulation::SimulationDocument;
use super::writer::ConfigEdit;
use bench_types::BoardId;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Bench-made backups kept per file.
pub const KEPT_BACKUPS: usize = 10;

/// Name of the history file in the board's `state` folder.
pub const HISTORY_FILE: &str = "config-history.jsonl";

/// A board file the bench writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardFile {
    /// `config.ini`.
    ConfigIni,
    /// `simulation.ini`.
    SimulationIni,
}

impl BoardFile {
    /// The file name in the SD folder.
    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            Self::ConfigIni => "config.ini",
            Self::SimulationIni => "simulation.ini",
        }
    }
}

/// Why the bench writes a board file (history line `reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteReason {
    /// A confirmed apply-fix.
    ApplyFix,
    /// The generator.
    Generate,
    /// A backup restore.
    Restore,
    /// The bench UI editor.
    Editor,
}

/// The folders of one board: `fleet/<board_id>/sd` and `fleet/<board_id>/state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardFolder {
    /// SD folder holding `config.ini`, `simulation.ini`, `config-override`.
    pub sd: PathBuf,
    /// State folder holding the history file.
    pub state: PathBuf,
}

impl BoardFolder {
    /// The folders of `board` under the fleet root.
    #[must_use]
    pub fn in_fleet(fleet_root: &Path, board: &BoardId) -> Self {
        let base = fleet_root.join(board.as_str());
        Self { sd: base.join("sd"), state: base.join("state") }
    }

    /// Path of `file`.
    #[must_use]
    pub fn path(&self, file: BoardFile) -> PathBuf {
        self.sd.join(file.file_name())
    }
}

/// What reading one file found.
#[derive(Debug, Clone, PartialEq)]
pub enum FileState<T> {
    /// The file does not exist.
    Missing,
    /// The file exists but cannot be read (message).
    Unreadable(String),
    /// The parsed file and the sha256 of its bytes.
    Present {
        /// The parsed document.
        document: T,
        /// sha256 of the bytes.
        hash: [u8; 32],
    },
}

impl<T> FileState<T> {
    /// The document when present.
    pub fn document(&self) -> Option<&T> {
        match self {
            Self::Present { document, .. } => Some(document),
            _ => None,
        }
    }

    /// The hash when present.
    pub fn hash(&self) -> Option<[u8; 32]> {
        match self {
            Self::Present { hash, .. } => Some(*hash),
            _ => None,
        }
    }
}

/// The board files as read from disk.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardFiles {
    /// `config.ini`.
    pub config: FileState<ConfigDocument>,
    /// `simulation.ini`.
    pub simulation: FileState<SimulationDocument>,
    /// `config-override` text, when present and readable.
    pub config_override: Option<String>,
    /// The SD folder is missing or has no entries.
    pub card_empty: bool,
}

fn read_state<T>(path: &Path, parse: impl Fn(&[u8]) -> T) -> FileState<T> {
    match fs::read(path) {
        Ok(bytes) => FileState::Present { document: parse(&bytes), hash: sha256(&bytes) },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => FileState::Missing,
        Err(error) => FileState::Unreadable(format!("{}: {error}", path.display())),
    }
}

/// Creates a board folder readable by its owner only. The board start refuses any other mode, so a folder
/// left open by an earlier write is closed again.
fn private_dir(path: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

/// Reads the board's files.
#[must_use]
pub fn read_board_files(folder: &BoardFolder) -> BoardFiles {
    BoardFiles {
        config: read_state(&folder.path(BoardFile::ConfigIni), ConfigDocument::parse),
        simulation: read_state(&folder.path(BoardFile::SimulationIni), SimulationDocument::parse),
        config_override: fs::read_to_string(folder.sd.join("config-override")).ok(),
        card_empty: fs::read_dir(&folder.sd).map_or(true, |mut entries| entries.next().is_none()),
    }
}

/// Why a write was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// The file changed since the edit was computed (`412 stale_config`, spec 06 6.6.5).
    #[error("stale_config: {file} changed since the edit was computed")]
    Stale {
        /// File name.
        file: &'static str,
        /// The hash on disk now (`None`: missing).
        current_hash: Option<[u8; 32]>,
    },
    /// A file operation failed.
    #[error("{operation} {path}: {source}")]
    Io {
        /// What was being done.
        operation: &'static str,
        /// The path.
        path: PathBuf,
        /// The error.
        #[source]
        source: std::io::Error,
    },
    /// The test hook stopped the write between the backup and the rename.
    #[error("write interrupted by the crash hook before the rename")]
    Interrupted,
    /// The backup name is not a bench-made backup of this file.
    #[error("{0} is not a bench-made backup of this file")]
    NotABackup(String),
}

impl WriteError {
    /// HTTP status of the error (412 for a stale base, 400 for a bad backup name, 500 otherwise).
    #[must_use]
    pub fn status(&self) -> u16 {
        match self {
            Self::Stale { .. } => 412,
            Self::NotABackup(_) => 400,
            _ => 500,
        }
    }

    /// Stable error code (`stale_config`, `not_a_backup`, `io`).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Stale { .. } => "stale_config",
            Self::NotABackup(_) => "not_a_backup",
            _ => "io",
        }
    }
}

fn io<'a>(operation: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> WriteError + 'a {
    move |source| WriteError::Io { operation, path: path.to_owned(), source }
}

/// Clock and fault injection for a write (tests set them; production uses [`WriteContext::now`]).
#[derive(Debug, Clone, Copy)]
pub struct WriteContext {
    /// The write's time (backup name and history line, UTC).
    pub time: SystemTime,
    /// Test hook: stop after the backup and the temporary file, before the rename.
    pub crash_before_rename: bool,
}

impl WriteContext {
    /// The current time, no fault.
    #[must_use]
    pub fn now() -> Self {
        Self { time: SystemTime::now(), crash_before_rename: false }
    }
}

/// What a write did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteOutcome {
    /// sha256 of the file before the write (`None`: it did not exist).
    pub old_hash: Option<String>,
    /// sha256 of the written content.
    pub new_hash: String,
    /// Backup file name (`None` when there was no previous file).
    pub backup: Option<String>,
    /// Backups deleted by pruning.
    pub pruned: Vec<String>,
    /// The history line written.
    pub history_line: String,
}

/// Civil UTC date and time of `time`: (year, month, day, hour, minute, second).
#[must_use]
pub fn utc_fields(time: SystemTime) -> (i64, u32, u32, u32, u32, u32) {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, (of_day / 3600) as u32, (of_day % 3600 / 60) as u32, (of_day % 60) as u32)
}

fn backup_stamp(time: SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc_fields(time);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

fn history_time(time: SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc_fields(time);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

/// Sort key of a bench-made backup name of `file` (`<name>.bak-YYYYMMDD-HHMMSS` with an optional `-N`
/// collision suffix), `None` for any other name.
#[must_use]
pub fn backup_key(file: BoardFile, name: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix(file.file_name())?.strip_prefix(".bak-")?;
    let (stamp, suffix) = (rest.get(..15)?, rest.get(15..)?);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !(digits(&stamp[..8]) && &stamp[8..9] == "-" && digits(&stamp[9..])) {
        return None;
    }
    let counter = if suffix.is_empty() {
        0
    } else {
        let n = suffix.strip_prefix('-').filter(|n| digits(n) && !n.starts_with('0'))?;
        n.parse().ok()?
    };
    Some((stamp.to_owned(), counter))
}

/// Bench-made backups of `file`, oldest first.
#[must_use]
pub fn list_backups(folder: &BoardFolder, file: BoardFile) -> Vec<String> {
    let mut found: Vec<((String, u32), String)> = fs::read_dir(&folder.sd)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| backup_key(file, &name).map(|key| (key, name)))
        .collect();
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

fn sync_dir(dir: &Path) -> Result<(), WriteError> {
    File::open(dir).and_then(|d| d.sync_all()).map_err(io("sync folder", dir))
}

/// Writes `content` to `file` with the procedure of spec 08 8.2.1. `base_hash` is the hash of the file the
/// content was computed from (`None`: the file was absent); any difference rejects with `stale_config`.
///
/// # Errors
/// [`WriteError::Stale`] on a hash mismatch; [`WriteError::Io`] on a file error; [`WriteError::Interrupted`]
/// from the crash hook.
pub fn write_board_file(
    folder: &BoardFolder,
    file: BoardFile,
    base_hash: Option<[u8; 32]>,
    content: &[u8],
    reason: WriteReason,
    edits: &[ConfigEdit],
    context: WriteContext,
) -> Result<WriteOutcome, WriteError> {
    let target = folder.path(file);
    let current = match fs::read(&target) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(io("read", &target)(error)),
    };
    let current_hash = current.as_deref().map(sha256);
    if current_hash != base_hash {
        return Err(WriteError::Stale { file: file.file_name(), current_hash });
    }
    private_dir(&folder.sd).map_err(io("create folder", &folder.sd))?;
    let backup = match &current {
        Some(bytes) => {
            let stamp = backup_stamp(context.time);
            let mut name = format!("{}.bak-{stamp}", file.file_name());
            let mut counter = 1;
            while folder.sd.join(&name).exists() {
                name = format!("{}.bak-{stamp}-{counter}", file.file_name());
                counter += 1;
            }
            let path = folder.sd.join(&name);
            let mut out =
                OpenOptions::new().write(true).create_new(true).open(&path).map_err(io("create", &path))?;
            out.write_all(bytes).and_then(|()| out.sync_all()).map_err(io("write", &path))?;
            Some(name)
        }
        None => None,
    };
    let temporary = folder.sd.join(format!("{}.tmp-{}", file.file_name(), std::process::id()));
    {
        let mut out = File::create(&temporary).map_err(io("create", &temporary))?;
        out.write_all(content).and_then(|()| out.sync_all()).map_err(io("write", &temporary))?;
    }
    if context.crash_before_rename {
        return Err(WriteError::Interrupted);
    }
    fs::rename(&temporary, &target).map_err(io("rename", &target))?;
    sync_dir(&folder.sd)?;
    let new_hash = hex(&sha256(content));
    let old_hash = current_hash.as_ref().map(hex);
    let history_line = serde_json::json!({
        "time": history_time(context.time),
        "file": file.file_name(),
        "old_hash": old_hash,
        "new_hash": new_hash,
        "backup": backup,
        "edits": edits,
        "reason": reason,
    })
    .to_string();
    private_dir(&folder.state).map_err(io("create folder", &folder.state))?;
    let history = folder.state.join(HISTORY_FILE);
    let mut log =
        OpenOptions::new().create(true).append(true).open(&history).map_err(io("open", &history))?;
    log.write_all(format!("{history_line}\n").as_bytes())
        .and_then(|()| log.sync_all())
        .map_err(io("append", &history))?;
    let backups = list_backups(folder, file);
    let excess = backups.len().saturating_sub(KEPT_BACKUPS);
    let mut pruned = Vec::new();
    for name in backups.into_iter().take(excess) {
        let path = folder.sd.join(&name);
        fs::remove_file(&path).map_err(io("remove", &path))?;
        pruned.push(name);
    }
    Ok(WriteOutcome { old_hash, new_hash, backup, pruned, history_line })
}

/// Restores the bench-made backup `backup_name` of `file` by writing its content through [`write_board_file`]
/// (so the restore itself is backed up).
///
/// # Errors
/// [`WriteError::NotABackup`] for a name that is not a bench-made backup of `file`; otherwise as
/// [`write_board_file`].
pub fn restore_backup(
    folder: &BoardFolder,
    file: BoardFile,
    backup_name: &str,
    base_hash: Option<[u8; 32]>,
    context: WriteContext,
) -> Result<WriteOutcome, WriteError> {
    if backup_key(file, backup_name).is_none() {
        return Err(WriteError::NotABackup(backup_name.to_owned()));
    }
    let path = folder.sd.join(backup_name);
    let content = fs::read(&path).map_err(io("read", &path))?;
    write_board_file(folder, file, base_hash, &content, WriteReason::Restore, &[], context)
}
