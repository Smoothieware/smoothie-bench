//! Identifier newtypes introduced by the machine definition. `bench_types` has no `InputId` or `CameraId` yet;
//! they follow the same rules as its string ids (lower-case ASCII, digits, `_`, `-`, 1 to 64 characters).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! definition_id {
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
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Valid ids are lower-case ASCII letters, digits, underscore and hyphen, 1 to 64 characters.
            #[must_use]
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

definition_id!(InputId, "Identifier of a bench-driven firmware input (spec 03 3.7.1).");
definition_id!(CameraId, "Identifier of a camera of the machine.");
