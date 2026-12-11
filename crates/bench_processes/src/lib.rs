//! Machine processes (spec 05): milling (M3) and FDM extrusion (M4), plus the supervised helper processes of plan 13 AB-15.
pub mod dispatcher;
pub mod fdm;
pub mod laser;
pub mod managed;
pub mod mill;
pub mod plotter;
pub mod probe_exact;
pub mod process;
pub mod spindle;
pub mod tools;
pub mod warnings;

pub use dispatcher::{Dispatcher, SegmentResult};
pub use fdm::{ExtrusionParams, ExtrusionProcess, ExtrusionStats};
pub use laser::{LaserParams, LaserProcess, LaserResponse};
pub use mill::{MillParams, MillProcess, MillStats};
pub use plotter::{PlotProcess, PlotStats};
pub use process::{EditToken, PendingEdit, Process, ProcessOutput, WorkpieceQuery};
pub use tools::{ToolDefinition, ToolLibrary, ToolShape};
