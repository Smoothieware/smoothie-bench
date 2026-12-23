//! The shop catalogue (plan 20 parts 3 and 5). Entries are data: compact "families" in `catalogue/*.toml`, each
//! expanded into one entry per variant. Everything is generic and local; no brand or outside asset.
//!
//! Plan 22.1 asks for one catalogue shared with the machine wizard. The wizard's catalogue (`bench_design`) has a
//! different schema and is not linked here (the workshop crate stays below it); entries name a wizard id only
//! through `compat` keys and machine templates. This deviation is recorded in `docs/plan/25-workshop-progress.md`.
use crate::model::{ItemKind, ItemState, WALL_PITCH_MM};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use ts_rs::TS;

/// Where an entry may be put.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[allow(clippy::struct_excessive_bools)] // Independent facts of the wire format.
pub struct AllowedPlaces {
    /// On a bench top.
    pub surface: bool,
    /// On the pegboard.
    pub wall: bool,
    /// In a drawer.
    pub drawer: bool,
    /// On the floor.
    pub floor: bool,
    /// On a machine mount (work area, tool holder, spool holder, feeder lane).
    pub machine: bool,
}

impl AllowedPlaces {
    /// Parses the letters `s w d f m` of the catalogue files.
    #[must_use]
    pub fn from_letters(letters: &str) -> Self {
        Self {
            surface: letters.contains('s'),
            wall: letters.contains('w'),
            drawer: letters.contains('d'),
            floor: letters.contains('f'),
            machine: letters.contains('m'),
        }
    }
}

/// How much of an entry the simulation models (plan 22.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// Modelled by the simulator.
    Simulated,
    /// Only part of its behaviour is modelled.
    Partial,
    /// Changes workshop state, quantities or what is allowed, nothing more.
    Rule,
    /// Looks only.
    VisualOnly,
    /// Listed but not orderable.
    Planned,
}

impl Support {
    /// The stable warning code the shop shows for this level.
    #[must_use]
    pub fn warning_code(self) -> Option<&'static str> {
        match self {
            Self::Partial => Some("WKS_PARTIAL"),
            Self::VisualOnly => Some("WKS_COSMETIC"),
            Self::Simulated | Self::Rule | Self::Planned => None,
        }
    }
}

/// What kind of thing an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    /// A machine made from a template.
    Machine,
    /// A computer.
    Computer,
    /// A pendant.
    Pendant,
    /// A cutting or measuring tool.
    Tool,
    /// Something used up.
    Consumable,
    /// Material to work on.
    Stock,
    /// A vise, clamp or fixture.
    Workholding,
    /// A sealed parcel (delivered, never bought).
    Parcel,
    /// A tote, tray or case.
    Container,
    /// Furniture and decoration.
    Furniture,
    /// Anything else.
    Accessory,
}

/// Whether a machine stands on a bench or in the row on its own table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum MachineClass {
    /// Small enough for a bench.
    Desktop,
    /// Needs its own table in the row.
    Standalone,
}

/// The drawing primitive of an entry's 3D look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ShopShape {
    /// A box.
    Box,
    /// A cylinder standing on its base.
    Cylinder,
    /// A hollow cylinder standing on its base (its bore is the entry's `bore_mm`).
    Tube,
    /// A cylinder lying along the width.
    Rod,
    /// A flat sheet.
    Sheet,
    /// A cone pointing up.
    Cone,
    /// A sphere or ball.
    Sphere,
    /// A laptop (base and raised screen).
    Laptop,
    /// A machine (frame, gantry and bed).
    Machine,
    /// A spool (two discs and a core).
    Spool,
    /// A vise (body, jaws and screw).
    Vise,
    /// A handheld pendant (body, screen, wheel).
    Pendant,
    /// A parcel with tape.
    Parcel,
    /// A tool handle with a blade.
    Handle,
}

/// The parametric look of an entry (plan 22.1 `visual`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Visual {
    /// The primitive.
    pub shape: ShopShape,
    /// Main colour as `#rrggbb`.
    pub color: String,
    /// Second colour as `#rrggbb`.
    pub accent: String,
}

/// A line of a starter kit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BundleLine {
    /// Entry id.
    pub id: String,
    /// Units.
    pub quantity: u32,
}

/// The machine behind a machine entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MachineSpec {
    /// The `bench_config` machine template it is created from.
    pub template: String,
    /// Bench or own table.
    pub class: MachineClass,
    /// Whether the template carries a filament extruder, so the machine prints.
    pub has_extruder: bool,
}

