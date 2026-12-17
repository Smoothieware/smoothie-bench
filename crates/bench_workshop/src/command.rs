//! Commands the workshop accepts (plan 20 section 20.7), as one atomic batch.
use crate::model::{
    HeightMode, Hold, ItemId, ItemState, LinkMode, Location, OrderLine, SlotId, WorkbenchSpec,
    WorkshopSettings,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The kind of a wizard design, which decides what fits on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum DesignFamily {
    /// A mill or router.
    Mill,
    /// A filament printer.
    Printer,
    /// A laser engraver or cutter.
    Laser,
    /// A pen plotter or cutter.
    Plotter,
    /// A pick and place machine.
    Pnp,
}

/// Where a new slot goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SlotSide {
    /// Before the first slot.
    Left,
    /// After the last slot.
    Right,
}

/// One change to the workshop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/", rename = "WorkshopCommand")]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// Adds an empty bench at one end of the row.
    AddSlot {
        /// The end.
        side: SlotSide,
        /// The bench; the standard bench when absent.
        spec: Option<WorkbenchSpec>,
    },
    /// Removes an empty slot.
    RemoveSlot {
        /// The slot.
        slot_id: SlotId,
    },
    /// Swaps a slot with its neighbour on one side; the items on it go with it.
    MoveSlot {
        /// The slot.
        slot_id: SlotId,
        /// The direction.
        side: SlotSide,
    },
    /// Renames a slot.
    RenameSlot {
        /// The slot.
        slot_id: SlotId,
        /// New label.
        label: String,
    },
    /// Moves an item to a validated place.
    MoveItem {
        /// The item.
        item_id: ItemId,
        /// The target.
        to: Location,
    },
    /// Moves independent bench roots together against final occupancy.
    MoveFormation {
        /// Each root, its expected source, and its final surface location.
        roots: Vec<(ItemId, Location, Location)>,
    },
    /// Sends an item to the trash.
    DeleteItem {
        /// The item.
        item_id: ItemId,
    },
    /// Takes an item out of the trash, back to where it was.
    RestoreItem {
        /// The item.
        item_id: ItemId,
    },
    /// Renames an item.
    RenameItem {
        /// The item.
        item_id: ItemId,
        /// New name.
        name: String,
    },
    /// Sets the look of a name plate: its panel, lettering stencil and pen (short lowercase words).
    SetPlateLook {
        /// The plate.
        item_id: ItemId,
        /// Panel id.
        panel: String,
        /// Stencil id.
        stencil: String,
        /// Pen id.
        pen: String,
    },
    /// Switches an item's power. Has physical effects and cannot be undone.
    SetPower {
        /// The item.
        item_id: ItemId,
        /// New state.
        on: bool,
    },
    /// Orders catalogue items; a sealed parcel appears on the bench.
    PlaceOrder {
        /// The basket.
        lines: Vec<OrderLine>,
        /// The bench that receives the parcel; the first one when absent.
        slot_id: Option<SlotId>,
    },
    /// Puts the loose things on a bench away on its pegboard or in its drawers; what has no free place stays.
    SortIntoStorage {
        /// The bench.
        slot_id: SlotId,
    },
    /// Orders a machine designed in the wizard: it arrives in a parcel and keeps its existing definition.
    OrderDesign {
        /// The machine definition.
        machine_id: String,
        /// Its name.
        name: String,
        /// Which kind of machine it is.
        family: DesignFamily,
        /// Width, depth and height of the machine in millimetres.
        footprint_mm: [f64; 3],
        /// The bench to deliver to; the first one when absent.
        slot_id: Option<SlotId>,
    },
    /// Opens a parcel; its contents are scattered on the bench.
    UnpackParcel {
        /// The parcel.
        item_id: ItemId,
    },
    /// Records the machine and boards created for a machine item (server use).
    AttachMachine {
        /// The machine item.
        item_id: ItemId,
        /// Machine definition id.
        machine_id: String,
        /// Boards.
        board_ids: Vec<String>,
    },
    /// Replaces the shared shop basket (every line must be a catalogue entry that is for sale).
    SetBasket {
        /// The new basket.
        lines: Vec<OrderLine>,
    },
    /// Replaces the saved wishlist (catalogue ids).
    SetWishlist {
        /// The ids.
        ids: Vec<String>,
    },
    /// Replaces the workshop settings.
    SetSettings {
        /// The settings.
        settings: WorkshopSettings,
    },
    /// Turns an item standing on a surface or in a drawer to a new heading.
    RotateItem {
        /// The item.
        item_id: ItemId,
        /// Heading in degrees, -180 to 180.
        yaw_deg: f64,
    },
    /// Links a computer or pendant to the machine it controls (nearest, or pinned to one machine).
    LinkDevice {
        /// The computer or pendant.
        device: ItemId,
        /// The machine, required when pinned.
        target: Option<ItemId>,
        /// How the machine is chosen.
        mode: LinkMode,
    },
    /// Removes a device's link (it goes back to the nearest machine).
    UnlinkDevice {
        /// The computer or pendant.
        device: ItemId,
    },
    /// Changes the table under a standalone machine: automatic (recomputed) or manual (a typed height and profile).
    EditStand {
        /// The table slot.
        slot_id: SlotId,
        /// Automatic or manual.
        mode: HeightMode,
        /// Top height above the floor in millimetres (manual only).
        top_height_mm: Option<f64>,
        /// Profile side in millimetres (manual only; the current one when absent).
        profile_mm: Option<u32>,
    },
    /// Takes an item off a machine and puts it on a free place near it (the floor when nothing is free).
    TakeOff {
        /// The item fitted to the machine.
        item_id: ItemId,
    },
    /// Puts a finished print on a bench beside the printer as a new part item.
    AddPrint {
        /// The printer it came off.
        machine: ItemId,
        /// Box around the printed material, millimetres.
        size_mm: [f64; 3],
        /// Corner of that box on the build plate, millimetres.
        corner_mm: [f64; 3],
        /// Filament material id.
        material: String,
    },
    /// Changes how a workpiece on a machine's work area is held.
    SetHold {
        /// The workpiece.
        item_id: ItemId,
        /// The hold.
        hold: Hold,
    },
    /// Tightens or loosens a screw, nut or knob, such as the collet nut holding a cutter.
    SetTight {
        /// The item held by it.
        item_id: ItemId,
        /// Whether it is tight.
        tight: bool,
    },
    /// Fills a coolant tank from an owned bottle of coolant concentrate.
    FillCoolant {
        /// The tank.
        item_id: ItemId,
    },
    /// Remembers where an item lies now as its home, or forgets it.
    PinHome {
        /// The item.
        item_id: ItemId,
        /// True to pin, false to forget.
        is_pinned: bool,
    },
    /// Puts one item away: home when pinned and free, else wall or drawer.
    PutAway {
        /// The item.
        item_id: ItemId,
    },
    /// Packs everything in one drawer again, row by row, so the free space is in one piece.
    ArrangeDrawer {
        /// The bench.
        slot_id: SlotId,
        /// The drawer, counted from the top.
        drawer: u8,
    },
    /// Carries one item from drawer to bench top to wall, or back.
    ShiftArea {
        /// The item.
        item_id: ItemId,
        /// Towards the wall rather than towards the drawers.
        is_up: bool,
    },
    /// Shifts or turns a workpiece lying on a work area.
    NudgeOnTable {
        /// The workpiece.
        item_id: ItemId,
        /// What to add to its placement.
        step: crate::table_place::TablePlacement,
    },
    /// Sets a wireless device's battery level: draining in use, or a fresh battery. Not part of undo.
    SetBattery {
        /// The device.
        item_id: ItemId,
        /// Charge, zero to one.
        level: f64,
    },
    /// Replaces an item's state wholesale (server use).
    SetItemState {
        /// The item.
        item_id: ItemId,
        /// New state.
        state: ItemState,
    },
}

impl Command {
    /// Whether the command has physical effects beyond workshop bookkeeping, so it clears the undo journal.
    #[must_use]
    pub fn is_physical(&self) -> bool {
        matches!(self, Self::SetPower { .. } | Self::AttachMachine { .. } | Self::AddPrint { .. })
    }
}

/// A client request: an id for idempotency and one or more commands applied atomically.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CommandBatch {
    /// Client-chosen id; repeating it returns the first result.
    pub command_id: String,
    /// The commands, applied in order, all or nothing.
    pub commands: Vec<Command>,
}

/// The reply to an accepted batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CommandOutcome {
    /// Revision after the batch.
    #[ts(type = "number")]
    pub revision: u64,
    /// Items created or changed.
    pub changed: Vec<ItemId>,
}
