//! Per-board generation tracking of the simulator loop (plan 03 step 3.11): `Hello`, declarations, buffering of
//! records that arrive before the declarations are complete, `Dropped` and pace reports.
//!
//! Declarations are complete when, after a `Hello`, the board sends a record with a later simulated time, or the
//! record source runs dry (the firmware sends `Hello`, its declarations and a full state in one poll, spec 02, and
//! then waits for its first grant, so a quiet source means the poll's records have all arrived).
use bench_ingest::event::{BenchEvent, BenchEventKind, EventPosition, Generation, HomingMotion};
use bench_machine::{Declarations, InputOverride};
use bench_types::snapshot::{BoardDeclarationsView, DeclaredMotorView};
use bench_types::snapshot::{BoardPhase, BoardSessionView};
use bench_types::{BoardId, PinIndex, SimTime};
use std::collections::VecDeque;

/// Records buffered per board before its declarations complete (plan 03 step 3.11).
pub const MAX_BUFFERED: usize = 100_000;

/// What to do with one record of a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// Apply it to the machine now.
    Apply,
    /// Kept for later (or absorbed as a declaration).
    Held,
    /// Declarations are complete: finish the generation first, then apply this record.
    CompleteThenApply,
}

/// A probe command announced by the firmware before issuing its motion.
#[derive(Debug, Clone, Copy)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct ProbeCycle {
    pub(crate) pin: PinIndex,
    pub(crate) token: u32,
    pub(crate) feed_um_s: u32,
    pub(crate) ready: bool,
}

#[derive(Debug, Clone, Copy)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct HomingCycle {
    pub(crate) token: u32,
    pub(crate) motion: HomingMotion,
    pub(crate) ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
enum Rejoin {
    Hello,
    State,
    Pace,
}

/// One board as the simulator loop sees it.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // independent flags
#[derive(serde::Serialize, serde::Deserialize)]
pub struct BoardTrack {
    /// Board id.
    pub board: BoardId,
    /// Pipeline slot (the board index).
    pub slot: u8,
    /// Handshake phase.
    pub phase: BoardPhase,
    /// Generation of the records being read.
    pub generation: Option<Generation>,
    /// Declarations accumulated since attach or the last restart.
    pub declarations: Declarations,
    buffer: VecDeque<BenchEvent>,
    hello_time: Option<SimTime>,
    /// Records received.
    pub records: u64,
    /// Records lost (firmware `Dropped` and buffer overflow).
    pub dropped: u64,
    /// Part of the stream is uncertain.
    pub uncertain: bool,
    /// Latest simulated time seen, µs.
    pub sim_time_us: u64,
    /// Latest full-state event admitted in this firmware generation.
    pub last_full_state_us: Option<u64>,
    /// Limit of the last grant sent, µs.
    pub granted_us: u64,
    /// Window in force when the last grant was issued.
    pub(crate) grant_window_us: u64,
    /// Actual board time at the latest pace report, distinct from the acknowledged limit.
    pub(crate) reported_at_us: Option<u64>,
    /// Latest held pace report, cleared when the board is seen running.
    pub(crate) held_limit_us: Option<u64>,
    pub(crate) probe_cycle: Option<ProbeCycle>,
    pub(crate) homing_cycle: Option<HomingCycle>,
    pub(crate) endstop_edges: Vec<(InputOverride, Option<EventPosition>)>,
    #[serde(with = "pin_levels")]
    pub(crate) pin_levels: [Option<bool>; 256],
    /// Maximum grant for the active single step, if any.
    pub(crate) step_target_us: Option<u64>,
    pub(crate) boot_compatible: Option<bool>,
    pub(crate) declarations_compatible: bool,
    /// A previous generation ran (the session shows `board_restarting` until this one runs).
    pub restarted: bool,
    gated: bool,
    rejoin: Option<Rejoin>,
}

impl BoardTrack {
    /// A board just attached; `gated` is false in passthrough mode (no machine: records are not held).
    pub fn new(board: BoardId, slot: u8, generation: Generation, gated: bool) -> Self {
        Self {
            board,
            slot,
            phase: if gated { BoardPhase::AwaitingHello } else { BoardPhase::Running },
            generation: Some(generation),
            declarations: Declarations::default(),
            buffer: VecDeque::new(),
            hello_time: None,
            records: 0,
            dropped: 0,
            uncertain: false,
            sim_time_us: 0,
            last_full_state_us: None,
            granted_us: 0,
            grant_window_us: 0,
            reported_at_us: None,
            held_limit_us: None,
            probe_cycle: None,
            homing_cycle: None,
            endstop_edges: Vec::new(),
            pin_levels: [None; 256],
            step_target_us: None,
            boot_compatible: None,
            declarations_compatible: true,
            restarted: false,
            gated,
            rejoin: None,
        }
    }

