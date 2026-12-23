//! Shared vocabulary of smoothie-bench: time, identifiers, warnings, logging events, geometry.
//! Every type that crosses the API is defined here or in a sibling crate and exported to TypeScript with `ts-rs`.

pub mod api;
pub mod consumable;
pub mod firmware;
pub mod geometry;
pub mod ids;
pub mod inspection;
pub mod logging;
pub mod processes;
pub mod recording;
pub mod resolution;
pub mod snapshot;
pub mod system;
pub mod time;
pub mod timeline;
pub mod warning;
pub mod workpiece;
mod ws_api;

pub use geometry::Isometry3;
pub use ids::*;
pub use logging::{BenchLogger, LogEvent, LogScope, NullLogger, RecordingLogger, ScopeGuard};
pub use snapshot::{CommandError, ControlCommand, SessionState, Snapshot};
pub use time::{SimDuration, SimTime};
pub use warning::{Warning, WarningSeverity};