/// One kind of item the shop can sell or deliver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[allow(clippy::struct_excessive_bools)] // Independent facts of the wire format.
pub struct ShopEntry {
    /// Stable id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Shop category id.
    pub category: String,
    /// Shop subcategory id.
    pub subcategory: String,
    /// One generic sentence for the product page.
    pub blurb: String,
    /// Search tags.
    pub tags: Vec<String>,
    /// What it is.
    pub kind: EntryKind,
    /// Footprint width and depth, height, in millimetres.
    pub size_mm: [f64; 3],
    /// Mass in grams.
    pub mass_g: u32,
    /// Allowed places.
    pub allowed: AllowedPlaces,
    /// Simulation support.
    pub support: Support,
    /// Stable warning code shown with the item, if any.
    pub warning: Option<String>,
    /// Compatibility keys such as `collet:er11` or `spool:1.75`.
    pub compat: Vec<String>,
    /// The machine template, for machines.
    pub machine: Option<MachineSpec>,
    /// A material id of the workpiece library, for stock.
    pub material: Option<String>,
    /// Id of the simulator tool-library entry this cutter is modelled as; `None` when the simulator has no model of it.
    pub sim_tool: Option<String>,
    /// Inner diameter in millimetres, for tube stock.
    pub bore_mm: Option<f64>,
    /// The 3D look.
    pub visual: Visual,
    /// Whether the shop lists it.
    pub for_sale: bool,
    /// Whether another item may lie on top of it.
    pub stackable: bool,
    /// What the entry contains when it is a kit.
    pub bundle: Vec<BundleLine>,
    /// Whether the item is a machine (derived from `kind`).
    pub is_machine: bool,
    /// Whether the item is a computer (derived from `kind`).
    pub is_computer: bool,
}

#[derive(Debug, Deserialize)]
struct CatalogueFile {
    #[serde(default)]
    family: Vec<Family>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Variant {
    Plain(String),
    Detailed(VariantDetail),
}

#[derive(Debug, Deserialize)]
struct VariantDetail {
    template: Option<String>,
    #[serde(default)]
    sim_tool: Option<String>,
    v: String,
    size_mm: Option<[f64; 3]>,
    mass_g: Option<u32>,
    color: Option<String>,
    compat: Option<Vec<String>>,
    material: Option<String>,
    shape: Option<ShopShape>,
    bore_mm: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Family {
    id: String,
    name: String,
    category: String,
    subcategory: String,
    #[serde(default)]
    blurb: String,
    #[serde(default)]
    tags: Vec<String>,
    kind: EntryKind,
    size_mm: [f64; 3],
    mass_g: u32,
    #[serde(default = "default_places")]
    places: String,
    support: Support,
    #[serde(default)]
    warning: Option<String>,
    #[serde(default)]
    compat: Vec<String>,
    #[serde(default)]
    template: Option<String>,
    #[serde(default)]
    class: Option<MachineClass>,
    #[serde(default)]
    extruder: bool,
    #[serde(default)]
    sim_tool: Option<String>,
    #[serde(default)]
    material: Option<String>,
    shape: ShopShape,
    color: String,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    variants: Vec<Variant>,
    #[serde(default)]
    stackable: bool,
    #[serde(default)]
    sale: Option<bool>,
    #[serde(default)]
    bundle: Vec<BundleLine>,
}

fn default_places() -> String {
    "sd".into()
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Darkens a `#rrggbb` colour a little, for the accent when a file gives none.
fn accent_of(color: &str) -> String {
    let channel = |i: usize| {
        color.get(1 + i * 2..3 + i * 2).and_then(|h| u16::from_str_radix(h, 16).ok()).unwrap_or(128)
    };
    format!("#{:02x}{:02x}{:02x}", channel(0) * 3 / 4, channel(1) * 3 / 4, channel(2) * 3 / 4)
}

fn build(family: &Family, variant: Option<&VariantDetail>, label: Option<&str>) -> ShopEntry {
    let id = match label {
        Some(l) => format!("{}_{}", family.id, slug(l)),
        None => family.id.clone(),
    };
    let name = match label {
        Some(l) => family.name.replace("{v}", l),
        None => family.name.clone(),
    };
    let color = variant.and_then(|v| v.color.clone()).unwrap_or_else(|| family.color.clone());
    let compat = variant.and_then(|v| v.compat.clone()).unwrap_or_else(|| family.compat.clone());
    let machine = variant.and_then(|v| v.template.as_ref()).or(family.template.as_ref()).map(|template| MachineSpec {
        template: template.clone(),
        class: family.class.unwrap_or(MachineClass::Desktop),
        has_extruder: family.extruder,
    });
    let for_sale =
        family.sale.unwrap_or(family.kind != EntryKind::Parcel && family.support != Support::Planned);
    let warning = family.warning.clone().or_else(|| family.support.warning_code().map(str::to_string));
    ShopEntry {
        id,
        name,
        category: family.category.clone(),
        subcategory: family.subcategory.clone(),
        blurb: family.blurb.replace("{v}", label.unwrap_or("")),
        tags: family.tags.clone(),
        kind: family.kind,
        size_mm: variant.and_then(|v| v.size_mm).unwrap_or(family.size_mm),
        mass_g: variant.and_then(|v| v.mass_g).unwrap_or(family.mass_g),
        allowed: AllowedPlaces::from_letters(&family.places),
        support: family.support,
        warning,
        compat,
        machine,
        material: variant.and_then(|v| v.material.clone()).or_else(|| family.material.clone()),
        sim_tool: variant.and_then(|v| v.sim_tool.clone()).or_else(|| family.sim_tool.clone()),
        bore_mm: variant.and_then(|v| v.bore_mm),
        visual: Visual {
            shape: variant.and_then(|v| v.shape).unwrap_or(family.shape),
            accent: family.accent.clone().unwrap_or_else(|| accent_of(&color)),
            color,
        },
        for_sale,
        stackable: family.stackable,
        bundle: family.bundle.clone(),
        is_machine: family.kind == EntryKind::Machine,
        is_computer: family.kind == EntryKind::Computer,
    }
}

fn expand(family: &Family) -> Vec<ShopEntry> {
    if family.variants.is_empty() {
        return vec![build(family, None, None)];
    }
    family
        .variants
        .iter()
        .map(|variant| match variant {
            Variant::Plain(label) => build(family, None, Some(label)),
            Variant::Detailed(detail) => build(family, Some(detail), Some(&detail.v)),
        })
        .collect()
}

/// The embedded catalogue files, in display order.
const FILES: &[(&str, &str)] = &[
    ("core.toml", include_str!("../catalogue/core.toml")),
    ("machines.toml", include_str!("../catalogue/machines.toml")),
    ("computers.toml", include_str!("../catalogue/computers.toml")),
    ("cutting.toml", include_str!("../catalogue/cutting.toml")),
    ("holding.toml", include_str!("../catalogue/holding.toml")),
    ("stock.toml", include_str!("../catalogue/stock.toml")),
    ("process.toml", include_str!("../catalogue/process.toml")),
    ("shop_floor.toml", include_str!("../catalogue/shop_floor.toml")),
    ("kits.toml", include_str!("../catalogue/kits.toml")),
];

/// Parses and expands every catalogue file.
///
/// # Errors
/// A file that does not parse, or a duplicate id.
pub fn load() -> Result<Vec<ShopEntry>, String> {
    let mut entries: Vec<ShopEntry> = Vec::new();
    for (name, text) in FILES {
        let file: CatalogueFile = toml::from_str(text).map_err(|e| format!("{name}: {e}"))?;
        for family in &file.family {
            for entry in expand(family) {
                if entries.iter().any(|e| e.id == entry.id) {
                    return Err(format!("{name}: duplicate catalogue id {}", entry.id));
                }
                entries.push(entry);
            }
        }
    }
    Ok(entries)
}

struct Table {
    entries: Vec<ShopEntry>,
    index: BTreeMap<String, usize>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let entries = load().unwrap_or_default();
        let index = entries.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
        Table { entries, index }
    })
}

/// All entries.
#[must_use]
pub fn entries() -> &'static [ShopEntry] {
    &table().entries
}

