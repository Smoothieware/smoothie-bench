//! Hardware modules of SmoothieV2 re-implemented for the fast board: endstops and homing, Z probe, switches
//! (fans, spindles, coolant), laser, extruders, temperature control with the host thermal model, kill button.
//!
//! The engine only calls the functions in this file; each sub-module owns its state inside [`Modules`] and
//! follows the firmware's texts, defaults and timing (see the module research and plan 31).
//!
//! Handler order follows the firmware's registration order: Robot (in the engine), extruders and temperature
//! controls (created with the robot), then Endstops, ZProbe, Switch, Laser, KillButton.
use crate::cfg::Cfg;
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;
use crate::motion::{Motion, MotionOutput};

pub mod endstops;
pub mod extruder;
pub mod kill;
pub mod laser;
mod sigma_delta;
pub mod switch;
pub mod temperature;
pub mod zprobe;

/// Result of a G-code handler: `Ok(true)` handled, `Ok(false)` not for this module, `Err(msg)` a halting
/// G-code error (`Error: msg` / `error: msg`, then `Entering Alarm/Halt state`, no `ok`).
pub type Handled = Result<bool, String>;

/// Every module's state.
pub struct Modules {
    /// `[endstops]` (absent when no endstop is enabled).
    pub endstops: Option<endstops::Endstops>,
    /// `[zprobe]`.
    pub zprobe: Option<zprobe::ZProbe>,
    /// `[switch]` instances.
    pub switches: switch::Switches,
    /// `[laser]`.
    pub laser: Option<laser::Laser>,
    /// `[extruder]` instances.
    pub extruders: extruder::Extruders,
    /// `[temperature control]` instances and the thermal model.
    pub temperatures: temperature::Temperatures,
    /// `[kill button]`.
    pub kill: Option<kill::KillButton>,
}

/// Builds every module from `config.ini`, allocating pins and PWM channels in `io` and adjusting motion
/// (extruder scales). Messages the firmware prints at boot go to `log`.
pub fn configure(cfg: &Cfg, io: &mut Io, motion: &mut Motion, log: &mut Vec<String>) -> Modules {
    let extruders = extruder::Extruders::configure(cfg, motion, log);
    let temperatures = temperature::Temperatures::configure(cfg, io, log);
    let endstops = endstops::Endstops::configure(cfg, io, motion, log);
    let zprobe = zprobe::ZProbe::configure(cfg, io, log);
    let switches = switch::Switches::configure(cfg, io, log);
    let laser = laser::Laser::configure(cfg, io, log);
    let kill = kill::KillButton::configure(cfg, io, log);
    Modules { endstops, zprobe, switches, laser, extruders, temperatures, kill }
}

/// Runs every module's G-code handler in registration order; `Ok(true)` when any handled it.
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    let mut handled = false;
    handled |= extruder::handle_gcode(ctx, gc, reply).await?;
    handled |= temperature::handle_gcode(ctx, gc, reply).await?;
    handled |= endstops::handle_gcode(ctx, gc, reply).await?;
    handled |= zprobe::handle_gcode(ctx, gc, reply).await?;
    handled |= switch::handle_gcode(ctx, gc, reply).await?;
    handled |= laser::handle_gcode(ctx, gc, reply).await?;
    Ok(handled)
}

/// Shell commands owned by modules (`switch`, `fire`, `thermistors`, `sim-thermal`, `get temp`); `None` when
/// no module knows the command, else whether `ok` follows (`Some(true)`) per the firmware.
pub async fn handle_command(ctx: &Ctx, name: &str, args: &str, reply: &mut Reply) -> Option<bool> {
    if let Some(ok) = switch::handle_command(ctx, name, args, reply).await {
        return Some(ok);
    }
    if let Some(ok) = laser::handle_command(ctx, name, args, reply).await {
        return Some(ok);
    }
    temperature::handle_command(ctx, name, args, reply).await
}

/// `on_halt(true)` of every module.
pub fn on_halt(b: &mut Board) {
    temperature::on_halt(b);
    switch::on_halt(b);
    laser::on_halt(b);
    endstops::on_halt(b);
}

/// `on_halt(false)` of every module.
pub fn on_unhalt(b: &mut Board) {
    endstops::on_unhalt(b);
}

