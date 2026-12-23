//! The tool library (spec 05; spec 03 3.5): the tools a mount can hold. Built-in tools are embedded from
//! `assets/tools.toml`; the user's own live in `<data_dir>/tools/tools.toml` in the same format and are read
//! only on top of the built-ins (a user tool never replaces a built-in one).
use crate::definition::tools::ToolKind;
use bench_types::ToolId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// The built-in library text.
pub const BUILTIN_TOOLS: &str = include_str!("../assets/tools.toml");

/// Where the user's tools are stored.
#[must_use]
pub fn user_tools_path(data_dir: &Path) -> PathBuf {
    data_dir.join("tools").join("tools.toml")
}

/// One tool of the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolDefinition {
    /// Id referenced by mounts (`default_tool`) and tool changes.
    pub id: ToolId,
    /// Kind (the same vocabulary as a mount's `accepts`).
    pub kind: ToolKind,
    /// Human description.
    #[serde(default)]
    pub description: String,
    /// Cutting diameter (largest diameter of a V-bit), mm.
    pub diameter_mm: f64,
    /// Cutting length, mm (V-bits: the cone height, computed).
    #[serde(default)]
    pub flute_length_mm: f64,
    /// Stick-out from the tip to the holder, mm.
    pub length_mm: f64,
    /// Shank diameter, mm (the cutting diameter when absent).
    #[serde(default)]
    pub shank_diameter_mm: Option<f64>,
    /// Flute count.
    #[serde(default = "default_flutes")]
    pub flutes: u32,
    /// Corner radius of a bull-nose end mill, mm.
    #[serde(default)]
    pub corner_radius_mm: f64,
    /// Included angle of a V-bit, point angle of a drill, degrees.
    #[serde(default)]
    pub tip_angle_deg: Option<f64>,
    /// Tip flat diameter of a V-bit, mm.
    #[serde(default)]
    pub tip_flat_mm: f64,
    /// Whether the tool can plunge axially (drills and V-bits always can).
    #[serde(default = "default_true")]
    pub center_cutting: bool,
    /// Highest spindle speed, rpm.
    #[serde(default)]
    pub max_rpm: Option<f64>,
    /// Advisory chip load range `[low, high]`, mm per tooth.
    #[serde(default)]
    pub chip_load_mm_per_tooth: Option<[f64; 2]>,
    /// Direction the cutting edges need (`MILL_WRONG_SPINDLE_DIRECTION`).
    #[serde(default)]
    pub spindle_direction: Option<SpinDirection>,
    /// Fastest axial feed, mm/min (`MILL_PLUNGE_TOO_FAST`).
    #[serde(default)]
    pub plunge_feed_limit_mm_min: Option<f64>,
    /// Holder diameter above the stick-out, mm.
    #[serde(default)]
    pub holder_diameter_mm: Option<f64>,
    /// Holder length, mm.
    #[serde(default)]
    pub holder_length_mm: Option<f64>,
    /// Ink colour of a pen (black when absent).
    #[serde(default)]
    pub color_srgb: Option<[u8; 3]>,
    /// Area a pen can ink before it runs dry, mm² (line length times width); absent never runs dry.
    #[serde(default)]
    pub ink_capacity_mm2: Option<f64>,
    /// Volume of aluminium a cutter removes before it is worn out, mm³; absent never wears.
    #[serde(default)]
    pub life_mm3: Option<f64>,
    /// Radius a cutter has lost when its life is used up, mm.
    #[serde(default)]
    pub worn_radius_loss_mm: f64,
    /// Life already used in earlier sessions, mm^3 of aluminium.
    #[serde(default)]
    pub used_mm3: f64,
}

/// Rotation seen from above.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SpinDirection {
    /// M3, right-hand cutters.
    Clockwise,
    /// M4, left-hand cutters.
    Counterclockwise,
}

impl SpinDirection {
    /// Whether this is the counterclockwise direction.
    #[must_use]
    pub fn is_counterclockwise(self) -> bool {
        self == Self::Counterclockwise
    }
}

fn default_flutes() -> u32 {
    2
}

fn default_true() -> bool {
    true
}

impl ToolDefinition {
    /// Whether the tool removes material (mill-type kinds).
    #[must_use]
    pub fn is_cutter(&self) -> bool {
        matches!(
            self.kind,
            ToolKind::Turning | ToolKind::Endmill
                | ToolKind::BallEndmill
                | ToolKind::BullnoseEndmill
                | ToolKind::Drill
                | ToolKind::VBit
                | ToolKind::Engraver
                | ToolKind::FaceMill
        )
    }

    /// Whether an axial plunge is allowed.
    #[must_use]
    pub fn plunges(&self) -> bool {
        self.center_cutting || matches!(self.kind, ToolKind::Drill | ToolKind::VBit | ToolKind::Engraver)
    }