/// The entry with this id.
#[must_use]
pub fn entry(id: &str) -> Option<&'static ShopEntry> {
    let table = table();
    table.index.get(id).map(|&i| &table.entries[i])
}

impl ShopEntry {
    /// The item kind a new unit gets.
    #[must_use]
    pub fn item_kind(&self) -> ItemKind {
        match self.kind {
            EntryKind::Machine => ItemKind::Machine { machine_id: None, board_ids: Vec::new() },
            EntryKind::Computer => ItemKind::Computer,
            EntryKind::Pendant => ItemKind::Pendant,
            EntryKind::Tool => ItemKind::Tool,
            EntryKind::Consumable => ItemKind::Consumable,
            EntryKind::Stock => ItemKind::Stock,
            EntryKind::Workholding => ItemKind::Workholding,
            EntryKind::Parcel => ItemKind::Parcel,
            EntryKind::Container => ItemKind::Container,
            EntryKind::Furniture => ItemKind::Furniture,
            EntryKind::Accessory => ItemKind::Accessory,
        }
    }

    /// The state a new unit starts with.
    #[must_use]
    pub fn initial_state(&self) -> ItemState {
        ItemState {
            battery: (self.kind == EntryKind::Pendant && self.compat.iter().any(|c| c == "link:wireless"))
                .then_some(1.0),
            ..ItemState::default()
        }
    }

    /// Pegboard cells wide and high (whole 20 mm cells, rounded up).
    #[must_use]
    pub fn wall_cells(&self) -> (u16, u16) {
        wall_cells_of(self.size_mm)
    }

    /// Whether another item may lie on top of it.
    #[must_use]
    pub fn is_stackable_base(&self) -> bool {
        self.stackable
    }
}

/// Pegboard cells wide and high for an item of this size.
#[must_use]
pub fn wall_cells_of(size_mm: [f64; 3]) -> (u16, u16) {
    let cells = |mm: f64| (mm / WALL_PITCH_MM).ceil().max(1.0) as u16;
    (cells(size_mm[0]), cells(size_mm[2].max(size_mm[1])))
}

/// Mass in grams one wall hook carries per cell of width.
pub const WALL_GRAMS_PER_CELL: u32 = 400;
