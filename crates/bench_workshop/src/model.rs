//! Workshop state (plan 20 section 20.3). One `Workshop` is one file; every item has exactly one `Location`.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;
mod construction;

/// Pegboard hole pitch in millimetres (plan 20 decision: 20 mm).
pub const WALL_PITCH_MM: f64 = 20.0;
/// Grid used for drawer placement in millimetres.
pub const DRAWER_GRID_MM: f64 = 10.0;

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
        #[ts(export, export_to = "../../../shared-types/generated/")]
        #[serde(transparent)]
        pub struct $name(pub String);
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
        }
    };
}
id_type!(/// Identifies a workshop file.
    WorkshopId);
id_type!(/// Identifies a slot (bench or standalone place) in the row.
    SlotId);
id_type!(/// Identifies one item.
    ItemId);
id_type!(/// Identifies an order.
    OrderId);

/// What a slot is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    /// A workbench with a pegboard wall above and drawers below.
    Workbench(WorkbenchSpec),
    /// A machine too large for a bench, standing in the row on its own table (plan 20 section 20.4).
    MachineStand {
        /// The machine item that stands here.
        machine_item: ItemId,
        /// The table under it.
        stand: StandSpec,
    },
}

/// How the height of a machine stand is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum HeightMode {
    /// Computed so the machine's work surface meets the bench surface height.
    #[default]
    Auto,
    /// Typed by the user.
    Manual,
}

/// The table under a standalone machine: square T-slot frame with a wooden top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct StandSpec {
    /// Side of the square aluminium profile in millimetres (20 to 100 in steps of 10).
    pub profile_mm: u32,
    /// Top width, depth and thickness in millimetres.
    pub top_mm: [f64; 3],
    /// Height of the top surface above the floor in millimetres.
    pub top_height_mm: f64,
    /// Whether the height was computed or typed.
    #[serde(default)]
    pub height_mode: HeightMode,
    /// Why the height is not the ideal one, when it is clamped.
    #[serde(default)]
    pub note: Option<String>,
}

/// Size of one workbench.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkbenchSpec {
    /// Catalogue model name.
    pub model: String,
    /// Top width in millimetres.
    pub width_mm: u32,
    /// Top depth in millimetres.
    pub depth_mm: u32,
    /// Top height above the floor in millimetres.
    pub height_mm: u32,
    /// Pegboard columns (one per 20 mm).
    pub wall_columns: u16,
    /// Pegboard rows (one per 20 mm).
    pub wall_rows: u16,
    /// The drawers, top to bottom.
    pub drawers: Vec<DrawerSpec>,
}

/// One drawer's inner size and load limit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DrawerSpec {
    /// Inner width in millimetres.
    pub inner_x_mm: u32,
    /// Inner depth in millimetres.
    pub inner_y_mm: u32,
    /// Inner height in millimetres.
    pub inner_z_mm: u32,
    /// Largest total mass in grams.
    pub mass_limit_g: u32,
}

/// One place in the row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Slot {
    /// Identity.
    pub slot_id: SlotId,
    /// What it is.
    pub kind: SlotKind,
    /// Editable name label.
    pub label: String,
}

/// What an item is, with facts the workshop itself needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// A machine. The ids are filled by the server when the parcel is unboxed.
    Machine {
        /// The machine definition id, once created.
        machine_id: Option<String>,
        /// The boards created for it.
        board_ids: Vec<String>,
    },
    /// A computer.
    Computer,
    /// A handheld controller of a machine.
    Pendant,
    /// A cutting or holding tool.
    Tool,
    /// Something used up.
    Consumable,
    /// Material to work on.
    Stock,
    /// A sealed or cut parcel.
    Parcel,
    /// A vise, clamp, fixture or other workholding.
    Workholding,
    /// A part removed from a machine.
    FinishedPart,
    /// Holds other items (a tote, a tray).
    Container,
    /// Furniture and decoration.
    Furniture,
    /// A printed sheet.
    Document,
    /// Anything else.
    Accessory,
}

