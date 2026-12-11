//! Fan model (spec 03 3.11): duty from a PWM or switched output; rpm for display is `duty · max_rpm`.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_types::SimTime;

/// Fan state.
#[derive(Debug, Clone)]
pub struct FanModel {
    id: String,
    max_rpm: f64,
    duty: f32,
}

impl FanModel {
    /// A stopped fan.
    #[must_use]
    pub fn new(id: &str, max_rpm: f64) -> Self {
        Self { id: id.to_owned(), max_rpm, duty: 0.0 }
    }
}

impl PeripheralModel for FanModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(&self.duty,)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((duty,)) = postcard::from_bytes(bytes) else { return false };
        self.duty = duty;
        true
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn on_pin(&mut self, role: PinRole, value: PinValue, _now: SimTime) -> bool {
        if role != PinRole::FanOutput {
            return false;
        }
        #[allow(clippy::cast_possible_truncation)]
        let duty = value.fraction() as f32;
        let changed = duty.to_bits() != self.duty.to_bits();
        self.duty = duty;
        changed
    }

    fn snapshot(&self) -> PeripheralData {
        PeripheralData::Fan { duty: self.duty, rpm: f64::from(self.duty) * self.max_rpm }
    }
}
