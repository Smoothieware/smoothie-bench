//! Canonical event hash for determinism checks (plan 02 step 2.10): SHA-256 over a fixed binary form of each event.
use crate::event::{BenchEvent, BenchEventKind as K};
use sha2::{Digest, Sha256};

/// Incremental hasher.
#[derive(Default)]
pub struct EventHasher {
    inner: Sha256,
    /// Events hashed.
    pub count: u64,
}

impl EventHasher {
    /// A fresh hasher.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn put(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    /// Adds one event.
    pub fn add(&mut self, event: &BenchEvent) {
        self.count += 1;
        self.put(&[event.board]);
        self.put(&event.generation.to_le_bytes());
        self.put(&event.time.0.to_le_bytes());
        // Variant name plus a canonical JSON of the payload: field order is fixed by the type declarations.
        let (name, body) = match &event.kind {
            K::Step { actuator, positive } => ("step", format!("{},{}", actuator.0, positive)),
            other => (variant(other), serde_json::to_string(other).unwrap_or_default()),
        };
        self.put(name.as_bytes());
        self.put(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_le_bytes());
        self.put(body.as_bytes());
    }

    /// Final digest as lower-case hex.
    #[must_use]
    pub fn finish(self) -> String {
        use std::fmt::Write;
        self.inner.finalize().iter().fold(String::new(), |mut acc, b| {
            let _ = write!(acc, "{b:02x}");
            acc
        })
    }
}

fn variant(kind: &K) -> &'static str {
    match kind {
        K::Hello { .. } => "hello",
        K::DeclarationsReset => "reset",
        K::ActuatorDeclared(_) => "actuator",
        K::PinDeclared(_) => "pin_decl",
        K::ThermalChannelDeclared(_) => "thermal_decl",
        K::PwmDeclared { .. } => "pwm_decl",
        K::Step { .. } => "step",
        K::Move(_) => "move",
        K::NetSteps { .. } => "net_steps",
        K::PinLevel { .. } => "pin",
        K::Duty { .. } => "duty",
        K::Temperature { .. } => "temp",
        K::ToolSelected { .. } => "tool",
        K::InputApplied { .. } => "input_applied",
        K::InputReleased { .. } => "input_released",
        K::InputObservation(_) => "input_observation",
        K::ProbeCycle { .. } => "probe_cycle",
        K::HomingCycle { .. } => "homing_cycle",
        K::HomingDebounce { .. } => "homing_debounce",
        K::PaceReport { .. } => "pace",
        K::FullState(_) => "state",
        K::Dropped { .. } => "dropped",
        K::PacketRejected { .. } => "rejected",
        K::Unexpected { .. } => "unexpected",
    }
}
