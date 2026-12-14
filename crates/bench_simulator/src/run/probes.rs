//! Geometry-driven probe feedback and grant pacing.
mod asset;
mod geometry;
mod history;
mod release;
mod rotational;
mod scene;
mod stock_shapes;
mod sweep;
mod switch;
mod target;
mod translated;
use super::{dispatch, push_contextual_warning, Simulation};
use crate::boards::{BoardTrack, ProbeCycle};
use crate::precision_host::ProbeWindowSample;
pub(super) use asset::CollisionMeshes;
use bench_config::definition::{Attachment, PeripheralDefinition, ProbeDefinition, ToolKind};
use bench_config::tool_library::ToolLibrary;
use bench_machine::machine::MachineOutput;
use bench_machine::peripherals::binding::{pin_key, PinKey};
use bench_machine::state::InputAuthority;
use bench_machine::{Machine, PeripheralData};
use bench_types::api::{ProbePacing, ProbeResult, ProbeSource, ProbeTiming, ToolSetterResult};
use bench_types::snapshot::{BoardPhase, CommandError};
use bench_types::timeline::MarkerKind;
use bench_types::warning::{
    WarningContext, PROBE_ARMED_WHILE_CUTTING, PROBE_CRASH, PROBE_LATE_EDGE, PROBE_NO_CONTACT,
};
use bench_types::{Isometry3, SimTime, Warning, WarningSeverity};
use history::ProbeDelivery;
pub(super) use history::ProbeLog;
use scene::{SamplePose, Scene, SensorGeometry};
pub(super) use stock_shapes::StockProbeMesh;
use switch::{ContactDetail, ContactTracker, Stroke, Switch, Timing};
mod part;

const RELEASE_CLEARANCE_MM: f64 = 0.05;
const LOOKAHEAD_SECONDS: f64 = 0.1;
/// Largest grant while a probing move is armed: a grant cannot be taken back, so it must not reach
/// further than the warning the approach distance gives before contact.
pub(super) const ARMED_WINDOW_US: u64 = (LOOKAHEAD_SECONDS * 1_000_000.0) as u64;
const OVERSHOOT_TOLERANCE_MM: f64 = 0.002;

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
struct ProbeApproach {
    cycle: Option<(Option<u32>, u32)>,
    engaged: bool,
    forecast_us: Option<u64>,
    /// The probe touched something during this cycle.
    contacted: bool,
}

impl ProbeApproach {
    fn set_cycle(&mut self, cycle: Option<(Option<u32>, u32)>) {
        if self.cycle != cycle {
            *self = Self { cycle, ..Self::default() };
        }
    }

    fn update_distance(&mut self, approach_mm: Option<f64>, feed_um_s: u32) -> f64 {
        let feed_mm_s = f64::from(feed_um_s) / 1000.0;
        let trigger = 0.5_f64.max(feed_mm_s * LOOKAHEAD_SECONDS);
        let release_distance = if self.engaged { 2.0 * trigger } else { trigger };
        self.engaged = approach_mm.is_none_or(|distance| distance <= release_distance);
        trigger
    }
}

fn deployed(probe: &ProbeDefinition, boards: &[BoardTrack]) -> bool {
    let Some(pin) = &probe.deploy_pin else { return true };
    let board = match &pin.board {
        Some(id) => boards.iter().find(|board| &board.board == id),
        None => boards.first().filter(|_| boards.len() == 1),
    };
    let Some((PinKey::Gpio(index), inverted)) = pin_key(&pin.pin) else { return false };
    board.and_then(|board| board.pin_levels[usize::from(index.0)]).is_some_and(|level| level != inverted)
}

fn occupied_spindle_mount<'a>(machine: &'a Machine, tools: &ToolLibrary) -> Option<&'a str> {
    let active = tools.get(machine.state().active_tool.as_ref()?)?;
    if active.kind == ToolKind::ProbeTip {
        return None;
    }
    // The active tool and tool-tip pose currently belong to the first configured mount.
    let mount = &machine.definition().tools.first()?.mount_id;
    machine.definition().peripherals.iter().find_map(|peripheral| {
        let PeripheralDefinition::Spindle(spindle) = peripheral else { return None };
        if &spindle.tool_mount != mount {
            return None;
        }
        match machine.state().peripheral(&spindle.peripheral_id) {
            Some(PeripheralData::Spindle { on: true, rpm_target, .. }) if *rpm_target > 0.0 => {
                Some(mount.as_str())
            }
            _ => None,
        }
    })
}

