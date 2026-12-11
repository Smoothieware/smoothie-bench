//! Typed views of record payloads.
use crate::bytes::{get16, get32, get64};

/// Firmware to bench `HELLO` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelloBody {
    /// Record-channel format announced by the firmware (2).
    pub format: u16,
    /// Generation the firmware was started with.
    pub generation: u32,
    /// Simulated time at boot, microseconds.
    pub boot_sim_time_us: u64,
    /// Capture ring capacity in records.
    pub ring_capacity: u32,
    /// Firmware build id text.
    pub build_id: String,
}

impl HelloBody {
    /// Parses a `HELLO` payload; `None` when it is malformed.
    pub fn parse(payload: &[u8]) -> Option<Self> {
        if payload.len() < 19 {
            return None;
        }
        let len = usize::from(payload[18]);
        let text = payload.get(19..19 + len)?;
        Some(Self {
            format: get16(payload),
            generation: get32(&payload[2..]),
            boot_sim_time_us: get64(&payload[6..]),
            ring_capacity: get32(&payload[14..]),
            build_id: String::from_utf8_lossy(text).into_owned(),
        })
    }
}

/// Firmware to bench `PACE` report: limit, held flag and (format 2) ring occupancy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaceReport {
    /// Current grant limit in microseconds.
    pub limit_us: u64,
    /// Whether simulated time is held at the limit.
    pub held: bool,
    /// Capture ring occupancy in records (format 2), 0 when absent.
    pub ring_occupancy: u32,
}

impl PaceReport {
    /// Parses a `PACE` payload of 9 bytes (format 1) or 13 bytes (format 2).
    pub fn parse(payload: &[u8]) -> Option<Self> {
        if payload.len() < 9 {
            return None;
        }
        let ring_occupancy = if payload.len() >= 13 { get32(&payload[9..]) } else { 0 };
        Some(Self { limit_us: get64(payload), held: payload[8] != 0, ring_occupancy })
    }
}
