//! Pin binding table (spec 03 3.8): which peripheral a firmware pin, PWM channel or thermal channel of which
//! board drives. Rebuilt whenever a board's declarations change.
use crate::declarations::Declarations;
use bench_config::definition::{PeripheralDefinition, PinRef};
use bench_config::pin_syntax::{PinSignal, SmoothiePin};
use bench_config::MachineDefinition;
use bench_ingest::event::{PwmChannel, ThermalChannelIndex};
use bench_types::{BoardId, PinIndex};
use std::collections::HashMap;

/// What a bound pin means for its peripheral.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRole {
    /// Spindle on/off.
    SpindleEnable,
    /// Spindle direction (active = counter-clockwise).
    SpindleDirection,
    /// Spindle speed command.
    SpindleSpeed,
    /// Laser on/off.
    LaserEnable,
    /// Laser power command.
    LaserPower,
    /// Fan output.
    FanOutput,
    /// Relay output.
    RelayOutput,
    /// Heater output.
    HeaterOutput,
    /// Tool changer drawbar (active = released).
    Drawbar,
    /// Gripper vacuum.
    Vacuum,
    /// Servo PWM.
    ServoPwm,
    /// Feeder advance.
    FeederAdvance,
    /// Inputs and pins the model does not act on (laser interlock, tool-present input, sensor channel, valve).
    Ignored,
}

/// One use of a pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinUse {
    /// Index into `MachineDefinition::peripherals`.
    pub peripheral: usize,
    /// Meaning.
    pub role: PinRole,
    /// The device is active on a low electrical level: the pin's `!` modifier XOR the binding's `inverted`.
    pub active_low: bool,
}

impl PinUse {
    /// Whether the device is active for an electrical level.
    #[must_use]
    pub fn active(&self, level: bool) -> bool {
        level != self.active_low
    }
}

/// A pin name reduced to what identifies the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PinKey {
    /// GPIO line.
    Gpio(PinIndex),
    /// Hardware PWM timer and channel.
    Pwm(u8, u8),
    /// ADC1 channel.
    Adc(u8),
}

/// Parses a pin name to its key and `!` modifier; `None` for `nc` and invalid names.
#[must_use]
pub fn pin_key(text: &str) -> Option<(PinKey, bool)> {
    let pin = SmoothiePin::parse_any(text).ok()?;
    let key = match pin.signal {
        PinSignal::Gpio { port, number } => {
            PinKey::Gpio(PinIndex((u8::try_from(port).ok()? - b'A') * 16 + number))
        }
        PinSignal::Pwm { timer, channel } => PinKey::Pwm(timer, channel),
        PinSignal::Adc { channel } => PinKey::Adc(channel),
        PinSignal::NotConnected => return None,
    };
    Some((key, pin.inverted))
}

/// Lookup tables from firmware records to peripherals.
#[derive(Debug, Clone, Default)]
pub struct PinBindingTable {
    levels: HashMap<(u8, PinIndex), Vec<PinUse>>,
    duties: HashMap<(u8, PwmChannel), Vec<PinUse>>,
    heaters: HashMap<(u8, ThermalChannelIndex), usize>,
}

