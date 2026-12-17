//! One board's folder, files and machine definition, as the file and compatibility routes see them.
use super::board_files::write_failure;
use super::definitions::library_error;
use super::error::ApiError;
use super::Shared;
use crate::board_watch::hashes;
use crate::definition_library::Stored;
use axum::http::StatusCode;
use bench_config::check::{check_compatibility, BoardInputs, CompatibilityReport, ConfigInput};
use bench_config::check::{Declarations, DeclaredActuator};
use bench_config::smoothie::{
    hex, read_board_files, sha256, write_board_file, BoardFile, BoardFolder, ConfigDocument, ConfigEdit,
    FileState, WriteContext, WriteReason,
};
use bench_config::{BoardDefinition, MachineDefinition};
use bench_types::BoardId;

/// The two files the bench writes.
pub(super) const FILES: [BoardFile; 2] = [BoardFile::ConfigIni, BoardFile::SimulationIni];

/// A stored board.
pub(super) struct BoardAccess<'a> {
    state: &'a Shared,
    /// The board.
    pub board: BoardId,
    /// Its folders.
    pub folder: BoardFolder,
}

impl<'a> BoardAccess<'a> {
    /// `400 invalid_id` or `404 board_not_found`.
    pub fn open(state: &'a Shared, board_id: &str) -> Result<Self, ApiError> {
        let board = BoardId::parse(board_id).ok_or_else(|| ApiError::invalid_id(board_id))?;
        let fleet = state.config.data_dir.join("fleet");
        if !fleet.join(board.as_str()).is_dir() {
            return Err(ApiError::not_found("board_not_found", format!("no board {board_id:?}")));
        }
        let folder = BoardFolder::in_fleet(&fleet, &board);
        Ok(Self { state, board, folder })
    }

    /// The stored definition of the board's machine (`board.toml`).
    pub fn definition(&self) -> Result<Stored, ApiError> {
        let path = self.state.config.data_dir.join("fleet").join(self.board.as_str()).join("board.toml");
        let board = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| BoardDefinition::from_toml(&text))
            .map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))?;
        self.state.library.read(board.machine_id.as_str()).map_err(library_error)
    }

    /// The bytes of `file` (`None`: absent).
    pub fn bytes(&self, file: BoardFile) -> Result<Option<Vec<u8>>, ApiError> {
        let path = self.folder.path(file);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ApiError::internal(format!("{}: {e}", path.display()))),
        }
    }

    /// `sha256:<hex>` of `file`.
    pub fn etag(&self, file: BoardFile) -> Result<Option<String>, ApiError> {
        Ok(self.bytes(file)?.map(|bytes| format!("sha256:{}", hex(&sha256(&bytes)))))
    }

    /// The hash of `file` when `base_etag` still names it, else `412 stale_config`.
    pub fn checked_base(
        &self,
        file: BoardFile,
        base_etag: Option<&str>,
    ) -> Result<Option<[u8; 32]>, ApiError> {
        // One read: the etag and the returned hash describe the same bytes.
        let bytes = self.bytes(file)?;
        let current = bytes.as_deref().map(|bytes| format!("sha256:{}", hex(&sha256(bytes))));
        if current.as_deref() != base_etag {
            return Err(ApiError::new(
                StatusCode::PRECONDITION_FAILED,
                "stale_config",
                format!("{} changed on disk", file.file_name()),
            )
            .with_details(serde_json::json!({ "current_etag": current })));
        }
        Ok(bytes.map(|bytes| sha256(&bytes)))
    }

    /// Writes `content` with a backup.
    pub fn write(
        &self,
        file: BoardFile,
        base_etag: Option<&str>,
        content: &[u8],
        reason: WriteReason,
        edits: &[ConfigEdit],
    ) -> Result<(), ApiError> {
        let base = self.checked_base(file, base_etag)?;
        write_board_file(&self.folder, file, base, content, reason, edits, WriteContext::now())
            .map_err(write_failure)?;
        self.state.checked_files.accept(self.board.index(), hashes(&self.folder));
        Ok(())
    }

    /// The check of the stored files, with an unsaved definition or config text in their place.
    pub fn report(
        &self,
        definition: Option<&MachineDefinition>,
        config_text: Option<&str>,
    ) -> Result<CompatibilityReport, ApiError> {
        let stored;
        let definition = if let Some(definition) = definition {
            definition
        } else {
            stored = self.definition()?.definition;
            &stored
        };
        let files = read_board_files(&self.folder);
        let unsaved = config_text.map(|text| ConfigDocument::parse(text.as_bytes()));
        let config = match (&unsaved, &files.config) {
            (Some(document), _) | (None, FileState::Present { document, .. }) => {
                ConfigInput::Present(document)
            }
            (None, FileState::Missing) => ConfigInput::Missing,
            (None, FileState::Unreadable(message)) => ConfigInput::Unreadable(message),
        };
        let declared = self.state.runtime.declarations(&self.board).map(|view| Declarations {
            actuators: view
                .actuators
                .iter()
                .map(|a| DeclaredActuator { index: a.actuator, steps_per_mm: a.steps_per_mm })
                .collect(),
        });
        let inputs = BoardInputs {
            board_id: &self.board,
            config,
            card_empty: files.card_empty,
            simulation: files.simulation.document(),
            config_override: files.config_override.as_deref(),
            declared: declared.as_ref(),
            booted_hashes: self.state.runtime.booted_hashes(&self.board),
        };
        let mut report = check_compatibility(definition, &[inputs]);
        // An unsaved text is not what is on disk: it says nothing about changes there.
        if config_text.is_none() {
            for file in self.state.checked_files.checked(self.board.index(), hashes(&self.folder)) {
                report.add_file_changed(&self.board, file);
            }
        }
        crate::acknowledgements::apply(&self.dir(), &mut report)
            .map_err(|e| ApiError::internal(format!("acknowledgements: {e}")))?;
        Ok(report)
    }

    /// False when `file` changed after the running firmware started (true for a stopped board).
    pub fn is_loaded(&self, file: BoardFile) -> Result<bool, ApiError> {
        let Some(booted) = self.state.runtime.booted_hashes(&self.board) else { return Ok(true) };
        let booted = match file {
            BoardFile::ConfigIni => booted.config,
            BoardFile::SimulationIni => booted.simulation,
        };
        Ok(self.bytes(file)?.map(|bytes| sha256(&bytes)) == booted)
    }

    /// The board's folder in the fleet.
    pub fn dir(&self) -> std::path::PathBuf {
        self.state.config.data_dir.join("fleet").join(self.board.as_str())
    }
}