    /// A new firmware generation: the old buffer and declarations are dropped, grants start again from zero.
    pub fn restart(&mut self, generation: Generation) {
        self.restarted |= self.generation.is_some() && self.phase == BoardPhase::Running;
        self.generation = Some(generation);
        self.phase = if self.gated { BoardPhase::AwaitingHello } else { BoardPhase::Running };
        self.declarations = Declarations::default();
        self.buffer.clear();
        self.hello_time = None;
        self.last_full_state_us = None;
        self.granted_us = 0;
        self.grant_window_us = 0;
        self.reported_at_us = None;
        self.held_limit_us = None;
        self.probe_cycle = None;
        self.homing_cycle = None;
        self.endstop_edges.clear();
        self.pin_levels.fill(None);
        self.step_target_us = None;
        self.boot_compatible = None;
        self.declarations_compatible = true;
        self.rejoin = None;
    }

    pub(crate) fn wait_for_rejoin(&mut self) {
        if self.gated && self.phase == BoardPhase::Running {
            self.rejoin = Some(Rejoin::Hello);
        }
    }

    pub(crate) fn is_rejoining(&self) -> bool {
        self.rejoin.is_some()
    }

    /// Switches between gated (a machine is loaded) and passthrough; a gated board waits for a new `Hello`.
    pub fn set_gated(&mut self, gated: bool) {
        self.gated = gated;
        if let Some(generation) = self.generation {
            let compatible = self.boot_compatible;
            self.restart(generation);
            self.boot_compatible = compatible;
        }
    }

    /// Counts the record and decides what to do with it. Returns the overflow count when the buffer was full
    /// (the oldest record was dropped).
    pub fn admit(&mut self, event: &BenchEvent) -> (Admit, u64) {
        self.records += 1;
        self.sim_time_us = self.sim_time_us.max(event.time.0);
        match (self.rejoin, &event.kind) {
            (Some(Rejoin::Hello), BenchEventKind::Hello { .. }) => {
                // The reply repeats the current arm only if one is still active.
                self.probe_cycle = None;
                self.homing_cycle = None;
                self.endstop_edges.clear();
                self.rejoin = Some(Rejoin::State);
            }
            (Some(Rejoin::State), BenchEventKind::FullState(_)) => self.rejoin = Some(Rejoin::Pace),
            (Some(Rejoin::Pace), BenchEventKind::PaceReport { limit, .. }) => {
                self.granted_us = limit.0;
                self.rejoin = None;
            }
            _ => {}
        }
        match &event.kind {
            BenchEventKind::Dropped { count } => {
                self.dropped += u64::from(*count);
                self.uncertain = true;
            }
            BenchEventKind::PacketRejected { .. } => self.uncertain = true,
            BenchEventKind::PinLevel { pin, level } => self.pin_levels[usize::from(pin.0)] = Some(*level),
            BenchEventKind::FullState(_) => self.last_full_state_us = Some(event.time.0),
            BenchEventKind::PaceReport { limit, held, .. } => {
                self.reported_at_us = Some(event.time.0);
                self.held_limit_us = held.then_some(limit.0);
            }
            BenchEventKind::ProbeCycle { pin, token, feed_um_s } => {
                if let Some(feed_um_s) = feed_um_s {
                    self.homing_cycle = None;
                    if self.probe_cycle.is_none_or(|cycle| cycle.token != *token || cycle.pin != *pin) {
                        self.probe_cycle = Some(ProbeCycle {
                            pin: *pin,
                            token: *token,
                            feed_um_s: *feed_um_s,
                            ready: false,
                        });
                    }
                } else if self.probe_cycle.is_some_and(|cycle| cycle.token == *token && cycle.pin == *pin) {
                    self.probe_cycle = None;
                }
            }
            BenchEventKind::HomingCycle { token, motion } => {
                if let Some(motion) = motion {
                    self.probe_cycle = None;
                    if self.homing_cycle.is_none_or(|cycle| cycle.token != *token) {
                        self.homing_cycle =
                            Some(HomingCycle { token: *token, motion: *motion, ready: false });
                    }
                } else if self.homing_cycle.is_some_and(|cycle| cycle.token == *token) {
                    self.homing_cycle = None;
                }
            }
            _ => {}
        }
        if self.phase == BoardPhase::Running {
            // The firmware also declares late: a PWM channel when first driven, a pin when first allocated.
            self.declarations.absorb(&event.kind);
            return (Admit::Apply, 0);
        }
        if matches!(event.kind, BenchEventKind::Hello { .. }) {
            self.phase = BoardPhase::Declaring;
            self.hello_time = Some(event.time);
            return (Admit::Held, 0);
        }
        if self.phase == BoardPhase::Declaring && self.hello_time.is_some_and(|hello| event.time > hello) {
            return (Admit::CompleteThenApply, 0);
        }
        if self.declarations.absorb(&event.kind).is_some() || is_declaration(&event.kind) {
            return (Admit::Held, 0);
        }
        let mut overflow = 0;
        if self.buffer.len() >= MAX_BUFFERED {
            self.buffer.pop_front();
            self.dropped += 1;
            self.uncertain = true;
            overflow = 1;
        }
        self.buffer.push_back(event.clone());
        (Admit::Held, overflow)
    }

