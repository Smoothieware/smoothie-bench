//! Laser state model (spec 03 3.11; the burn process is M9): power is `max_power_w · duty`; the laser is on from
//! its enable pin (or, without one, whenever the PWM power is above zero) and fires when on with power.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_config::definition::{LaserDefinition, LaserPowerSource};
use bench_types::SimTime;

/// Laser state.
#[derive(Debug, Clone)]
pub struct LaserModel {
    definition: LaserDefinition,
    on: bool,
    power_w: f64,
}

impl LaserModel {
    /// An idle laser.
    #[must_use]
    pub fn new(definition: LaserDefinition) -> Self {
        Self { definition, on: false, power_w: 0.0 }
    }
}

impl PeripheralModel for LaserModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(&self.on, &self.power_w)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((on, power_w)) = postcard::from_bytes(bytes) else { return false };
        self.on = on;
        self.power_w = power_w;
        true
    }

    fn id(&self) -> &str {
        &self.definition.peripheral_id
    }

    fn on_pin(&mut self, role: PinRole, value: PinValue, _now: SimTime) -> bool {
        let before = (self.on, self.power_w.to_bits());
        match role {
            PinRole::LaserEnable => self.on = value.is_on(),
            PinRole::LaserPower => {
                self.power_w = value.fraction() * self.definition.max_power_w;
                if self.definition.enable_pin.is_none()
                    && matches!(self.definition.power_source, LaserPowerSource::Pwm { .. })
                {
                    self.on = self.power_w > 0.0;
                }
            }
            _ => return false,
        }
        before != (self.on, self.power_w.to_bits())
    }

    fn snapshot(&self) -> PeripheralData {
        PeripheralData::Laser { on: self.on, power_w: self.power_w, firing: self.on && self.power_w > 0.0 }
    }
}
