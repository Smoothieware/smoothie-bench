//! SmoothieV2 board configuration files (spec 08 8.2 to 8.12, plan 03 step 3.2b): the `config.ini` reader with
//! the firmware's `ConfigReader` semantics, the lossless writer, the typed `BoardConfig`, the module-support
//! policy, the Prime pin catalogue, the generators and the board-file I/O with backups.
pub mod arm;
pub mod files;
pub mod generate;
pub mod keys;
pub mod module_policy;
pub mod pins;
pub mod reader;
pub mod simulation;
pub mod typed;
pub mod typed_modules;
pub mod writer;

pub use files::{
    backup_key, list_backups, read_board_files, restore_backup, utc_fields, write_board_file, BoardFile,
    BoardFiles, BoardFolder, FileState, WriteContext, WriteError, WriteOutcome, WriteReason,
};
pub use generate::{
    board_heaters, generate_config, generate_simulation_ini, makera_tool_slots, GenerateError,
};
pub use keys::SIMULATED_THERMAL;
pub use module_policy::{check_module_policy, ModuleFinding};
pub use pins::{
    free_pins, pin_uses, prime_catalogue, CataloguePin, ConfigPinUse, PinCapability, SmoothiePin,
};
pub use reader::{
    firmware_bool, get_bool, hex, sha256, ConfigDiagnostic, ConfigDocument, ConfigEntry, ConfigLine,
    ConfigSection, LineEnding, LineKind, Located, SectionMap, SubSectionMap,
};
pub use simulation::SimulationDocument;
pub use typed::{pin_identity, ArmSolution, BoardConfig, Valued, ACTUATOR_NAMES};
pub use writer::{apply_edits, ConfigEdit, EditError};