/// Where an item is. Exactly one per item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum Location {
    /// On a bench top.
    Surface {
        /// The bench.
        slot: SlotId,
        /// Centre, millimetres from the left edge.
        x_mm: f64,
        /// Centre, millimetres from the front edge.
        y_mm: f64,
        /// Rotation in degrees.
        yaw_deg: f64,
        /// The item this one lies on, for deliberate piles.
        #[serde(default)]
        stacked_on: Option<ItemId>,
    },
    /// Hung on the pegboard; `column` and `row` are the top-left hole.
    Wall {
        /// The bench.
        slot: SlotId,
        /// Left hole.
        column: u16,
        /// Top hole.
        row: u16,
        /// What holds it.
        #[serde(default)]
        hanger: HangerKind,
    },
    /// In a drawer.
    Drawer {
        /// The bench.
        slot: SlotId,
        /// Drawer index, top is 0.
        drawer: u8,
        /// Centre from the left inner edge.
        x_mm: f64,
        /// Centre from the front inner edge.
        y_mm: f64,
        /// Rotation in degrees.
        #[serde(default)]
        yaw_deg: f64,
    },
    /// Fitted to a machine.
    OnMachine {
        /// The machine item.
        machine: ItemId,
        /// Which mount.
        mount: MachineMount,
    },
    /// Packed inside another item (a tote or tray).
    Inside {
        /// The container item.
        container: ItemId,
    },
    /// On the floor beside the row.
    Floor {
        /// Position along the row in millimetres.
        x_mm: f64,
    },
    /// In the trash, restorable.
    Trash,
}

/// Per-kind state.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[allow(clippy::struct_excessive_bools)] // Independent facts of the wire format.
pub struct ItemState {
    /// Where "Put away" returns the item, when the player pinned it.
    #[serde(default)]
    pub home: Option<Location>,
    /// How stock on a work area was nudged from the corner the machine gives it.
    #[serde(default)]
    pub table_placement: Option<crate::table_place::TablePlacement>,
    /// Machine or computer power.
    pub powered: bool,
    /// A parcel not yet opened.
    pub sealed: bool,
    /// What a parcel holds: catalogue ids, one entry per unit.
    pub parcel_contents: Vec<String>,
    /// The wizard design a parcel delivers, when it holds one.
    #[serde(default)]
    pub parcel_design: Option<ParcelDesign>,
    /// How a part or tool is held (plan 20 part 4, 23.1).
    #[serde(default)]
    pub hold: Hold,
    /// A drawer, door or lid is open.
    #[serde(default)]
    pub open: bool,
    /// A screw, nut or knob is tight.
    #[serde(default)]
    pub tight: bool,
    /// Fraction of the tape seam already cut, zero to one.
    #[serde(default)]
    pub seam_cut: f64,
    /// What is left of a used-up item (length, mass, volume, or wear), when it has a quantity.
    #[serde(default)]
    pub remaining: Option<f64>,
    /// Battery level of a wireless device, zero to one.
    #[serde(default)]
    pub battery: Option<f64>,
    /// Why the item is flagged (for example a missing definition).
    #[serde(default)]
    pub warning: Option<String>,
}

/// A machine definition made in the wizard, waiting in a parcel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ParcelDesign {
    /// The existing machine definition.
    pub machine_id: String,
    /// Its name.
    pub name: String,
}

/// How a part or tool is held.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum Hold {
    /// Lying on the surface, unsecured.
    #[default]
    Resting,
    /// Glued down.
    Glued,
    /// Taped down.
    Taped,
    /// Held by clamps.
    Clamped,
    /// Held in a vise.
    Vised,
    /// Screwed to the spoilboard.
    Screwed,
    /// Held by vacuum.
    Vacuum,
    /// Held in a chuck.
    Chucked,
    /// Held by a magnet.
    Magnetic,
}

/// What holds an item on the pegboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum HangerKind {
    /// A single hook.
    #[default]
    Hook,
    /// Two hooks side by side.
    DoubleHook,
    /// A shelf bracket.
    ShelfBracket,
    /// A spring tool clip.
    ToolClip,
    /// A small bin.
    Bin,
    /// A peg for spools.
    SpoolPeg,
    /// A magnetic strip.
    MagneticStrip,
    /// A loop for cables.
    CableLoop,
}

