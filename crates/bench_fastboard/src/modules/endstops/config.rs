//! `[endstops]` parsing with the firmware's texts and defaults (`Endstops::load_endstops`).
use crate::cfg::{self, Cfg};
use crate::engine::io::Io;
use crate::pins::PinSpec;

/// Actuator slots the firmware sizes its temporary homing array with (`k_max_actuators`).
const MAX_ACTUATORS: usize = 6;

/// One enabled endstop (`endstop_info_t`): limit switch, homing switch or both.
#[derive(Debug, Clone)]
pub(super) struct EndstopPin {
    /// Input pin.
    pub pin: PinSpec,
    /// Axis letter (upper case).
    pub axis: char,
    /// Axis index (X=0 .. C=5).
    pub axis_index: usize,
    /// Used for homing (`homing_direction` other than `none`).
    pub home: bool,
    /// `limit_enable`.
    pub limit_enable: bool,
    /// Debounce counter, ms.
    pub debounce: f32,
    /// Reached during the current homing move.
    pub triggered: bool,
}

/// One homing axis (`homing_info_t`); XYZ always exist, as dummies without a pin when not configured.
#[derive(Debug, Clone)]
pub(super) struct HomingAxis {
    /// Axis letter.
    pub axis: char,
    /// Axis index.
    pub axis_index: usize,
    /// Index into the endstop list (`None`: dummy entry, cannot home).
    pub pin_info: Option<usize>,
    /// Homed flag.
    pub homed: bool,
    /// `fast_rate`, mm/s.
    pub fast_rate: f32,
    /// `slow_rate`, mm/s.
    pub slow_rate: f32,
    /// `retract`, mm.
    pub retract: f32,
    /// `true` homes to min, `false` to max.
    pub home_direction: bool,
    /// `homing_position`.
    pub homing_position: f32,
    /// M206 / M306 offset.
    pub home_offset: f32,
    /// `max_travel`, mm.
    pub max_travel: f32,
}

impl HomingAxis {
    fn dummy(axis: char, axis_index: usize) -> Self {
        Self {
            axis,
            axis_index,
            pin_info: None,
            homed: false,
            fast_rate: 0.0,
            slow_rate: 0.0,
            retract: 0.0,
            home_direction: false,
            homing_position: 0.0,
            home_offset: 0.0,
            max_travel: 0.0,
        }
    }
}

/// `[endstops] common.*` settings.
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware's independent common flags")]
#[derive(Debug, Clone, Default)]
pub(super) struct Common {
    /// `debounce_ms`.
    pub debounce_ms: f32,
    /// `corexy_homing`.
    pub corexy: bool,
    /// `delta_homing`.
    pub delta: bool,
    /// `rdelta_homing`.
    pub rdelta: bool,
    /// `scara_homing`.
    pub scara: bool,
    /// `home_z_first`.
    pub home_z_first: bool,
    /// `alpha_trim_mm`, `beta_trim_mm`, `gamma_trim_mm`.
    pub trim: [f32; 3],
    /// Packed `homing_order` (3 bits per axis, 1 = X), 0 when unset.
    pub homing_order: u32,
    /// `move_to_origin_after_home` (default on for deltas).
    pub move_to_origin: bool,
}

/// Parsed configuration.
pub(super) struct Parsed {
    pub endstops: Vec<EndstopPin>,
    pub homing: Vec<HomingAxis>,
    pub common: Common,
    pub limit_enabled: bool,
}

fn axis_index(letter: char) -> Option<usize> {
    "XYZABC".find(letter)
}

