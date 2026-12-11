//! Test support: fake record-channel board (plan 02 step 2.6), fake simulator, port allocator. Only ever a dev-dependency.
pub mod fake_board;

/// Fake record-channel board marker kept for plan 13 callers.
pub struct FakeFirmware;