fn uses_tool_mount(machine: &Machine, probe: &ProbeDefinition, mount: &str) -> bool {
    if probe.attached_to != mount {
        return false;
    }
    // Like the pose lookup, an explicit attachment takes precedence over a mount with the same id.
    machine
        .definition()
        .tree
        .links
        .iter()
        .flat_map(|link| &link.attachments)
        .find(|attachment| attachment.reference_id() == mount)
        .is_none_or(|attachment| matches!(attachment, Attachment::ToolMount { .. }))
}

fn armed_cycle(
    board: &BoardTrack,
    machine: &bench_machine::Machine,
    probe: &ProbeDefinition,
) -> Option<ProbeCycle> {
    let cycle = board.probe_cycle?;
    let input = machine.state().inputs.iter().find(|input| input.input_id == probe.input)?;
    (input.board == board.board && input.pin == Some(cycle.pin) && input.authority == InputAuthority::Model)
        .then_some(cycle)
}

fn edge_timing(
    board: &BoardTrack,
    pacing_mode: ProbePacing,
    feed_um_s: Option<u32>,
    due: u64,
    now: u64,
) -> Option<ProbeTiming> {
    let ceiling = board.granted_us;
    if board.phase != BoardPhase::Running || board.grant_window_us == 0 || now > ceiling {
        return None;
    }
    let lateness_us = ceiling.saturating_sub(due);
    let feed_mm_per_us = feed_um_s.filter(|&feed| feed > 0).map(|feed| f64::from(feed) / 1_000_000_000.0);
    let applied_from_us = if board.held_limit_us == Some(ceiling) { ceiling } else { now };
    Some(ProbeTiming {
        pacing_mode,
        applied_from_us,
        applied_until_us: ceiling,
        lateness_us,
        error_mm: feed_mm_per_us.map(|feed| lateness_us as f64 * feed),
        error_budget_mm: feed_mm_per_us.map(|feed| board.grant_window_us.max(lateness_us) as f64 * feed),
        applied_at_us: None,
        first_read_at_us: None,
    })
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProbeSample {
    pose: SamplePose,
    time: SimTime,
    revision: (u32, usize),
    obstacles: Vec<Isometry3>,
    deployed: bool,
    measured_tool: Option<String>,
}

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ProbeTrack {
    sample: Option<ProbeSample>,
    contact: ContactTracker,
    switch: Switch,
    approach: ProbeApproach,
}

fn travel_for_contact(probe: &ProbeDefinition, counter: u64) -> f64 {
    // Stable for the same probe and sequence of contacts on replay. Never activate before physical contact.
    let key = probe.probe_id.bytes().fold(counter ^ 0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    });
    let bits = (key ^ (key >> 32)) as u32;
    let unit = f64::from(bits) / f64::from(u32::MAX);
    (probe.trigger_travel_mm + (2.0 * unit - 1.0) * probe.repeatability_mm).max(0.0)
}

fn time_at(from: SimTime, to: SimTime, fraction: f64) -> SimTime {
    let duration = to.0.saturating_sub(from.0);
    SimTime(from.0 + ((duration as f64 * fraction).ceil() as u64).min(duration))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_timing_uses_the_grant_in_force_for_both_pacing_modes() {
        let mut board = BoardTrack::new(bench_types::BoardId::from_index(0), 0, 1, false);
        let due = 1_000;
        for feed in [5_000, 20_000] {
            for (mode, window, late) in
                [(ProbePacing::Lockstep, 50, 30), (ProbePacing::Lookahead, 100_000, 90_000)]
            {
                let held = mode == ProbePacing::Lockstep;
                board.granted_us = due + late;
                board.grant_window_us = window;
                board.held_limit_us = held.then_some(board.granted_us);
                let now = if held { board.granted_us } else { due + 1 };
                let timing = edge_timing(&board, mode, Some(feed), due, now).unwrap();
                assert_eq!(timing.applied_from_us, now);
                assert_eq!(timing.applied_until_us, board.granted_us);
                assert_eq!(timing.lateness_us, late);
                let expected_error = (late * u64::from(feed)) as f64 / 1e9;
                let expected_budget = (window * u64::from(feed)) as f64 / 1e9;
                assert!((timing.error_mm.unwrap() - expected_error).abs() < 1e-12);
                assert!((timing.error_budget_mm.unwrap() - expected_budget).abs() < 1e-12);
            }
        }
        board.restart(2);
        assert!(edge_timing(&board, ProbePacing::Lockstep, Some(5_000), due, due).is_none());
    }
}
