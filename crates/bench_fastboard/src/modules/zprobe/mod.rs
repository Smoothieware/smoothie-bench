//! Z probe (`ZProbe.cpp`): `[zprobe]` configuration, G30 (also the grbl form when `nist_G30` is off or P is
//! given), G38.2-G38.5, M48, M119 probe line, M670, M500, and the leveling and calibration strategies
//! (`ThreePointStrategy`, `CartGridStrategy`, `DeltaGridStrategy`, `DeltaCalibrationStrategy`) with their G29, G31,
//! G32 and M-codes.
//!
//! Each probe move uses the exact-mode bench handshake (a Probe record with the feed, the ProbeReady
//! acknowledgement, disarm afterwards). Contact is detected like `read_probe`: a 1 kHz poll on the simulated
//! time grid while the axes move, with the `debounce_ms` counter; on contact every actuator stops at once.
//!
//! The bench's staged firmware (`firmware/tools/stage_v2_patch.py`) makes an unknown or failing strategy fail the
//! whole `ZProbe::configure`; a leveling strategy that loaded before that keeps its M-codes (the firmware never
//! deletes it), which an inactive [`ZProbe`] keeps serving.
//!
//! The firmware's strategies install `Robot::compensationTransform` closures over their live data; here they hand
//! motion a [`Compensation`] snapshot, refreshed after every strategy command that may have changed that data.
use super::Handled;
use crate::cfg::{self, Cfg};
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::{CommandLetter, Gcode};
use crate::motion::Compensation;
use crate::pins::PinSpec;
use crate::robot::TagInfo;

mod cart_grid;
mod delta_cal;
mod delta_grid;
mod probe;
mod three_point;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_grid;
#[cfg(test)]
mod tests_strategies;

/// Z probe state.
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware's ZProbe fields")]
pub struct ZProbe {
    /// Probe pin with its current inversion (M670 I and G38.4/G38.5 toggle it).
    pin: PinSpec,
    invert_override: bool,
    debounce_ms: f32,
    probe_height: f32,
    slow_feedrate: f32,
    fast_feedrate: f32,
    return_feedrate: f32,
    reverse_z: bool,
    max_travel: f32,
    dwell_before_probing: f32,
    /// `ZProbe::configure` succeeded; when false only the leveling strategy's M-codes remain.
    active: bool,
    /// `leveling_strategy` (`None`: none configured or an unknown name).
    leveling: Option<Leveling>,
    /// `calibration_strategy`.
    calibration: Option<delta_cal::DeltaCalibration>,
}

/// The configured leveling strategy.
#[derive(Debug, Clone)]
enum Leveling {
    /// `three point`.
    ThreePoint(three_point::ThreePoint),
    /// `cartesian grid`.
    CartGrid(cart_grid::CartGridStrategy),
    /// `delta grid`.
    DeltaGrid(delta_grid::DeltaGrid),
}

impl Leveling {
    /// Its M-codes were registered (`configure` succeeded).
    fn registered(&self) -> bool {
        match self {
            Self::ThreePoint(s) => s.registered,
            Self::CartGrid(s) => s.registered,
            Self::DeltaGrid(s) => s.registered,
        }
    }

    /// The transform its `setAdjustFunction(true)` installs, from its current data.
    fn snapshot(&self) -> Option<Compensation> {
        match self {
            Self::ThreePoint(s) => s.snapshot(),
            Self::CartGrid(s) => Some(s.snapshot()),
            Self::DeltaGrid(s) => Some(s.snapshot()),
        }
    }

    /// Whether `c` is this strategy's kind of transform (so it reads this strategy's data).
    fn owns(&self, c: &Compensation) -> bool {
        matches!(
            (self, c),
            (Self::ThreePoint(_), Compensation::Plane { .. })
                | (Self::CartGrid(_), Compensation::CartGrid(_))
                | (Self::DeltaGrid(_), Compensation::DeltaGrid { .. })
        )
    }
}

impl ZProbe {
    /// Whether the Z-probe module itself survived configuration (an inactive one only serves its leveling
    /// strategy's M-codes and is not listed by `modules`).
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// `None` when disabled.
    pub fn configure(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        log.push("DEBUG: configure zprobe\n".to_owned());
        let probe = Self::from_config(cfg, io, log);
        if probe.as_ref().is_none_or(|p| !p.active) {
            log.push("INFO: No ZProbe configured\n".to_owned());
        }
        probe
    }

