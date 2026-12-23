//! Bench-to-firmware records.
use crate::bytes::put64;
use crate::record::{put_record, record_kind, ROUTE_BENCH};

const PACE_SUPPORTS_PROBE: u8 = 1;
const PACE_SUPPORTS_INPUT_OBSERVATIONS: u8 = 2;
const PACE_SUPPORTS_HOMING: u8 = 4;
const PACE_SUPPORTS_HOMING_DEBOUNCE: u8 = 8;

/// Level forced on an input pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputLevel {
    /// Drive the pin low.
    Low = 0,
    /// Drive the pin high.
    High = 1,
    /// Return the pin to its configured idle level.
    Release = 2,
}

/// Send the absolute position sampled at the beginning of a grant.
pub fn spindle_encoder(batch: &mut Vec<u8>, pin: u8, count: u32, turn: u32, sample_us: u64) {
    let mut payload = [0; 8];
    payload[..4].copy_from_slice(&count.to_le_bytes());
    payload[4..].copy_from_slice(&turn.to_le_bytes());
    put_record(batch, record_kind::ENCODER, pin, ROUTE_BENCH, sample_us, &payload);
}

/// Bench to firmware: force or release a declared input pin.
pub fn input_override(batch: &mut Vec<u8>, pin: u8, level: InputLevel, now_us: u64) {
    put_record(batch, record_kind::INPUT, pin, ROUTE_BENCH, now_us, &[level as u8]);
}

/// Bench to firmware: simulated time may advance up to and including `limit_us`.
pub fn pace_grant(batch: &mut Vec<u8>, limit_us: u64) {
    put_pace_grant(batch, limit_us, 0);
}

/// Bench to firmware: grant time and advertise support for probe arm acknowledgments.
pub fn probe_capable_pace_grant(batch: &mut Vec<u8>, limit_us: u64) {
    put_pace_grant(batch, limit_us, PACE_SUPPORTS_PROBE);
}

/// Grant time and opt into probe arm negotiation and exact input observations.
pub fn observed_input_pace_grant(batch: &mut Vec<u8>, limit_us: u64) {
    put_pace_grant(
        batch,
        limit_us,
        PACE_SUPPORTS_PROBE
            | PACE_SUPPORTS_INPUT_OBSERVATIONS
            | PACE_SUPPORTS_HOMING
            | PACE_SUPPORTS_HOMING_DEBOUNCE,
    );
}

fn put_pace_grant(batch: &mut Vec<u8>, limit_us: u64, capabilities: u8) {
    let mut payload = Vec::with_capacity(8);
    put64(&mut payload, limit_us);
    put_record(batch, record_kind::PACE, capabilities, ROUTE_BENCH, limit_us, &payload);
}

/// Bench to firmware: "announce yourself" (empty payload).
pub fn hello_request(batch: &mut Vec<u8>, now_us: u64) {
    put_record(batch, record_kind::HELLO, 0, ROUTE_BENCH, now_us, &[]);
}

/// Bench to firmware: the named probe cycle may now enter motion.
pub fn probe_ready(batch: &mut Vec<u8>, pin: u8, token: u32) {
    put_record(batch, record_kind::PROBE, pin, ROUTE_BENCH, 0, &token.to_le_bytes());
}

/// Bench to firmware: acknowledge the preceding releases using this token after applying them.
pub fn input_drain(batch: &mut Vec<u8>, token: u64, release_count: u16) {
    let mut payload = [0; 10];
    payload[..8].copy_from_slice(&token.to_le_bytes());
    payload[8..].copy_from_slice(&release_count.to_le_bytes());
    put_record(batch, record_kind::INPUT_DRAIN, 0, ROUTE_BENCH, 0, &payload);
}