    /// What makes the tool unusable.
    ///
    /// # Errors
    /// The field (as a JSON pointer) and why.
    pub fn check(&self) -> Result<(), (&'static str, &'static str)> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let optional = |v: Option<f64>| v.is_none_or(positive);
        let rules = [
            ("/id", self.id.is_valid(), "not a valid id"),
            ("/diameter_mm", positive(self.diameter_mm), "must be positive"),
            ("/length_mm", positive(self.length_mm), "must be positive"),
            (
                "/flute_length_mm",
                self.flute_length_mm >= 0.0 && self.flute_length_mm <= self.length_mm,
                "must be between 0 and the stick-out",
            ),
            (
                "/corner_radius_mm",
                self.corner_radius_mm >= 0.0 && self.corner_radius_mm <= self.diameter_mm / 2.0,
                "must be between 0 and the radius",
            ),
            (
                "/tip_flat_mm",
                self.tip_flat_mm >= 0.0 && self.tip_flat_mm < self.diameter_mm,
                "must be smaller than the diameter",
            ),
            (
                "/tip_angle_deg",
                self.tip_angle_deg.is_none_or(|a| a > 0.0 && a < 180.0),
                "must be between 0 and 180",
            ),
            ("/shank_diameter_mm", optional(self.shank_diameter_mm), "must be positive"),
            ("/holder_diameter_mm", optional(self.holder_diameter_mm), "must be positive"),
            ("/holder_length_mm", optional(self.holder_length_mm), "must be positive"),
            ("/max_rpm", optional(self.max_rpm), "must be positive"),
            ("/plunge_feed_limit_mm_min", optional(self.plunge_feed_limit_mm_min), "must be positive"),
            (
                "/chip_load_mm_per_tooth",
                self.chip_load_mm_per_tooth.is_none_or(|[low, high]| low >= 0.0 && low <= high),
                "must be an ascending pair",
            ),
            ("/flutes", self.flutes > 0, "must be at least 1"),
            ("/life_mm3", optional(self.life_mm3), "must be positive"),
            ("/used_mm3", self.used_mm3.is_finite() && self.used_mm3 >= 0.0, "must not be negative"),
            (
                "/worn_radius_loss_mm",
                self.worn_radius_loss_mm >= 0.0 && self.worn_radius_loss_mm < self.diameter_mm / 4.0,
                "must be between 0 and a quarter of the diameter",
            ),
        ];
        rules.iter().find(|(_, ok, _)| !ok).map_or(Ok(()), |(field, _, why)| Err((field, why)))
    }
}

/// The file format of a tool library.
#[derive(Debug, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ToolFile {
    /// Tools.
    #[serde(default)]
    pub tool: Vec<ToolDefinition>,
}

/// One tool of `GET /tools`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct LibraryTool {
    /// The tool.
    pub tool: ToolDefinition,
    /// Shipped with the bench (read-only).
    pub is_builtin: bool,
    /// Ids of the stored machines that mount the tool or keep it in a changer slot.
    pub used_by: Vec<String>,
}

/// The result of `POST /tools/import`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ToolImport {
    /// Tools added.
    pub imported: Vec<ToolId>,
    /// Ids already in use, left alone.
    pub collisions: Vec<ToolId>,
}

/// Tools by id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolLibrary {
    tools: BTreeMap<ToolId, ToolDefinition>,
}

impl ToolLibrary {
    /// The built-in library.
    ///
    /// # Panics
    /// Never in a released build: the embedded file is checked by the crate's tests.
    #[must_use]
    pub fn builtin() -> Self {
        Self::parse(BUILTIN_TOOLS).unwrap_or_default()
    }

    /// Parses a `tools.toml` text.
    ///
    /// # Errors
    /// The TOML error, a duplicate or invalid id, or a non-positive size.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: ToolFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut library = Self::default();
        for tool in file.tool {
            library.insert(tool)?;
        }
        Ok(library)
    }

    /// Adds a checked tool under a new id.
    ///
    /// # Errors
    /// The failed check, or a duplicate id.
    pub fn insert(&mut self, tool: ToolDefinition) -> Result<(), String> {
        let id = tool.id.clone();
        tool.check().map_err(|(field, why)| format!("tool {}: {field} {why}", id.as_str()))?;
        if self.tools.contains_key(&id) {
            return Err(format!("tool {} is defined twice", id.as_str()));
        }
        self.tools.insert(id, tool);
        Ok(())
    }

    /// The user's tools of `data_dir`; empty when there is no file.
    ///
    /// # Errors
    /// The file's read, parse or check error.
    pub fn user(data_dir: &Path) -> Result<Self, String> {
        let path = user_tools_path(data_dir);
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// The built-ins plus the user's tools of `data_dir`. A user tool whose id is a built-in one is left out.
    ///
    /// # Errors
    /// See [`ToolLibrary::user`].
    pub fn with_user(data_dir: &Path) -> Result<Self, String> {
        let mut library = Self::builtin();
        for (id, tool) in Self::user(data_dir)?.tools {
            library.tools.entry(id).or_insert(tool);
        }
        Ok(library)
    }

    /// The tool `id`.
    #[must_use]
    pub fn get(&self, id: &ToolId) -> Option<&ToolDefinition> {
        self.tools.get(id)
    }

    /// Every tool in id order.
    pub fn iter(&self) -> impl Iterator<Item = &ToolDefinition> {
        self.tools.values()
    }

    /// Number of tools.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Whether the library is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}
