//! Relay model (spec 03 3.11): on/off from a switched output.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_types::SimTime;

/// Relay state.
#[derive(Debug, Clone)]
pub struct RelayModel {
    id: String,
    on: bool,
}

impl RelayModel {
    /// A released relay.
    #[must_use]
    pub fn new(id: &str) -> Self {
        Self { id: id.to_owned(), on: false }
    }
}

impl PeripheralModel for RelayModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(&self.on,)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((on,)) = postcard::from_bytes(bytes) else { return false };
        self.on = on;
        true
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn on_pin(&mut self, role: PinRole, value: PinValue, _now: SimTime) -> bool {
        if role != PinRole::RelayOutput {
            return false;
        }
        let on = value.is_on();
        let changed = on != self.on;
        self.on = on;
        changed
    }

    fn snapshot(&self) -> PeripheralData {
        PeripheralData::Relay { on: self.on }
    }
}