    fn from_config(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Option<Self> {
        if !cfg.has_section("zprobe") {
            log.push("INFO: config-zprobe: no zprobe section found\n".to_owned());
            return None;
        }
        let keys = cfg.section("zprobe");
        if !cfg::boolean(&keys, "enable", false) {
            return None;
        }
        let Some(pin) = PinSpec::parse(&cfg::string(&keys, "probe_pin", "nc")) else {
            log.push("ERROR: config-zprobe: no pin or illegal pin\n".to_owned());
            return None;
        };
        io.pins.add_input(&pin);
        log.push(format!("INFO: config-zprobe: Probe pin: {}\n", pin.host_name()));
        let debounce_ms = cfg::float(&keys, "debounce_ms", 0.0);
        let loaded = |ok: bool, kind: &str, name: &str, log: &mut Vec<String>| {
            log.push(if ok {
                format!("INFO: config-zprobe: loaded {name} {kind} strategy\n")
            } else {
                format!("ERROR: config-zprobe: failed to load {name} {kind} strategy\n")
            });
        };
        let name = cfg::string(&keys, "leveling", "");
        let leveling = if name.is_empty() {
            None
        } else {
            let strategy = match name.as_str() {
                "three point" => Some(Leveling::ThreePoint(three_point::ThreePoint::configure(cfg, log))),
                "delta grid" => Some(Leveling::DeltaGrid(delta_grid::DeltaGrid::configure(cfg, log))),
                "cartesian grid" => {
                    Some(Leveling::CartGrid(cart_grid::CartGridStrategy::configure(cfg, log)))
                }
                _ => {
                    log.push(format!("ERROR: config-zprobe: Unknown leveling stratagy: {name}"));
                    return None;
                }
            };
            if let Some(s) = &strategy {
                loaded(s.registered(), "leveling", &name, log);
                if !s.registered() {
                    return None;
                }
            }
            strategy
        };
        let name = cfg::string(&keys, "calibration", "");
        let mut active = true;
        let calibration = if name.is_empty() {
            None
        } else if name == "delta" {
            let (strategy, ok) = delta_cal::DeltaCalibration::configure(cfg, log);
            loaded(ok, "calibration", &name, log);
            active = ok;
            Some(strategy)
        } else {
            log.push(format!("ERROR: config-zprobe: Unknown calibration stratagy: {name}"));
            active = false;
            None
        };
        if !active && leveling.is_none() {
            return None;
        }
        Some(Self {
            pin,
            invert_override: false,
            debounce_ms,
            probe_height: cfg::float(&keys, "probe_height", 5.0),
            slow_feedrate: cfg::float(&keys, "slow_feedrate", 5.0),
            fast_feedrate: cfg::float(&keys, "fast_feedrate", 100.0),
            return_feedrate: cfg::float(&keys, "return_feedrate", 0.0),
            reverse_z: cfg::boolean(&keys, "reverse_z", false),
            max_travel: cfg::float(&keys, "max_travel", 200.0),
            dwell_before_probing: cfg::float(&keys, "dwell_before_probing", 0.0),
            active,
            leveling,
            calibration: calibration.filter(|_| active),
        })
    }
}

/// Runs `f` on the probe (taken out meanwhile); `None` without the module.
fn with_zp<R>(ctx: &Ctx, f: impl FnOnce(&mut ZProbe, &mut Board) -> R) -> Option<R> {
    ctx.with(|b| on_board(b, f))
}

fn on_board<R>(b: &mut Board, f: impl FnOnce(&mut ZProbe, &mut Board) -> R) -> Option<R> {
    let mut zp = b.modules.zprobe.take()?;
    let result = f(&mut zp, b);
    b.modules.zprobe = Some(zp);
    Some(result)
}

fn triggered(ctx: &Ctx) -> bool {
    with_zp(ctx, |zp, b| b.io.pins.get(&zp.pin)).unwrap_or(false)
}

/// `(int)value` of a float G-code argument (`get_int_arg`, x86 `cvttss2si`: NaN and out-of-range values give
/// `INT_MIN`).
fn c_int(value: f32) -> i32 {
    if value.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&value) {
        i32::MIN
    } else {
        value as i32
    }
}

