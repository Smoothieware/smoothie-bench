//! Resolution order of spec 08 8.7: `Declare` records over the parsed on-disk `config.ini` over the definition
//! (and the firmware default last). Step 3.2b resolves the actuators; pins and peripherals are plan 08 S8.12.
use super::{BoardInputs, ConfigInput};
use crate::definition::MachineDefinition;
use crate::smoothie::{BoardConfig, Valued, ACTUATOR_NAMES};
use bench_types::BoardId;
use serde::Serialize;

/// Where a resolved value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    /// A `Declare` record of the running firmware.
    Declare,
    /// `config.ini` at `line`.
    ConfigIni {
        /// 1-based line.
        line: usize,
    },
    /// `config-override` at `line`.
    ConfigOverride {
        /// 1-based line.
        line: usize,
    },
    /// The machine definition.
    Definition,
    /// The firmware's default.
    FirmwareDefault,
}

/// A value and its origin.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sourced<T> {
    /// The value.
    pub value: T,
    /// Origin.
    pub origin: Origin,
}

impl<T> Sourced<T> {
    fn from_config(valued: Valued<T>) -> Self {
        let origin = valued.line.map_or(Origin::FirmwareDefault, |line| Origin::ConfigIni { line });
        Self { value: valued.value, origin }
    }
}

/// One resolved actuator.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedActuator {
    /// Index.
    pub actuator: u8,
    /// `alpha` .. `zeta`.
    pub config_name: &'static str,
    /// Steps per mm (`None`: no source knows it).
    pub steps_per_mm: Option<Sourced<f64>>,
    /// Step pin text (`None`: board default).
    pub step_pin: Option<Sourced<String>>,
    /// Direction pin text.
    pub dir_pin: Option<Sourced<String>>,
    /// Whether the firmware inverts the direction.
    pub reversed: Sourced<bool>,
}

/// The resolved facts of one board.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedBoard {
    /// Board.
    pub board_id: BoardId,
    /// Actuators configured, declared or bound, by index.
    pub actuators: Vec<ResolvedActuator>,
}

/// Resolves the board's actuators.
#[must_use]
pub fn resolve_board(definition: &MachineDefinition, inputs: &BoardInputs<'_>) -> ResolvedBoard {
    let config = match inputs.config {
        ConfigInput::Present(document) => Some(BoardConfig::from_document(document)),
        _ => None,
    };
    let mut indices: Vec<u8> = Vec::new();
    if let Some(config) = &config {
        indices.extend(config.actuators.iter().map(|a| a.index));
    }
    if let Some(declared) = inputs.declared {
        indices.extend(declared.actuators.iter().map(|a| a.index));
    }
    indices.extend(
        definition
            .actuators
            .iter()
            .filter(|a| a.board.as_ref().is_none_or(|b| b == inputs.board_id))
            .map(|a| a.actuator.0),
    );
    indices.sort_unstable();
    indices.dedup();
    let actuators = indices
        .into_iter()
        .filter_map(|index| {
            let config_name = *ACTUATOR_NAMES.get(usize::from(index))?;
            let configured = config.as_ref().and_then(|c| c.actuator(index));
            let declared = inputs.declared.and_then(|d| d.actuators.iter().find(|a| a.index == index));
            let bound = definition
                .actuators
                .iter()
                .find(|a| a.actuator.0 == index && a.board.as_ref().is_none_or(|b| b == inputs.board_id));
            let steps_per_mm = declared
                .map(|d| Sourced { value: d.steps_per_mm, origin: Origin::Declare })
                .or_else(|| configured.map(|c| Sourced::from_config(c.steps_per_mm.clone())))
                .or_else(|| {
                    bound
                        .and_then(|b| b.steps_per_unit)
                        .map(|value| Sourced { value, origin: Origin::Definition })
                });
            Some(ResolvedActuator {
                actuator: index,
                config_name,
                steps_per_mm,
                step_pin: configured.and_then(|c| c.step_pin.clone()).map(Sourced::from_config),
                dir_pin: configured.and_then(|c| c.dir_pin.clone()).map(Sourced::from_config),
                reversed: configured.map_or(Sourced { value: false, origin: Origin::FirmwareDefault }, |c| {
                    Sourced::from_config(c.reversed.clone())
                }),
            })
        })
        .collect();
    ResolvedBoard { board_id: inputs.board_id.clone(), actuators }
}
