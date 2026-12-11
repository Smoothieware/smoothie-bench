//! Main process library: API, supervision glue and logging sinks for the board fleet.

mod acknowledgements;
pub mod board_store;
pub mod board_watch;
pub mod bridge;
pub mod definition_bundle;
pub mod definition_library;
pub mod firmware_status;
pub mod http;
pub mod live;
pub mod live_board;
pub mod metrics;
mod probe_summary;
pub mod process_sampler;
pub mod recording_store;
pub mod runtime;
pub mod sd_card;
pub mod settings;
pub mod simulators;
mod state_history;
pub mod supervise;
pub mod terminal_log;
pub mod tiles;
pub mod user_materials;
pub mod user_templates;
pub mod user_tools;
pub mod workshops;

/// Product version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
