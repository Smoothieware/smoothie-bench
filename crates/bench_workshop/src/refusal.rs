//! Stable refusal codes (plan 20 section 20.4). A refusal changes nothing.
use crate::model::ItemId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Why a command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum RefusalCode {
    /// `If-Match` revision is stale.
    #[serde(rename = "workshop.revision_conflict")]
    RevisionConflict,
    /// An item, slot or order does not exist.
    #[serde(rename = "workshop.unknown_id")]
    UnknownId,
    /// The entry cannot go to that kind of place.
    #[serde(rename = "workshop.location_not_allowed")]
    LocationNotAllowed,
    /// Footprint outside the surface or overlapping.
    #[serde(rename = "workshop.no_room")]
    NoRoom,
    /// Pegboard cells occupied.
    #[serde(rename = "workshop.wall_cells_taken")]
    WallCellsTaken,
    /// The hanger cannot carry the mass.
    #[serde(rename = "workshop.wall_overload")]
    WallOverload,
    /// Item larger than the drawer.
    #[serde(rename = "workshop.drawer_too_small")]
    DrawerTooSmall,
    /// Drawer mass limit.
    #[serde(rename = "workshop.drawer_overload")]
    DrawerOverload,
    /// Machine needs a standalone place.
    #[serde(rename = "workshop.too_big_for_bench")]
    TooBigForBench,
    /// Removing a slot that holds things.
    #[serde(rename = "workshop.slot_not_empty")]
    SlotNotEmpty,
    /// The machine must be powered off.
    #[serde(rename = "workshop.machine_powered")]
    MachinePowered,
    /// A wired pendant's cable does not reach the machine.
    #[serde(rename = "workshop.cable_too_short")]
    CableTooShort,
    /// The command has no effect on this item.
    #[serde(rename = "workshop.invalid_command")]
    InvalidCommand,
    /// Command had physical effects and cannot be undone.
    #[serde(rename = "workshop.not_undoable")]
    NotUndoable,
}

impl RefusalCode {
    /// The stable wire name, for example `workshop.no_room`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RevisionConflict => "workshop.revision_conflict",
            Self::UnknownId => "workshop.unknown_id",
            Self::LocationNotAllowed => "workshop.location_not_allowed",
            Self::NoRoom => "workshop.no_room",
            Self::WallCellsTaken => "workshop.wall_cells_taken",
            Self::WallOverload => "workshop.wall_overload",
            Self::DrawerTooSmall => "workshop.drawer_too_small",
            Self::DrawerOverload => "workshop.drawer_overload",
            Self::TooBigForBench => "workshop.too_big_for_bench",
            Self::SlotNotEmpty => "workshop.slot_not_empty",
            Self::MachinePowered => "workshop.machine_powered",
            Self::CableTooShort => "workshop.cable_too_short",
            Self::InvalidCommand => "workshop.invalid_command",
            Self::NotUndoable => "workshop.not_undoable",
        }
    }
}

/// A refusal reply: code, a sentence, and the ids involved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, thiserror::Error)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[error("{code:?}: {message}")]
pub struct Refusal {
    /// Stable code.
    pub code: RefusalCode,
    /// Human sentence.
    pub message: String,
    /// Offending items.
    pub item_ids: Vec<ItemId>,
}

impl Refusal {
    /// A refusal with no item ids.
    #[must_use]
    pub fn new(code: RefusalCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), item_ids: Vec::new() }
    }

    /// Adds the offending items.
    #[must_use]
    pub fn with_items(mut self, ids: impl IntoIterator<Item = ItemId>) -> Self {
        self.item_ids.extend(ids);
        self
    }
}
