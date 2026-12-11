//! Identifier newtypes.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! string_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
        #[ts(export, export_to = "../../../shared-types/generated/")]
        #[serde(transparent)]
        pub struct $name(pub String);
        impl $name {
            /// Wraps a string (validity is checked by `is_valid`).
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }
            /// The identifier text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
            /// Valid ids are lower-case ASCII letters, digits, underscore and hyphen, 1 to 64 characters.
            pub fn is_valid(&self) -> bool {
                !self.0.is_empty()
                    && self.0.len() <= 64
                    && self
                        .0
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            }
        }
    };
}
string_id!(MachineId, "Identifier of a machine definition, for example mill_3axis_300.");
string_id!(ToolId, "Identifier of a tool in the tool library.");
string_id!(ProcessId, "Identifier of a process model instance.");
string_id!(LinkId, "Identifier of a link in the kinematic tree.");
string_id!(JointId, "Identifier of a joint in the kinematic tree.");

macro_rules! copy_id {
    ($name:ident, $inner:ty, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
        #[ts(export, export_to = "../../../shared-types/generated/")]
        #[serde(transparent)]
        pub struct $name(pub $inner);
    };
}
copy_id!(ActuatorId, u8, "Index of a firmware actuator (stepper channel).");
copy_id!(AxisId, char, "Axis letter.");
copy_id!(PinIndex, u8, "Index of a pin declared by the firmware.");
copy_id!(Epoch, u32, "Generation counter that changes when state is replaced.");
copy_id!(MaterialId, u8, "Index of a material in the workpiece material table.");

/// Identifier of a board: exactly `board0` to `board255` (no leading zeros).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(transparent)]
pub struct BoardId(String);

impl BoardId {
    /// Parses `boardN` with N in 0..=255 and no leading zeros.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix("board")?;
        if digits.is_empty()
            || (digits.len() > 1 && digits.starts_with('0'))
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        digits.parse::<u8>().ok().map(|_| Self(text.to_owned()))
    }

    /// The board with numeric index `index`.
    pub fn from_index(index: u8) -> Self {
        Self(format!("board{index}"))
    }

    /// The numeric index (used by the default port map).
    pub fn index(&self) -> u8 {
        self.0["board".len()..].parse().unwrap_or(0)
    }

    /// The identifier text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The firmware's textual pin name, for example `P2.4` or `PA3`, without modifiers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(transparent)]
pub struct PinId(String);

impl PinId {
    /// Parses a pin name, dropping the trailing `!`, `^` and `o` modifiers.
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim_end_matches(['!', '^']);
        let trimmed =
            trimmed.strip_suffix('o').filter(|rest| rest.contains(char::is_numeric)).unwrap_or(trimmed);
        let valid = !trimmed.is_empty()
            && trimmed.len() <= 16
            && trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_');
        valid.then(|| Self(trimmed.to_owned()))
    }

    /// The pin name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PinIndex {
    /// Number of pins the firmware adapter can report (ports A to K, 16 pins each).
    pub const COUNT: u8 = 176;

    /// `PA0` to `PK15` for 0..176; `None` above.
    #[must_use]
    pub fn name(self) -> Option<String> {
        (self.0 < Self::COUNT).then(|| format!("P{}{}", char::from(b'A' + self.0 / 16), self.0 % 16))
    }

    /// Inverse of [`Self::name`].
    #[must_use]
    pub fn from_name(text: &str) -> Option<Self> {
        let rest = text.strip_prefix('P')?;
        let mut chars = rest.chars();
        let port = u32::from(chars.next()?).checked_sub(u32::from(b'A'))?;
        let pin: u32 = chars.as_str().parse().ok()?;
        let number = port.checked_mul(16)?.checked_add(pin)?;
        (port < 11 && pin < 16 && !chars.as_str().starts_with('+')).then_some(Self(number as u8))
    }
}
