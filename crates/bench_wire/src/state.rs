//! Periodic full-state body (copied from lib-smoothie, format 2 adds the PWM section; AB-05, AB-13a).
#![allow(missing_docs)]

use crate::bytes::{get16, get32, get_varint, put16, put32, put_svarint, put_varint, unzigzag};

pub const PIN_BITMAP_BYTES: usize = 22;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AxisTotals {
    pub axis: u8,
    pub position: i64,
    pub up: u64,
    pub down: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelState {
    pub centi: i64,
    pub heater: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PwmState {
    pub channel: u8,
    pub duty: u16,
    pub frequency: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FullState {
    pub axes: Vec<AxisTotals>,
    pub pins: [u8; PIN_BITMAP_BYTES],
    pub channels: Vec<ChannelState>,
    /// Format 2 only (spec 02 section 2.7.2); empty for format-1 bodies.
    pub pwm: Vec<PwmState>,
}

/// u8 axis count, per axis: u8 index, svarint position, varint up, varint down; 22 pin bytes;
/// u8 channel count, per channel: svarint centi-degrees, u8 heater.
pub fn encode_state(state: &FullState, format: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.push(state.axes.len() as u8);
    for axis in &state.axes {
        body.push(axis.axis);
        put_svarint(&mut body, axis.position);
        put_varint(&mut body, axis.up);
        put_varint(&mut body, axis.down);
    }
    body.extend_from_slice(&state.pins);
    body.push(state.channels.len() as u8);
    for channel in &state.channels {
        put_svarint(&mut body, channel.centi);
        body.push(channel.heater);
    }
    if format >= 2 {
        body.push(state.pwm.len() as u8);
        for pwm in &state.pwm {
            body.push(pwm.channel);
            put16(&mut body, pwm.duty);
            put32(&mut body, pwm.frequency);
        }
    }
    body
}

pub fn decode_state(bytes: &[u8], format: u16) -> Option<FullState> {
    let mut state = FullState::default();
    let mut at = 0usize;
    let axes = usize::from(*bytes.first()?);
    at += 1;
    for _ in 0..axes {
        let axis = *bytes.get(at)?;
        at += 1;
        let (position, used) = get_varint(bytes.get(at..)?)?;
        at += used;
        let (up, used) = get_varint(bytes.get(at..)?)?;
        at += used;
        let (down, used) = get_varint(bytes.get(at..)?)?;
        at += used;
        state.axes.push(AxisTotals { axis, position: unzigzag(position), up, down });
    }
    if at + PIN_BITMAP_BYTES + 1 > bytes.len() {
        return None;
    }
    state.pins.copy_from_slice(&bytes[at..at + PIN_BITMAP_BYTES]);
    at += PIN_BITMAP_BYTES;
    let channels = usize::from(bytes[at]);
    at += 1;
    for _ in 0..channels {
        let (centi, used) = get_varint(bytes.get(at..)?)?;
        at += used;
        let heater = *bytes.get(at)?;
        at += 1;
        state.channels.push(ChannelState { centi: unzigzag(centi), heater });
    }
    if format >= 2 {
        let count = usize::from(*bytes.get(at)?);
        at += 1;
        for _ in 0..count {
            let entry = bytes.get(at..at + 7)?;
            state.pwm.push(PwmState {
                channel: entry[0],
                duty: get16(&entry[1..]),
                frequency: get32(&entry[3..]),
            });
            at += 7;
        }
    }
    (at == bytes.len()).then_some(state)
}
