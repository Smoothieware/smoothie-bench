//! Pin references and pin bindings (spec 03 3.6, 3.8).
use super::ids::InputId;
use crate::pin_syntax::SmoothiePin;
use bench_types::BoardId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

/// A firmware pin of one board. Written in TOML as `"board0:PD0!"` or, on a single-board machine, `"PD0!"`.
///
/// Loading never fails on the pin text: a name that is not SmoothieV2 syntax (for example the V1 name `2.4`)
/// is kept as written and reported by validation as `def.pin_syntax`. The prefix before the first `:` is read as
/// the board only when it is a valid `BoardId`; otherwise the whole text is the pin name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[ts(type = "string")]
pub struct PinRef {
    /// Which board's pin (spec 03 3.2.0); `None` means the machine's only board.
    pub board: Option<BoardId>,
    /// SmoothieV2 pin name with optional modifiers `!`, `o`, `^`, `v`, `-`.
    pub pin: String,
}

impl PinRef {
    /// A pin on the machine's only board.
    pub fn new(pin: impl Into<String>) -> Self {
        Self { board: None, pin: pin.into() }
    }

    /// A pin on a named board.
    pub fn on_board(board: BoardId, pin: impl Into<String>) -> Self {
        Self { board: Some(board), pin: pin.into() }
    }

    /// Reads the TOML text form (see the type documentation).
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        if let Some((prefix, pin)) = text.split_once(':') {
            if let Some(board) = BoardId::parse(prefix) {
                return Self::on_board(board, pin);
            }
        }
        Self::new(text)
    }

    /// The TOML text form.
    #[must_use]
    pub fn to_text(&self) -> String {
        match &self.board {
            Some(board) => format!("{}:{}", board.as_str(), self.pin),
            None => self.pin.clone(),
        }
    }

    /// Parses the pin name.
    ///
    /// # Errors
    /// Returns why the name is not SmoothieV2 syntax.
    pub fn parse_name(&self) -> Result<SmoothiePin, String> {
        SmoothiePin::parse_any(&self.pin)
    }
}

impl Serialize for PinRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_text())
    }
}

impl<'de> Deserialize<'de> for PinRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Self::from_text(&text))
    }
}

/// Which definition element a bound pin belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum PinOwner {
    /// A peripheral pin, for example the spindle's `enable` pin.
    Peripheral {
        /// `peripheral_id` of the owner.
        id: String,
        /// The pin's role in the peripheral (`enable`, `pwm`, `heater`, ...).
        role: String,
    },
    /// A bench-driven input.
    Input {
        /// `input_id` of the owner.
        id: InputId,
    },
    /// Declared but deliberately unused.
    Unused,
}

/// What a firmware pin means physically (spec 03 3.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct PinBinding {
    /// The pin, including its board.
    pub pin: PinRef,
    /// Owner of the pin.
    pub owner: PinOwner,
    /// Physical level = firmware level XOR `inverted` (default false).
    #[serde(default)]
    pub inverted: bool,
    /// Several definition elements may use this pin (relay driving two devices, wired-OR inputs); default false.
    #[serde(default)]
    pub shared: bool,
}