impl PinBindingTable {
    /// Builds the table; `declarations` gives each board slot's current declarations.
    #[must_use]
    pub fn build(
        def: &MachineDefinition,
        default_board: &BoardId,
        declarations: &[(u8, &Declarations)],
    ) -> Self {
        let mut table = Self::default();
        let slot_of = |pin: &PinRef| pin.board.as_ref().unwrap_or(default_board).index();
        for (index, peripheral) in def.peripherals.iter().enumerate() {
            for (path, pin) in peripheral.pins() {
                let Some((key, bang)) = pin_key(&pin.pin) else { continue };
                let slot = slot_of(pin);
                let extra = def.pin_bindings.iter().any(|b| {
                    b.inverted
                        && slot_of(&b.pin) == slot
                        && pin_key(&b.pin.pin).is_some_and(|(other, _)| other == key)
                });
                let use_ =
                    PinUse { peripheral: index, role: role_of(peripheral, path), active_low: bang != extra };
                match key {
                    PinKey::Gpio(pin_index) => {
                        table.levels.entry((slot, pin_index)).or_default().push(use_);
                        // Boards that name pins by port (Makera) declare their PWM channels by the pin itself.
                        let name = pin.pin.trim_start_matches('!').trim_end_matches(['!', '^', 'v', '-', 'o']);
                        let declared = declarations
                            .iter()
                            .find(|(s, _)| *s == slot)
                            .and_then(|(_, d)| d.pwm_channel(name));
                        if let Some(channel) = declared {
                            table.duties.entry((slot, channel)).or_default().push(use_);
                        }
                    }
                    PinKey::Pwm(timer, channel) => {
                        let declared = declarations
                            .iter()
                            .find(|(s, _)| *s == slot)
                            .and_then(|(_, d)| d.pwm_channel(&format!("PWM{timer}_{channel}")));
                        let channel = declared.unwrap_or(PwmChannel((timer - 1) * 4 + (channel - 1)));
                        table.duties.entry((slot, channel)).or_default().push(use_);
                    }
                    PinKey::Adc(_) => {}
                }
            }
        }
        for (slot, decl) in declarations {
            for channel in &decl.thermal {
                let sensor = pin_key(&channel.sensor).map(|(k, _)| k);
                let heater_pin = pin_key(&channel.heater_pin).map(|(k, _)| k);
                let found = def.peripherals.iter().position(|p| match p {
                    PeripheralDefinition::Heater(h) => {
                        slot_of(&h.heater_pin) == *slot
                            && ((sensor.is_some()
                                && pin_key(&h.sensor_channel.pin).map(|(k, _)| k) == sensor)
                                || (heater_pin.is_some()
                                    && pin_key(&h.heater_pin.pin).map(|(k, _)| k) == heater_pin))
                    }
                    _ => false,
                });
                if let Some(index) = found {
                    table.heaters.insert((*slot, channel.channel), index);
                }
            }
        }
        table
    }

    /// Uses of a GPIO pin of a board.
    #[must_use]
    pub fn level_uses(&self, slot: u8, pin: PinIndex) -> &[PinUse] {
        self.levels.get(&(slot, pin)).map_or(&[], Vec::as_slice)
    }

    /// Uses of a PWM channel of a board.
    #[must_use]
    pub fn duty_uses(&self, slot: u8, channel: PwmChannel) -> &[PinUse] {
        self.duties.get(&(slot, channel)).map_or(&[], Vec::as_slice)
    }

    /// The heater peripheral measured by a thermal channel of a board.
    #[must_use]
    pub fn heater(&self, slot: u8, channel: ThermalChannelIndex) -> Option<usize> {
        self.heaters.get(&(slot, channel)).copied()
    }
}

fn role_of(peripheral: &PeripheralDefinition, path: &str) -> PinRole {
    match (peripheral, path) {
        (PeripheralDefinition::Spindle(_), "enable_pin") => PinRole::SpindleEnable,
        (PeripheralDefinition::Spindle(_), "direction_pin") => PinRole::SpindleDirection,
        (PeripheralDefinition::Spindle(_), _) => PinRole::SpindleSpeed,
        (PeripheralDefinition::Laser(_), "enable_pin") => PinRole::LaserEnable,
        (PeripheralDefinition::Laser(_), "power_source/pwm/pin") => PinRole::LaserPower,
        (PeripheralDefinition::Fan(_), _) => PinRole::FanOutput,
        (PeripheralDefinition::Relay(_), _) => PinRole::RelayOutput,
        (PeripheralDefinition::Heater(_), "heater_pin") => PinRole::HeaterOutput,
        (PeripheralDefinition::ToolChanger(_), "drawbar_pin") => PinRole::Drawbar,
        (PeripheralDefinition::Gripper(_), "vacuum_pin") => PinRole::Vacuum,
        (PeripheralDefinition::Servo(_), _) => PinRole::ServoPwm,
        (PeripheralDefinition::Feeder(_), _) => PinRole::FeederAdvance,
        _ => PinRole::Ignored,
    }
}
