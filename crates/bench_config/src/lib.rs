//! Board configuration files (`smoothie`: `config.ini` reader and writer with the firmware's semantics, typed
//! layer, module-support policy, generators, file I/O with backups; `check`: the compatibility checker core;
//! plan 03 step 3.2b), first-boot generation (plan 13 AB-12); machine definitions, their validation, TOML
//! files and templates (plan 03 steps 3.1 and 3.2).
pub mod board;
pub mod board_api;
pub mod check;
pub mod config_import;
pub mod definition;
pub mod delta_workspace;
pub mod diff;
pub mod finding;
pub mod first_boot;
pub mod footprint;
pub mod ini_io;
pub mod machine_api;
pub mod machine_schema;
pub mod machine_templates;
pub mod package;
pub mod pin_syntax;
pub mod rack_upgrade;
mod rotary_delta;
pub mod simulation_ini;
pub mod slot_layout;
pub mod smoothie;
pub mod toml_io;
pub mod tool_library;
pub mod validate;

pub use board::{BoardDefinition, PortMap, PortRedirect, SdBacking, SimulatorSetup};
pub use definition::{Controller, KinematicTreeDefinition, MachineDefinition, CURRENT_SCHEMA_VERSION};
pub use finding::{DefinitionFinding, DefinitionValidation, FindingSeverity};
pub use machine_templates::{machine_template, MachineTemplate, MACHINE_TEMPLATES};
pub use toml_io::{load_definition, parse_definition, save_definition, to_toml, DefinitionIoError};
pub use tool_library::{ToolDefinition, ToolLibrary};
pub use validate::{check_declared_actuators, check_meshes, validate};
