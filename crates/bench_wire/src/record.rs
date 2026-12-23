//! Internal records between a firmware process and the bench (copied from lib-smoothie, old network layer dropped; AB-05).
#![allow(missing_docs)]

use crate::bytes::{get32, get64, put32, put64};

pub mod record_kind {
    pub const STEP: u8 = 1;
    pub const PIN: u8 = 2;
    pub const TEMP: u8 = 3;
    pub const DIFF: u8 = 4;
    pub const STATE: u8 = 5;
    /// Retired (mechanical model removed in AB-13c); a received MODEL record is reported as unknown.
    pub const MODEL: u8 = 6;
    pub const DROPPED: u8 = 7;
    pub const DECLARE: u8 = 8;
    pub const DUTY: u8 = 9;
    pub const TOOL: u8 = 10;
    /// firmware -> hub: applied level; hub -> firmware: payload u8 0 low, 1 high, 2 release.
    pub const INPUT: u8 = 11;
    /// hub -> firmware: payload u64 limit; firmware -> hub: u64 limit, u8 held.
    pub const PACE: u8 = 12;
    /// Both directions: bench asks the firmware to announce itself (empty payload); the firmware answers with its format, generation, boot time, ring capacity and build id.
    pub const HELLO: u8 = 13;
    /// Firmware probe cycle state, or bench acknowledgment of an arm request.
    pub const PROBE: u8 = 14;
    /// Both directions: a fence after the final ordered input releases, echoed when applied.
    pub const INPUT_DRAIN: u8 = 15;
    /// Firmware homing motion armed/disarmed; ready uses the motion-ready record at index 255.
    pub const HOMING: u8 = 16;
    /// Fast board: one piece of a planned move (header time = start, index = actuator mask; payload `u32`
    /// duration µs, `u16` shape, one zigzag varint step delta per set mask bit). See [`crate::moves`].
    pub const MOVE: u8 = 17;
    /// Return channel only, absolute quadrature count and revolution number.
    pub const ENCODER: u8 = 18;
}
/// Reserved index of a homing ready reply, outside the electrical pin table.
pub const HOMING_READY_INDEX: u8 = u8::MAX;
pub const ROUTE_BENCH: u8 = 1;
pub const ROUTE_LOG: u8 = 2;
pub const RECORD_HEADER_SIZE: usize = 16;

pub fn put_record(batch: &mut Vec<u8>, kind: u8, index: u8, route: u8, time_us: u64, payload: &[u8]) {
    batch.extend_from_slice(&[kind, index, route, 0]);
    put32(batch, payload.len() as u32);
    put64(batch, time_us);
    batch.extend_from_slice(payload);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub kind: u8,
    pub index: u8,
    pub route: u8,
    pub time_us: u64,
    pub payload: Vec<u8>,
}

/// Parses one packet's worth of records; `None` (and nothing kept) on any malformed byte.
pub fn parse_records(data: &[u8]) -> Option<Vec<Record>> {
    let mut records = Vec::new();
    let mut at = 0usize;
    while at < data.len() {
        if data.len() - at < RECORD_HEADER_SIZE {
            return None;
        }
        let length = get32(&data[at + 4..]) as usize;
        let mut record = Record {
            kind: data[at],
            index: data[at + 1],
            route: data[at + 2],
            time_us: get64(&data[at + 8..]),
            payload: Vec::new(),
        };
        at += RECORD_HEADER_SIZE;
        if length > data.len() - at {
            return None;
        }
        record.payload = data[at..at + length].to_vec();
        at += length;
        records.push(record);
    }
    Some(records)
}