/// Motion output observed by modules (laser power follows pieces and blocks).
pub fn on_motion(b: &mut Board, output: &MotionOutput) {
    laser::on_motion(b, output);
}

/// Switches respond directly. Hard limits sample at the next slow-ticker boundary.
pub fn on_input(b: &mut Board, pin: u8) {
    endstops::on_input(b, pin);
    switch::on_input(b, pin);
}

/// Earliest simulated time a module needs [`tick`] (thermal and PID cadence), `None` when never.
pub fn next_tick_us(b: &Board) -> Option<u64> {
    b.modules
        .temperatures
        .next_tick_us(b.io.now_us)
        .into_iter()
        .chain(b.modules.switches.next_tick_us())
        .chain(kill::next_tick_us(b))
        .chain(endstops::next_tick_us(b))
        .min()
}

/// Periodic work at the current simulated time (thermal model, PID, runaway checks, Temp records).
pub fn tick(b: &mut Board) {
    kill::tick(b);
    endstops::tick(b);
    b.modules.switches.tick(&mut b.io);
    if b.modules.temperatures.next_tick_us(b.io.now_us).is_some_and(|t| t <= b.io.now_us) {
        temperature::tick(b);
    }
}

/// Declaration lines of modules (`C <sensor channel> <heater pin>` per thermal binding).
pub fn declarations(b: &Board) -> String {
    b.modules.temperatures.declarations()
}

/// Temperature channels for State keyframes (centi-degrees, heater on), in declaration order.
pub fn state_channels(b: &Board) -> Vec<(i64, bool)> {
    b.modules.temperatures.state_channels()
}

/// `?` fields added by modules after the position fields: `|T:21.0,0.0` per temperature control (non-grbl only).
pub fn status_fields(b: &Board) -> String {
    if b.grbl {
        String::new()
    } else {
        b.modules.temperatures.status_fields()
    }
}

/// Current laser power (`|L:` in `?` while running), `None` without a laser module.
pub fn laser_power(b: &Board) -> Option<f32> {
    b.modules.laser.as_ref().map(laser::Laser::current_power)
}

/// The `spindle` switch is on (`M3` in `$G`).
pub fn spindle_on(b: &Board) -> bool {
    b.modules.switches.spindle_on()
}

/// All homing axes are homed (`must_be_homed` gate, `$J`, G28.1).
pub fn is_homed(b: &Board) -> bool {
    b.modules.endstops.as_ref().is_some_and(endstops::Endstops::is_homed)
}

/// Homing is running (`Home` state in `?`).
pub fn is_homing(b: &Board) -> bool {
    b.modules.endstops.as_ref().is_some_and(endstops::Endstops::is_homing)
}

/// Actuator index (3..) of the selected extruder, `None` when none is selected.
pub fn active_extruder(b: &Board) -> Option<usize> {
    b.modules.extruders.active_actuator()
}

/// `get_rate` of the selected extruder for a G1 with E: factor applied to the move rate (volumetric limit).
pub fn extruder_rate_factor(b: &Board, delta_e: f32, rate_per_travel: f32) -> f32 {
    b.modules.extruders.rate_factor(delta_e, rate_per_travel)
}

/// Heaters are on (refuses `msc`, `dfu`, `ed` in the firmware; Player suspend uses it).
pub fn heaters_on(b: &Board) -> bool {
    b.modules.temperatures.heaters_on()
}

/// Z can be homed (G28.1 saves Z only then; `warning:cannot save Z ...` otherwise).
pub fn can_z_home(b: &Board) -> bool {
    b.modules.endstops.as_ref().is_some_and(endstops::Endstops::can_z_home)
}

/// M18/M84 without arguments: motors off, so every axis loses its homed state.
pub fn clear_homed(b: &mut Board) {
    if let Some(endstops) = b.modules.endstops.as_mut() {
        endstops.clear_homed();
        let homed = endstops.is_homed();
        b.motion.set_homed(homed);
    }
}

/// `$S [names]` / `?` switch query text: `switch <name> is <0|1>\n` per named switch (nothing when `names` is empty).
pub fn switch_states(b: &Board, names: &str) -> String {
    b.modules.switches.states(names)
}
