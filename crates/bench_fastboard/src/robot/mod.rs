//! The robot layer of SmoothieV2 (`Robot.cpp` handlers): modal state, units, coordinate systems (WCS, G92, tool
//! offset), feed and seek rates, the `S` value, and the G/M codes that only change that state or turn words into
//! machine-coordinate moves for [`crate::motion`]. Values are `f32` like the firmware; the motion API takes `f64`.
use crate::cfg::{self, Cfg};
use crate::motion::{ArcPlane, MoveTag};
use crate::pins::PinSpec;
use std::collections::BTreeMap;

pub mod gcodes;
pub mod mcodes;
pub mod report;

/// Work coordinate systems (G54..G59.3).
pub const MAX_WCS: usize = 9;

/// What the engine remembers about the blocks of one queued request (laser power, `$J` completion).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagInfo {
    /// `s_value` when queued.
    pub s_value: f32,
    /// G0 (laser off).
    pub seek: bool,
}

/// State pushed by M120.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Saved {
    feed_rate: f32,
    seek_rate: f32,
    absolute: bool,
    e_absolute: bool,
    inch_mode: bool,
    wcs: usize,
}

/// Robot state (constructor defaults of `Robot.cpp` plus `[motion control]`).
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // the Robot's modal flags, as in Robot.cpp
pub struct Robot {
    /// G20.
    pub inch_mode: bool,
    /// G90.
    pub absolute: bool,
    /// M82 (G90/G91 set it too).
    pub e_absolute: bool,
    /// G17/18/19.
    pub plane: ArcPlane,
    /// Current WCS index (G54 = 0).
    pub wcs: usize,
    /// Offsets per WCS.
    pub wcs_offsets: [[f32; 3]; MAX_WCS],
    /// G92 offset.
    pub g92: [f32; 3],
    /// Tool offset (G43.1, extruder tool offsets).
    pub tool_offset: [f32; 3],
    /// `6000 / M220 percent`.
    pub seconds_per_minute: f32,
    /// mm/min.
    pub feed_rate: f32,
    /// mm/min.
    pub seek_rate: f32,
    /// `compliant_seek_rate`.
    pub compliant_seek: bool,
    /// Modal S.
    pub s_value: f32,
    /// G53 applies to the next motion command.
    pub next_mcs: bool,
    /// G28.1 park position (Z NaN when not saved).
    pub park: [f32; 3],
    /// G30.1 saved position.
    pub saved_position: [f32; 3],
    /// `must_be_homed`.
    pub must_be_homed: bool,
    /// `save_wcs`.
    pub save_wcs: bool,
    /// `save_g92`.
    pub save_g92: bool,
    /// `nist_G30`.
    pub nist_g30: bool,
    /// Last probe result (MCS) and success.
    pub last_probe: ([f32; 3], bool),
    /// Enable pins of the actuators.
    pub enable_pins: Vec<PinSpec>,
    /// Motors enabled.
    pub motors_enabled: bool,
    stack: Vec<Saved>,
    next_tag: MoveTag,
    tags: BTreeMap<MoveTag, TagInfo>,
}

impl Robot {
    /// State from `[motion control]` (rates, compliant seek, save flags, `set_g92`, `must_be_homed`).
    pub fn from_config(cfg: &Cfg, is_delta: bool) -> Self {
        let m = cfg.section("motion control");
        let mut g92 = [0.0; 3];
        let set_g92 = cfg::string(&m, "set_g92", "");
        let parts: Vec<f32> = set_g92.split(',').filter(|s| !s.trim().is_empty()).map(cfg::strtof).collect();
        if parts.len() == 3 {
            g92 = [parts[0], parts[1], parts[2]];
        }
        Self {
            inch_mode: false,
            absolute: true,
            e_absolute: true,
            plane: ArcPlane::Xy,
            wcs: 0,
            wcs_offsets: [[0.0; 3]; MAX_WCS],
            g92,
            tool_offset: [0.0; 3],
            seconds_per_minute: 60.0,
            feed_rate: cfg::float(&m, "default_feed_rate", 4000.0),
            seek_rate: cfg::float(&m, "default_seek_rate", 4000.0),
            compliant_seek: cfg::boolean(&m, "compliant_seek_rate", false),
            s_value: 0.0,
            next_mcs: false,
            park: [0.0, 0.0, f32::NAN],
            saved_position: [f32::NAN; 3],
            must_be_homed: cfg::boolean(&m, "must_be_homed", is_delta),
            save_wcs: cfg::boolean(&m, "save_wcs", false),
            save_g92: cfg::boolean(&m, "save_g92", false),
            nist_g30: cfg::boolean(&m, "nist_G30", false),
            last_probe: ([0.0; 3], false),
            enable_pins: Vec::new(),
            motors_enabled: false,
            stack: Vec::new(),
            next_tag: 1,
            tags: BTreeMap::new(),
        }
    }

    /// `to_millimeters`.
    pub fn to_mm(&self, value: f32) -> f32 {
        if self.inch_mode {
            value * 25.4
        } else {
            value
        }
    }

    /// `from_millimeters`.
    pub fn from_mm(&self, value: f32) -> f32 {
        if self.inch_mode {
            value / 25.4
        } else {
            value
        }
    }

    /// `mcs2wcs` for X Y Z.
    pub fn mcs_to_wcs(&self, mcs: [f32; 3]) -> [f32; 3] {
        let o = self.wcs_offsets[self.wcs];
        std::array::from_fn(|i| mcs[i] - o[i] + self.g92[i] - self.tool_offset[i])
    }

    /// Absolute word to machine coordinate for axis `i` (X Y Z).
    pub fn wcs_to_mcs(&self, i: usize, value: f32) -> f32 {
        value + self.wcs_offsets[self.wcs][i] - self.g92[i] + self.tool_offset[i]
    }

    /// New tag for a request, remembering laser data.
    pub fn tag(&mut self, info: TagInfo) -> MoveTag {
        let tag = self.next_tag;
        self.next_tag += 1;
        self.tags.insert(tag, info);
        tag
    }

    /// Data of a tag.
    pub fn tag_info(&self, tag: MoveTag) -> Option<TagInfo> {
        self.tags.get(&tag).copied()
    }

    /// Forgets tags older than `tag` (their blocks are done).
    pub fn retire_tags_before(&mut self, tag: MoveTag) {
        self.tags = self.tags.split_off(&tag);
    }

    /// Forgets every tag (halt).
    pub fn clear_tags(&mut self) {
        self.tags.clear();
    }

    /// M120.
    pub fn push_state(&mut self) {
        self.stack.push(Saved {
            feed_rate: self.feed_rate,
            seek_rate: self.seek_rate,
            absolute: self.absolute,
            e_absolute: self.e_absolute,
            inch_mode: self.inch_mode,
            wcs: self.wcs,
        });
    }

    /// M121 (seek rate restored only when not compliant).
    pub fn pop_state(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.feed_rate = s.feed_rate;
            if !self.compliant_seek {
                self.seek_rate = s.seek_rate;
            }
            self.absolute = s.absolute;
            self.e_absolute = s.e_absolute;
            self.inch_mode = s.inch_mode;
            self.wcs = s.wcs;
        }
    }

    /// WCS name (`G54`.., `G59.1`..).
    pub fn wcs_name(index: usize) -> String {
        if index < 6 {
            format!("G{}", 54 + index)
        } else {
            format!("G59.{}", index - 5)
        }
    }
}
