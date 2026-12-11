//! Heater model (spec 03 3.11): displays what the firmware reports. Temperature and heater state come from the
//! firmware's `Temp` records; the heater output's duty (when bound) gives the drive level. The firmware's own
//! thermal model (configured by the generated `simulation.ini`) computes the temperature; the bench never does.
//! `Temp` records carry no target, so `target_known` stays `None`.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_types::SimTime;

/// Heater state.
#[derive(Debug, Clone)]
pub struct HeaterModel {
    id: String,
    celsius: f32,
    level: f32,
    reported: bool,
}

impl HeaterModel {
    /// A heater with no reading yet.
    #[must_use]
    pub fn new(id: &str) -> Self {
        Self { id: id.to_owned(), celsius: 0.0, level: 0.0, reported: false }
    }
}

impl PeripheralModel for HeaterModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(&self.celsius, &self.level, &self.reported)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((celsius, level, reported)) = postcard::from_bytes(bytes) else { return false };
        self.celsius = celsius;
        self.level = level;
        self.reported = reported;
        true
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn on_pin(&mut self, role: PinRole, value: PinValue, _now: SimTime) -> bool {
        if role != PinRole::HeaterOutput {
            return false;
        }
        #[allow(clippy::cast_possible_truncation)]
        let level = value.fraction() as f32;
        let changed = level.to_bits() != self.level.to_bits();
        self.level = level;
        changed
    }

    fn on_temperature(&mut self, celsius: f32, heater_on: bool, _now: SimTime) -> bool {
        let level = f32::from(u8::from(heater_on));
        let changed = !self.reported
            || celsius.to_bits() != self.celsius.to_bits()
            || level.to_bits() != self.level.to_bits();
        self.celsius = celsius;
        self.level = level;
        self.reported = true;
        changed
    }

    fn snapshot(&self) -> PeripheralData {
        PeripheralData::Heater {
            celsius: self.celsius,
            target_known: None,
            level: self.level,
            reported: self.reported,
        }
    }
}