/// A place on a machine where an item can be fitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum MachineMount {
    /// On the work area, at a position relative to the work area's front left corner.
    WorkArea {
        /// Centre across the work area in millimetres.
        x_mm: f64,
        /// Centre along the work area in millimetres.
        y_mm: f64,
        /// Rotation about the vertical axis in degrees.
        yaw_deg: f64,
    },
    /// In the spindle or tool holder.
    ToolMount,
    /// A numbered tool changer slot.
    ChangerSlot {
        /// The slot number.
        n: u8,
    },
    /// On the filament spool holder.
    Spool,
    /// In a numbered feeder lane.
    Feeder {
        /// The lane number.
        lane: u8,
    },
}

/// A free-form value of an item parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(untagged)]
pub enum ParamValue {
    /// A number.
    Number(f64),
    /// A flag.
    Flag(bool),
    /// Text.
    Text(String),
}

/// One thing in the workshop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Item {
    /// Identity.
    pub item_id: ItemId,
    /// Catalogue entry it was made from.
    pub catalogue_id: String,
    /// Kind with kind-specific ids.
    pub kind: ItemKind,
    /// Display name.
    pub name: String,
    /// The one place it is.
    pub location: Location,
    /// Where it was before the trash, for restore.
    pub trashed_from: Option<Location>,
    /// Per-kind state.
    pub state: ItemState,
    /// Size of this unit in millimetres when it differs from the catalogue (a measured machine footprint, cut stock).
    #[serde(default)]
    pub size_mm: Option<[f64; 3]>,
    /// Free parameters (stock material, stock dimensions, a tool's stick-out).
    #[serde(default)]
    pub params: BTreeMap<String, ParamValue>,
    /// The place it returns to on "put away".
    #[serde(default)]
    pub home: Option<Location>,
}

/// One order placed in the shop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Order {
    /// Identity.
    pub order_id: OrderId,
    /// Catalogue ids with quantities.
    pub lines: Vec<OrderLine>,
    /// The parcel item that carries it.
    pub parcel: ItemId,
}

/// One basket line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct OrderLine {
    /// Catalogue entry.
    pub catalogue_id: String,
    /// Units.
    pub quantity: u32,
}

/// Counters for new ids; never reused.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Counters {
    /// Next slot number.
    pub slot: u64,
    /// Next item number.
    pub item: u64,
    /// Next order number.
    pub order: u64,
}

/// The whole workshop file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Workshop {
    /// Identity, also the file name.
    pub workshop_id: WorkshopId,
    /// Display name.
    pub name: String,
    /// Increases by one on every accepted change.
    #[ts(type = "number")]
    pub revision: u64,
    /// Next undo and redo descriptions, attached only to a browser snapshot.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub history: Option<[Option<String>; 2]>,
    /// The row, left to right.
    pub slots: Vec<Slot>,
    /// Every item by id.
    pub items: BTreeMap<ItemId, Item>,
    /// Orders placed so far.
    pub orders: Vec<Order>,
    /// Id counters.
    pub next_ids: Counters,
    /// The shared basket of the shop (plan 22.2): shared by all computers, kept across restarts.
    #[serde(default)]
    pub basket: Vec<OrderLine>,
    /// The saved wishlist.
    #[serde(default)]
    pub wishlist: Vec<String>,
    /// Which computers and pendants control which machine.
    #[serde(default)]
    pub links: Vec<DeviceLink>,
    /// Workshop-wide settings.
    #[serde(default)]
    pub settings: WorkshopSettings,
    /// Whether every bench has been given its free name plate (a workshop saved before plates were items has not).
    #[serde(default)]
    pub plates_given: bool,
}

/// How a device chooses the machine it controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum LinkMode {
    /// The closest machine along the row.
    #[default]
    Nearest,
    /// A machine chosen by the user.
    Pinned,
}

/// A computer or pendant and the machine it is pinned to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct DeviceLink {
    /// The computer or pendant.
    pub device: ItemId,
    /// The machine it is pinned to; ignored in nearest mode.
    pub target: Option<ItemId>,
    /// How the machine is chosen.
    #[serde(default)]
    pub mode: LinkMode,
}

pub use crate::settings::WorkshopSettings;