/// A float converted to `uint8_t` (`(int)` truncation, then the low 8 bits).
fn c_u8(value: f32) -> u8 {
    c_int(value) as u8
}

/// `std::minmax({a, b, c})`.
fn minmax3(v: [f32; 3]) -> (f32, f32) {
    let mut lo = v[0];
    let mut hi = v[0];
    for &x in &v[1..] {
        if x < lo {
            lo = x;
        }
        // `!(x < hi)`: the last of equal maxima, and NaN replaces the maximum.
        if hi <= x || x.is_nan() || hi.is_nan() {
            hi = x;
        }
    }
    (lo, hi)
}

/// `Robot::reset_compensated_machine_position` at the seek rate (null stream); returns the transform it removed
/// (Endstops' `savect`).
pub(crate) fn save_and_reset_compensation(b: &mut Board) -> Compensation {
    let saved = b.motion.compensation().clone();
    let rate = b.robot.seek_rate / 60.0;
    let tag = b.robot.tag(TagInfo { s_value: b.robot.s_value, seek: true });
    if let Err(e) = b.motion.reset_compensated_machine_position(rate, tag) {
        b.log(&format!("{e}\n"));
        b.halt();
    }
    saved
}

/// After a strategy command: the transform still installed from this strategy reads its current data.
fn refresh_compensation(zp: &ZProbe, b: &mut Board) {
    let Some(leveling) = &zp.leveling else { return };
    if leveling.owns(b.motion.compensation()) {
        if let Some(c) = leveling.snapshot() {
            b.motion.set_compensation(c);
        }
    }
}

/// G-code handler.
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    match ctx.with(|b| b.modules.zprobe.as_ref().map(|zp| zp.active)) {
        None => return Ok(false),
        // Only the orphaned leveling strategy's M-codes are registered.
        Some(false) => {
            let mcode =
                gc.letter == CommandLetter::M && matches!(gc.code, 370 | 374 | 375 | 500 | 557 | 561 | 565);
            return Ok(mcode && strategy_mcode(ctx, gc, reply));
        }
        Some(true) => {}
    }
    match (gc.letter, gc.code) {
        (CommandLetter::G, 29..=32) => g29_g32(ctx, gc, reply).await,
        (CommandLetter::G, 38) => Ok(probe::g38(ctx, gc, reply).await),
        (CommandLetter::M, 48) => {
            probe::m48(ctx, gc, reply).await;
            Ok(true)
        }
        (CommandLetter::M, 119 | 670 | 500) => {
            let strategy = if gc.code == 500 { strategy_mcode(ctx, gc, reply) } else { false };
            let own = with_zp(ctx, |zp, _| mcode(zp, gc, reply)).unwrap_or(false);
            Ok(strategy || own)
        }
        (CommandLetter::M, 370 | 374 | 375 | 557 | 561 | 565) => Ok(strategy_mcode(ctx, gc, reply)),
        _ => Ok(false),
    }
}

/// The registered leveling strategy's M-code handler.
fn strategy_mcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
    with_zp(ctx, |zp, b| {
        let handled = match zp.leveling.as_mut() {
            Some(Leveling::ThreePoint(s)) if s.registered => {
                // Registered twice for M565: both handlers run (the second one changes nothing).
                s.handle_mcode(b, gc, reply)
            }
            Some(Leveling::CartGrid(s)) if s.registered => s.handle_mcode(b, gc, reply),
            Some(Leveling::DeltaGrid(s)) if s.registered => s.handle_mcode(b, gc, reply),
            _ => false,
        };
        refresh_compensation(zp, b);
        handled
    })
    .unwrap_or(false)
}

