//! Peripheral state models (plan 03 step 3.9, spec 03 sections 3.6 and 3.11) and how the machine feeds them.
//!
//! One [`PeripheralModel`] per definition peripheral. The machine routes pin levels and PWM duties through the
//! [`PinBindingTable`](binding::PinBindingTable) (already converted to device-active), `Temp` records to
//! heaters, extruder actuator steps to extruders, and simulated time to every model (`advance`, used by the
//! spindle's spin-up curve). Models never read the wall clock; time-based dynamics are closed-form in simulated
//! time. The bench never computes temperatures: heaters only display the firmware's `Temp` records.
pub mod binding;
pub mod extruder;
pub mod fan;
pub mod heater;
pub mod laser;
pub mod relay;
pub mod simple;
pub mod spindle;

use crate::machine::{Machine, MachineOutput, PeripheralChange};
use crate::state::PeripheralData;
use bench_config::definition::PeripheralDefinition;
use bench_ingest::event::{PwmChannel, ThermalChannelIndex};
use bench_types::{LogEvent, PinIndex, SimTime};
use binding::{PinRole, PinUse};
use smallvec::SmallVec;

/// A command reaching a peripheral: a digital level already converted to device-active, or a PWM duty (0..1,
/// already inverted for active-low outputs).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PinValue {
    /// Device active (`true`) or inactive.
    Level(bool),
    /// Duty fraction.
    Duty(f32),
}

impl PinValue {
    /// The command as a fraction 0..1.
    #[must_use]
    pub fn fraction(self) -> f64 {
        match self {
            Self::Level(on) => f64::from(u8::from(on)),
            Self::Duty(duty) => f64::from(duty.clamp(0.0, 1.0)),
        }
    }

    /// Whether the command means "on".
    #[must_use]
    pub fn is_on(self) -> bool {
        self.fraction() > 0.0
    }
}

/// The state model of one peripheral. Every method returns whether the visible state changed (the machine then
/// emits `PeripheralChanged`); time-based dynamics (`advance`) update the state silently.
pub trait PeripheralModel: Send {
    /// The definition's `peripheral_id`.
    fn id(&self) -> &str;
    /// A pin level or duty for one of the peripheral's roles.
    fn on_pin(&mut self, role: PinRole, value: PinValue, now: SimTime) -> bool;
    /// A `Temp` record of the channel measuring this heater.
    fn on_temperature(&mut self, _celsius: f32, _heater_on: bool, _now: SimTime) -> bool {
        false
    }
    /// Filament fed by the extruder's actuator since the last call, mm (negative when retracting).
    fn on_feed(&mut self, _delta_mm: f64, _now: SimTime) -> bool {
        false
    }
    /// The temperature of the hot end serving this extruder.
    fn on_hotend(&mut self, _celsius: f32, _now: SimTime) -> bool {
        false
    }
    /// Loads a new spool (`None`: the configured length) and returns its length; `None` for anything that is
    /// not an extruder.
    fn replace_spool(&mut self, _length_mm: Option<f64>) -> Option<f64> {
        None
    }
    /// Simulated time passes.
    fn advance(&mut self, _now: SimTime) {}
    /// The speed curve, for spindles.
    fn spindle_curve(&self) -> Option<spindle::SpindleCurve> {
        None
    }
    /// The current state.
    fn snapshot(&self) -> PeripheralData;
    /// Everything that is not derived from the definition, for a checkpoint. No default: a new model must say.
    fn save_state(&self) -> Option<Vec<u8>>;
    /// Restores what [`PeripheralModel::save_state`] wrote; `false` when the bytes do not fit this model.
    fn load_state(&mut self, bytes: &[u8]) -> bool;
}

/// The model for a definition peripheral.
#[must_use]
pub fn model_for(definition: &PeripheralDefinition) -> Box<dyn PeripheralModel> {
    match definition {
        PeripheralDefinition::Spindle(s) => Box::new(spindle::SpindleModel::new(s.clone())),
        PeripheralDefinition::Extruder(e) => Box::new(extruder::ExtruderModel::new(e.clone())),
        PeripheralDefinition::Heater(h) => Box::new(heater::HeaterModel::new(&h.peripheral_id)),
        PeripheralDefinition::Fan(f) => Box::new(fan::FanModel::new(&f.peripheral_id, f.max_rpm)),
        PeripheralDefinition::Laser(l) => Box::new(laser::LaserModel::new(l.clone())),
        PeripheralDefinition::Relay(r) => Box::new(relay::RelayModel::new(&r.peripheral_id)),
        other => Box::new(simple::SimpleModel::new(other)),
    }
}

