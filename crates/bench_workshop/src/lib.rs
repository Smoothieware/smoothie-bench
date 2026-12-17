//! The virtual workshop (plan 20): server-side state of benches, items, orders and their rules.
//!
//! Pure domain logic plus a file store. No machine behaviour lives here: machines, boards and workpieces are
//! owned by the rest of the bench, and the workshop only records which item stands where.
pub mod arrange;
pub mod catalogue;
pub mod command;
pub mod engine;
pub mod gravity;
pub mod invariants;
pub mod model;
pub mod packing;
pub mod plates;
pub mod put_away;
pub mod refusal;
pub mod repair;
pub mod rules;
pub mod settings;
pub mod stand;
pub mod store;
pub mod table_place;

pub use command::{Command, CommandBatch, CommandOutcome};
pub use engine::WorkshopEngine;
pub use model::Workshop;
pub use refusal::{Refusal, RefusalCode};