    /// True when the declarations can be completed now (a `Hello` was seen and the source is quiet).
    pub fn ready_when_idle(&self) -> bool {
        self.phase == BoardPhase::Declaring
    }

    /// Marks the generation running and returns the records held back, in arrival order.
    pub fn complete(&mut self) -> Vec<BenchEvent> {
        self.phase = BoardPhase::Running;
        self.restarted = false;
        self.hello_time = None;
        self.buffer.drain(..).collect()
    }

    /// Records waiting for the declarations.
    pub fn buffered(&self) -> usize {
        self.buffer.len()
    }

    /// The snapshot line of this board.
    pub fn view(&self) -> BoardSessionView {
        BoardSessionView {
            board_id: self.board.as_str().to_owned(),
            generation: self.generation,
            phase: self.phase,
            sim_time_us: self.sim_time_us,
            granted_us: self.granted_us,
            records: self.records,
            buffered: self.buffer.len() as u64,
            dropped: self.dropped,
            uncertain: self.uncertain,
            declared: declared_view(&self.declarations),
        }
    }
}

fn declared_view(declarations: &Declarations) -> BoardDeclarationsView {
    let mut actuators: Vec<_> = declarations
        .actuators
        .iter()
        .map(|a| DeclaredMotorView { actuator: a.actuator.0, steps_per_mm: a.steps_per_mm })
        .collect();
    actuators.sort_by_key(|a| a.actuator);
    // PWM channels are declared apart from pins; both are pins to whoever picks one.
    let pwm = declarations.pwm.iter().map(|(_, name)| name.clone());
    let mut pins: Vec<_> = declarations.pins.iter().map(|p| p.name.clone()).chain(pwm).collect();
    pins.sort();
    pins.dedup();
    BoardDeclarationsView { actuators, pins }
}

fn is_declaration(kind: &BenchEventKind) -> bool {
    matches!(
        kind,
        BenchEventKind::DeclarationsReset
            | BenchEventKind::ActuatorDeclared(_)
            | BenchEventKind::PinDeclared(_)
            | BenchEventKind::ThermalChannelDeclared(_)
            | BenchEventKind::PwmDeclared { .. }
    )
}

/// The pipeline slot of a board id: its index (`board3` reads slot 3), so overrides the machine addresses by
/// board id reach the right channel.
pub fn slot_of(board_id: &str) -> Option<(BoardId, u8)> {
    BoardId::parse(board_id).map(|board| {
        let slot = board.index();
        (board, slot)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_ingest::event::PwmChannel;

    #[test]
    fn a_late_declaration_reaches_the_view() {
        let board = BoardId::parse("board0").expect("board id");
        let mut track = BoardTrack::new(board, 0, 1, false);
        track.complete();
        let event = BenchEvent {
            ordinal: 0,
            board: 0,
            generation: 1,
            time: SimTime(10),
            kind: BenchEventKind::PwmDeclared { channel: PwmChannel(0), name: "PWM1_1".into() },
        };
        assert_eq!(track.admit(&event).0, Admit::Apply);
        assert_eq!(track.view().declared.pins, ["PWM1_1"]);
    }
}

/// serde has no array form this long.
mod pin_levels {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(
        levels: &[Option<bool>; 256],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        levels.as_slice().serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[Option<bool>; 256], D::Error> {
        Vec::<Option<bool>>::deserialize(deserializer)?
            .try_into()
            .map_err(|_| D::Error::custom("pin level count"))
    }
}