impl Machine {
    pub(crate) fn apply_level(&mut self, b: usize, slot: u8, pin: PinIndex, level: bool, time: SimTime) {
        // Copied out (the models are borrowed mutably below) without a heap allocation per record.
        let uses: SmallVec<[PinUse; 4]> = self.bindings.level_uses(slot, pin).iter().copied().collect();
        if uses.is_empty() {
            self.unbound_pin(b, pin);
            return;
        }
        for use_ in uses {
            let changed =
                self.models[use_.peripheral].on_pin(use_.role, PinValue::Level(use_.active(level)), time);
            self.peripheral_updated(use_.peripheral, changed, time);
        }
    }

    pub(crate) fn apply_duty(&mut self, b: usize, slot: u8, channel: PwmChannel, duty: f32, time: SimTime) {
        let uses: SmallVec<[PinUse; 4]> = self.bindings.duty_uses(slot, channel).iter().copied().collect();
        if uses.is_empty() {
            self.state.boards[b].unbound_pin_events += 1;
            return;
        }
        for use_ in uses {
            let duty = if use_.active_low { 1.0 - duty } else { duty };
            let changed = self.models[use_.peripheral].on_pin(use_.role, PinValue::Duty(duty), time);
            self.peripheral_updated(use_.peripheral, changed, time);
        }
    }

    pub(crate) fn apply_temperature(
        &mut self,
        b: usize,
        slot: u8,
        channel: ThermalChannelIndex,
        celsius: f32,
        heater_on: bool,
        time: SimTime,
    ) {
        let Some(index) = self.bindings.heater(slot, channel) else {
            self.state.boards[b].unbound_pin_events += 1;
            return;
        };
        let changed = self.models[index].on_temperature(celsius, heater_on, time);
        self.peripheral_updated(index, changed, time);
        let extruders: SmallVec<[usize; 4]> = self.hotend_extruders[index].iter().copied().collect();
        for extruder in extruders {
            let changed = self.models[extruder].on_hotend(celsius, time);
            self.peripheral_updated(extruder, changed, time);
        }
    }

    /// Loads a new spool on the extruder `id` (`None`: the configured length). Returns the loaded length, or
    /// `None` when the machine has no such extruder.
    pub fn replace_spool(&mut self, id: &str, length_mm: Option<f64>) -> Option<f64> {
        let index = self.models.iter().position(|m| m.id() == id)?;
        let length = self.models[index].replace_spool(length_mm)?;
        let time = self.state.time;
        self.peripheral_updated(index, true, time);
        Some(length)
    }

    /// Filament fed by an extruder's actuator (one step).
    pub(crate) fn feed_extruder(&mut self, extruder: usize, delta_mm: f64, time: SimTime) {
        let changed = self.models[extruder].on_feed(delta_mm, time);
        self.peripheral_updated(extruder, changed, time);
    }

    /// Advances every model to `time` and copies their states.
    pub(crate) fn advance_peripherals(&mut self, time: SimTime) {
        for (model, state) in self.models.iter_mut().zip(self.state.peripherals.iter_mut()) {
            model.advance(time);
            // The drawbar changes on pin events or motor steps. A clock tick must not
            // replace the motor position with the unused pin model's power-on value.
            if !matches!(state.data, PeripheralData::ToolChanger { .. }) {
                copy_model_state(&mut state.data, model.snapshot());
            }
        }
    }

    /// Counts a level record on a pin with no binding; the first one of each pin per generation is logged
    /// (`Info`, not a warning: boards have many unused pins).
    fn unbound_pin(&mut self, b: usize, pin: PinIndex) {
        let runtime = &mut self.state.boards[b];
        runtime.unbound_pin_events += 1;
        if !runtime.unbound_pins.contains(&pin) {
            runtime.unbound_pins.push(pin);
            let board = runtime.board.as_str().to_owned();
            self.logger.log(LogEvent::Decision {
                topic: "machine.unbound_pin".into(),
                chosen: format!("{board} pin {} ignored", pin.0),
                because: "the machine definition binds no peripheral or input to this pin".into(),
            });
        }
    }

    /// Copies a model's state; emits `PeripheralChanged` when its visible state changed.
    fn peripheral_updated(&mut self, peripheral: usize, changed: bool, time: SimTime) {
        copy_model_state(&mut self.state.peripherals[peripheral].data, self.models[peripheral].snapshot());
        if changed {
            let data = self.state.peripherals[peripheral].data.clone();
            self.out.push(MachineOutput::PeripheralChanged(PeripheralChange { peripheral, time, data }));
        }
    }
}

/// Copies a model's state. A tool changer's content belongs to the machine (see `tool_changer`): only its
/// drawbar comes from the model.
fn copy_model_state(state: &mut PeripheralData, model: PeripheralData) {
    match (state, model) {
        (
            PeripheralData::ToolChanger { drawbar_open, .. },
            PeripheralData::ToolChanger { drawbar_open: open, .. },
        ) => *drawbar_open = open,
        (state, model) => *state = model,
    }
}
