//! The machine definition and its boards, as the main process sends them in `Configure` (plan 03 step 3.11:
//! the definition comes from main when it spawns the simulator; nothing selects one by comparing configuration
//! text). A definition with error findings is not started.
use bench_config::{BoardDefinition, MachineDefinition, SimulatorSetup};
use bench_machine::{Machine, MachineError};
use bench_types::BenchLogger;
use std::sync::Arc;

/// A parsed setup.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The machine.
    pub definition: Arc<MachineDefinition>,
    /// Library revision when known.
    pub machine_revision: Option<u64>,
    /// Its boards.
    pub boards: Vec<BoardDefinition>,
}

/// Parses `ConfigureSim::definition_json`; `Ok(None)` when it is empty (a simulator without a machine model
/// reads and paces its boards only).
///
/// # Errors
/// The parse error text.
pub fn parse(definition_json: &str) -> Result<Option<Loaded>, String> {
    Ok(SimulatorSetup::from_json(definition_json)?.map(|setup| Loaded {
        definition: Arc::new(setup.definition),
        machine_revision: setup.machine_revision,
        boards: setup.boards,
    }))
}

/// Builds the machine; the error text names the findings when validation fails.
///
/// # Errors
/// Validation findings, or a solver or tree that cannot be built.
pub fn build(loaded: &Loaded, logger: Arc<dyn BenchLogger>) -> Result<Machine, String> {
    Machine::new(Arc::clone(&loaded.definition), &loaded.boards, logger).map_err(|error| match error {
        MachineError::Invalid(ref findings) => {
            let codes: Vec<String> = findings.iter().map(|f| format!("{} at {}", f.code, f.path)).collect();
            format!("{error}: {}", codes.join(", "))
        }
        other => other.to_string(),
    })
}
