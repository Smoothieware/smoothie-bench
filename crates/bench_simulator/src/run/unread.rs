//! Input overrides the firmware never acknowledges (spec 02 section 2.9.4).
use super::Simulation;
use bench_machine::state::InputAuthority;
use bench_types::warning::{Warning, WarningSeverity, INPUT_OVERRIDE_UNREAD, RETURN_CHANNEL_UNAVAILABLE};
use std::collections::BTreeMap;

const UNREAD_WALL_US: u64 = 2_000_000;
const UNREAD_SIM_US: u64 = 100_000;

/// One written input still waiting for its first acknowledgement; `None` once settled.
pub(super) type UnreadInputs = BTreeMap<(u8, u16), Option<(u64, u64)>>;

impl Simulation {
    /// A replayed recording has no board to write to: the first activated input says so, once.
    fn report_no_return_path(&mut self) {
        if self.return_path_reported {
            return;
        }
        let Some(machine) = self.machine.as_ref() else { return };
        let Some(input) =
            machine.state().inputs.iter().find(|input| input.active && input.written_at.is_some())
        else {
            return;
        };
        let warning = Warning {
            code: RETURN_CHANNEL_UNAVAILABLE.into(),
            severity: WarningSeverity::Caution,
            subject: Some(input.input_id.as_str().to_owned()),
            message: "a replay has no return channel: input changes are computed but not sent to a board"
                .to_owned(),
        };
        self.return_path_reported = true;
        self.warn(warning);
    }

    /// An input change met a dead return channel: said once per session.
    pub(super) fn report_closed_channel(&mut self, slot: u8) {
        if self.return_path_reported {
            return;
        }
        self.return_path_reported = true;
        self.warn(Warning {
            code: RETURN_CHANNEL_UNAVAILABLE.into(),
            severity: WarningSeverity::Caution,
            subject: Some(format!("board{slot}")),
            message: "the firmware channel is closed: input changes are computed but cannot be delivered"
                .to_owned(),
        });
    }

    /// Warns once per board generation for each active input the firmware has never acknowledged.
    pub(super) fn check_unread_inputs(&mut self, wall_now_us: u64) {
        if self.is_replay {
            self.report_no_return_path();
            return;
        }
        let mut unread = Vec::new();
        let Some(machine) = self.machine.as_ref() else { return };
        for input in &machine.state().inputs {
            let (Some(pin), Some(_)) = (input.pin, input.written_at) else { continue };
            let slot = input.board.index();
            let Some(sim_us) =
                self.boards.iter().find(|track| track.slot == slot).map(|track| track.sim_time_us)
            else {
                continue;
            };
            let key = (slot, u16::from(pin.0));
            if input.firmware_read.is_some() || input.authority == InputAuthority::FirmwareIdle {
                self.unread_inputs.insert(key, None);
                continue;
            }
            // The firmware polls an idle endstop or probe only during a move that uses it.
            if !input.active {
                self.unread_inputs.remove(&key);
                continue;
            }
            let entry = self.unread_inputs.entry(key).or_insert(Some((wall_now_us, sim_us)));
            let Some((wall_start, sim_start)) = *entry else { continue };
            if wall_now_us.saturating_sub(wall_start) >= UNREAD_WALL_US
                && sim_us.saturating_sub(sim_start) >= UNREAD_SIM_US
            {
                *entry = None;
                unread.push(Warning {
                    code: INPUT_OVERRIDE_UNREAD.into(),
                    severity: WarningSeverity::Info,
                    subject: Some(input.input_id.as_str().to_owned()),
                    message: format!(
                        "the firmware has not read pin {} of board{slot}, which models input {}",
                        pin.0,
                        input.input_id.as_str()
                    ),
                });
            }
        }
        for warning in unread {
            self.warn(warning);
        }
    }
}