/// `load_endstops`; `None` when no endstop is enabled (messages appended to `log`).
pub(super) fn load(cfg: &Cfg, io: &mut Io, motors: usize, log: &mut Vec<String>) -> Option<Parsed> {
    if !cfg.has_section("endstops") {
        log.push("INFO: configure-endstop: no section found\n".to_owned());
        return None;
    }
    let sections = cfg.sub_sections("endstops");
    let mut endstops: Vec<EndstopPin> = Vec::new();
    let mut slots: Vec<Option<HomingAxis>> = vec![None; MAX_ACTUATORS];
    let mut max_index = 0usize;
    let mut limit_enabled = false;
    for (name, keys) in &sections {
        if name == "common" || !cfg::boolean(keys, "enable", false) {
            continue;
        }
        let Some(pin) = PinSpec::parse(&cfg::string(keys, "pin", "nc")) else {
            log.push(format!("ERROR: configure-endstop: no pin defined or illegal pin for {name}\n"));
            continue;
        };
        let axis_text = cfg::string(keys, "axis", "");
        let Some(first) = axis_text.chars().next() else {
            log.push(format!("ERROR: configure-endstop: no axis defined for {name}\n"));
            continue;
        };
        let letter = first.to_ascii_uppercase();
        let Some(a) = axis_index(letter) else {
            log.push(format!("ERROR: configure-endstop: not a known axis {first}, defined for {name}\n"));
            continue;
        };
        io.pins.add_input(&pin);
        let limit_enable = cfg::boolean(keys, "limit_enable", false);
        limit_enabled |= limit_enable;
        endstops.push(EndstopPin {
            pin,
            axis: letter,
            axis_index: a,
            home: false,
            limit_enable,
            debounce: 0.0,
            triggered: false,
        });
        if a >= motors {
            log.push(
                "WARNING: configure-endstop: Too many endstops defined for the number of axis\n".to_owned(),
            );
            continue;
        }
        max_index = max_index.max(a);
        let direction = cfg::string(keys, "homing_direction", "none");
        if direction == "none" {
            continue;
        }
        if slots[a].is_some() {
            log.push(format!("ERROR: configure-endstop: axis {a} already has a homing direction set\n"));
            continue;
        }
        let index = endstops.len() - 1;
        endstops[index].home = true;
        let home_direction = direction == "home_to_min";
        slots[a] = Some(HomingAxis {
            axis: letter,
            axis_index: a,
            pin_info: Some(index),
            homed: false,
            fast_rate: cfg::float(keys, "fast_rate", 100.0),
            slow_rate: cfg::float(keys, "slow_rate", 10.0),
            retract: cfg::float(keys, "retract", 5.0),
            home_direction,
            homing_position: cfg::float(keys, "homing_position", if home_direction { 0.0 } else { 200.0 }),
            home_offset: 0.0,
            max_travel: cfg::float(keys, "max_travel", 500.0),
        });
    }
    if endstops.is_empty() {
        return None;
    }
    let mut homing = Vec::new();
    for (i, slot) in slots.into_iter().enumerate() {
        match slot {
            Some(h) => homing.push(h),
            None if i <= 2 => homing.push(HomingAxis::dummy(char::from(b'X' + i as u8), i)),
            None if i <= max_index => homing.push(HomingAxis::dummy(char::from(b'A' + (i - 3) as u8), i)),
            None => {}
        }
    }
    let common = if let Some((_, keys)) = sections.iter().find(|(name, _)| name == "common") {
        common_settings(keys, homing.len())
    } else {
        log.push("WARNING: configure-endstop: no common settings found. Using defaults\n".to_owned());
        Common::default()
    };
    Some(Parsed { endstops, homing, common, limit_enabled })
}

fn common_settings(keys: &cfg::Keys, homing_len: usize) -> Common {
    let delta = cfg::boolean(keys, "delta_homing", false);
    let rdelta = cfg::boolean(keys, "rdelta_homing", false);
    let order = cfg::string(keys, "homing_order", "");
    let mut homing_order = 0u32;
    if order.len() >= 3 && order.len() <= homing_len && !(delta || rdelta) {
        let mut shift = 0;
        for c in order.bytes() {
            let n = c.to_ascii_uppercase();
            // Unsigned arithmetic as in the firmware: anything not X Y Z A B C wraps or lands above 6.
            let i = if n >= b'X' {
                u32::from(n - b'X')
            } else {
                u32::from(n).wrapping_sub(u32::from(b'A')).wrapping_add(3)
            };
            let i = i.wrapping_add(1);
            if i > 6 {
                homing_order = 0;
                break;
            }
            homing_order |= i << shift;
            shift += 3;
        }
    }
    Common {
        debounce_ms: cfg::float(keys, "debounce_ms", 0.0),
        corexy: cfg::boolean(keys, "corexy_homing", false),
        delta,
        rdelta,
        scara: cfg::boolean(keys, "scara_homing", false),
        home_z_first: cfg::boolean(keys, "home_z_first", false),
        trim: [
            cfg::float(keys, "alpha_trim_mm", 0.0),
            cfg::float(keys, "beta_trim_mm", 0.0),
            cfg::float(keys, "gamma_trim_mm", 0.0),
        ],
        homing_order,
        move_to_origin: cfg::boolean(keys, "move_to_origin_after_home", delta),
    }
}