fn mcode(zp: &mut ZProbe, gc: &Gcode, reply: &mut Reply) -> bool {
    match gc.code {
        119 => {
            reply.print(format!(" (Probe){} ", zp.pin.host_name()));
            reply.append_nl = true;
        }
        670 => {
            let set = |v: &mut f32, c: char| {
                if let Some(a) = gc.arg(c) {
                    *v = a;
                }
            };
            set(&mut zp.slow_feedrate, 'S');
            set(&mut zp.fast_feedrate, 'K');
            set(&mut zp.return_feedrate, 'R');
            set(&mut zp.max_travel, 'Z');
            set(&mut zp.probe_height, 'H');
            if let Some(i) = gc.arg('I') {
                zp.invert_override = i != 0.0;
                zp.pin.inverted ^= zp.invert_override;
            }
            set(&mut zp.dwell_before_probing, 'D');
        }
        _ => {
            let v = [
                zp.slow_feedrate,
                zp.fast_feedrate,
                zp.return_feedrate,
                zp.max_travel,
                zp.probe_height,
                zp.dwell_before_probing,
            ]
            .map(f64::from);
            reply.print(format!(
                ";Probe feedrates Slow/fast(K)/Return (mm/sec) max_travel (mm) height (mm) dwell (s):\n\
                 M670 S{:.2} K{:.2} R{:.2} Z{:.2} H{:.2} D{:.2}\n",
                v[0], v[1], v[2], v[3], v[4], v[5]
            ));
        }
    }
    true
}

/// Which strategy a G29/G31/G32 goes to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Leveling,
    Calibration,
}

async fn g29_g32(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    let (grbl, nist) = ctx.with(|b| (b.grbl, b.robot.nist_g30));
    if gc.code == 30 && grbl && nist && !gc.has('P') {
        return Ok(false);
    }
    ctx.wait_idle().await;
    if triggered(ctx) {
        reply.print("ZProbe triggered before move, aborting command.\n");
        return Ok(true);
    }
    if gc.code == 30 {
        return probe::g30(ctx, gc, reply).await;
    }
    let (has_leveling, has_calibration) =
        with_zp(ctx, |zp, _| (zp.leveling.is_some(), zp.calibration.is_some())).unwrap_or((false, false));
    match gc.arg('P') {
        None => {
            // The firmware calls a missing strategy through a null pointer (undefined); treated as not handling.
            if has_leveling && run_strategy(ctx, Slot::Leveling, gc, reply).await {
                return Ok(true);
            }
            if has_calibration && run_strategy(ctx, Slot::Calibration, gc, reply).await {
                return Ok(true);
            }
            reply.print(format!("No strategy found to handle G{}\n", gc.code));
        }
        Some(p) => {
            // `uint16_t i = gcode.get_arg('P')`.
            let i = c_int(p) as u16;
            let slot = match i {
                0 => Slot::Leveling,
                1 => Slot::Calibration,
                _ => {
                    reply.print("Only P0 and P1 supported\n");
                    return Ok(false);
                }
            };
            let present = if slot == Slot::Leveling { has_leveling } else { has_calibration };
            if present && run_strategy(ctx, slot, gc, reply).await {
                return Ok(true);
            }
            reply.print(format!("strategy #{i} did not handle G{}\n", gc.code));
        }
    }
    Ok(false)
}

/// Runs a strategy's `handle_gcode` on a copy of it (the probing awaits the board), then stores the copy back
/// and refreshes the installed transform.
async fn run_strategy(ctx: &Ctx, slot: Slot, gc: &Gcode, reply: &mut Reply) -> bool {
    let handled = match slot {
        Slot::Leveling => {
            let Some(mut s) = with_zp(ctx, |zp, _| zp.leveling.clone()).flatten() else { return false };
            let handled = match &mut s {
                Leveling::ThreePoint(t) => t.handle_gcode(ctx, gc, reply).await,
                Leveling::CartGrid(c) => c.handle_gcode(ctx, gc, reply).await,
                Leveling::DeltaGrid(d) => d.handle_gcode(ctx, gc, reply).await,
            };
            with_zp(ctx, |zp, _| zp.leveling = Some(s));
            handled
        }
        Slot::Calibration => {
            let Some(mut s) = with_zp(ctx, |zp, _| zp.calibration.clone()).flatten() else { return false };
            let handled = s.handle_gcode(ctx, gc, reply).await;
            with_zp(ctx, |zp, _| zp.calibration = Some(s));
            handled
        }
    };
    with_zp(ctx, |zp, b| refresh_compensation(zp, b));
    handled
}
