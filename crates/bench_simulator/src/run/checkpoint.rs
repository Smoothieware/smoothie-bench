//! The state of a session between two journal items, so recovery can continue from it instead of replaying
//! the whole journal. The definition in force travels with the state: loading configures it first and then
//! overlays what applying the journal had built.
use super::path::PathTrace;
use super::probes::{ProbeLog, ProbeTrack};
use super::Simulation;
use crate::boards::BoardTrack;
use crate::sink::ReturnOp;
use crate::snapshot::WarningLog;
use crate::timeline::Timeline;
use bench_config::SimulatorSetup;
use bench_types::api::ProbePacing;
use bench_types::snapshot::{RecordingStatus, SessionState, SnapshotCounters};
use bench_types::ToolId;
use bench_wire::event::EventPosition;
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Sections {
    setup_json: String,
    machine: Vec<u8>,
    workpiece: Vec<u8>,
    session: Vec<u8>,
}

/// The session's own fields: borrowed when written, owned when read; the field order is the format.
/// The counters without the warning count, which every snapshot takes from the warning log.
mod counters_state {
    use bench_types::snapshot::SnapshotCounters;
    use serde::{Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(counters: &SnapshotCounters, serializer: S) -> Result<S::Ok, S::Error> {
        let kept = SnapshotCounters { warnings: 0, ..counters.clone() };
        crate::state_json::serialize(&kept, serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SnapshotCounters, D::Error> {
        crate::state_json::deserialize(deserializer)
    }
}

macro_rules! session_fields {
    ($($field:ident: $type:ty $(, $with:literal)?;)*) => {
        #[derive(Serialize)]
        struct Written<'a> {
            warnings: WarningLog,
            $($(#[serde(with = $with)])? $field: &'a $type,)*
        }

        #[derive(Deserialize)]
        #[cfg_attr(test, derive(Serialize))]
        struct Read {
            warnings: WarningLog,
            $($(#[serde(with = $with)])? $field: $type,)*
        }

        /// Which session fields differ between two states.
        #[cfg(test)]
        fn differing_fields(a: &[u8], b: &[u8]) -> Vec<&'static str> {
            let (a, b): (Read, Read) = (postcard::from_bytes(a).unwrap(), postcard::from_bytes(b).unwrap());
            let mut names = Vec::new();
            let same = |a: postcard::Result<Vec<u8>>, b: postcard::Result<Vec<u8>>| a.unwrap() == b.unwrap();
            if !same(postcard::to_stdvec(&a), postcard::to_stdvec(&b)) {
                $(
                    #[allow(non_camel_case_types)]
                    #[derive(Serialize)]
                    struct $field<'a>($(#[serde(with = $with)])? &'a $type);
                    if !same(postcard::to_stdvec(&$field(&a.$field)), postcard::to_stdvec(&$field(&b.$field))) {
                        names.push(stringify!($field));
                    }
                )*
                if !same(postcard::to_stdvec(&a.warnings), postcard::to_stdvec(&b.warnings)) {
                    names.push("warnings");
                }
            }
            names
        }

        impl Simulation {
            fn save_session(&self) -> Option<Vec<u8>> {
                postcard::to_stdvec(&Written {
                    warnings: self.warnings.portable(),
                    $($field: &self.$field,)*
                })
                .ok()
            }

            fn load_session_state(&mut self, bytes: &[u8]) -> bool {
                let Ok(read) = postcard::from_bytes::<Read>(bytes) else { return false };
                self.warnings.adopt(read.warnings);
                $(self.$field = read.$field;)*
                true
            }
        }
    };
}

session_fields! {
    input_history_epoch: u64;
    published_input_revision: u64;
    initial_motion: Option<bench_machine::Baseline>;
    failed: Option<String>;
    boards: Vec<BoardTrack>;
    detached_drops: BTreeMap<u8, u64>;
    paused: bool;
    restart_answer_required: bool;
    speed: f64;
    counters: SnapshotCounters, "counters_state";
    pending: BTreeMap<u8, Vec<ReturnOp>>;
    source_event: Option<EventPosition>;
    recording: Option<RecordingStatus>, "crate::state_json";
    snapshot_id: u64;
    state: SessionState;
    path: PathTrace;
    probes: BTreeMap<String, ProbeTrack>;
    probe_results: ProbeLog;
    hand_tool: Option<Option<ToolId>>;
    probe_pacing_mode: ProbePacing;
    timeline: Timeline;
    first_grant_sent: bool;
    return_path_reported: bool;
}

impl Simulation {
    /// The setup in force, as the definition message that would configure it.
    #[must_use]
    pub(crate) fn setup_json(&self) -> Option<String> {
        let loaded = self.setup.as_ref()?;
        SimulatorSetup {
            machine_revision: loaded.machine_revision,
            boards: loaded.boards.clone(),
            definition: loaded.definition.as_ref().clone(),
        }
        .to_json()
        .ok()
    }

    /// Forgets everything but the settings given before the first `Configure`.
    pub(crate) fn rebuild_empty(&mut self) {
        let mut empty = Simulation::new(&self.machine_id, self.generation, self.logger.clone());
        empty.restart_policy = self.restart_policy;
        empty.strict_compatibility = self.strict_compatibility;
        empty.mesh_data_dir = std::mem::take(&mut self.mesh_data_dir);
        std::mem::swap(&mut empty.flow, &mut self.flow);
        std::mem::swap(&mut empty.host, &mut self.host);
        empty.host.remove_stock();
        *self = empty;
    }

    /// The simulation's changeable state, taken between two journal items; `None` if it has no machine or some
    /// part cannot be written.
    #[must_use]
    pub fn save_state(&self) -> Option<Vec<u8>> {
        if !self.segments.is_empty() {
            return None;
        }
        let mut bytes = postcard::to_stdvec(&Sections {
            setup_json: self.setup_json()?,
            machine: self.machine.as_ref()?.save_state()?,
            workpiece: self.host.save_state()?,
            session: self.save_session()?,
        })
        .ok()?;
        // The part trace follows the sections, so checkpoints written before it existed still load.
        bytes.extend(postcard::to_stdvec(&self.part_trace).ok()?);
        Some(bytes)
    }

    /// Restores [`Simulation::save_state`] into a simulation that has the same settings and libraries.
    ///
    /// # Errors
    /// The part that did not fit; the simulation may be partly restored and must be rebuilt.
    pub fn load_state(&mut self, generation: u32, bytes: &[u8]) -> Result<(), &'static str> {
        let (read, trailing): (Sections, &[u8]) =
            postcard::take_from_bytes(bytes).map_err(|_| "its layout is unknown")?;
        let machine_id = self.machine_id.clone();
        self.configure(&machine_id, generation, &read.setup_json);
        if !self.machine.as_mut().is_some_and(|machine| machine.load_state(&read.machine)) {
            return Err("its machine state does not fit this machine");
        }
        if !self.host.load_state(&read.workpiece) {
            return Err("its workpiece or process state does not fit this machine");
        }
        if !self.load_session_state(&read.session) {
            return Err("its session state could not be decoded");
        }
        self.part_trace = postcard::from_bytes(trailing)
            .unwrap_or_else(|_| super::inspect::PartTrace::restored_without_history());
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn differences(a: &[u8], b: &[u8]) -> Vec<&'static str> {
    let (a, b): (Sections, Sections) = (postcard::from_bytes(a).unwrap(), postcard::from_bytes(b).unwrap());
    let mut names = differing_fields(&a.session, &b.session);
    for (name, same) in [
        ("setup", a.setup_json == b.setup_json),
        ("machine", a.machine == b.machine),
        ("workpiece", a.workpiece == b.workpiece),
    ] {
        if !same {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
mod tests;
