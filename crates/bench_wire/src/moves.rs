//! Move records (kind 17): whole planned motion from a fast board instead of single steps (plan 31).
//!
//! Header: time = piece start (µs), index = actuator mask (bits 0..5 = x y z a b c slots). Payload: `u32`
//! duration in µs (at least 1), `u16` shape `round(a * 32767)` with `a = 2 v0 / (v0 + v1)` in `[0, 2]`, then one
//! zigzag varint step delta per set mask bit, lowest bit first. Within a piece every actuator moves in one direction
//! and the fraction of its steps done after the fraction τ of the duration is `a τ + (1 - a) τ²`.
//! An explicit zero delta preserves ongoing positive extrusion between pulses. An omitted slot is idle.
use crate::bytes::{get16, get32, get_varint, put16, put32, put_svarint, unzigzag};
use crate::event::MovePiece;

/// Scale of the shape field.
pub const SHAPE_SCALE: f32 = 32767.0;

/// Shape of a constant-acceleration piece from its start and end speeds (any unit); 1 when both are zero.
#[must_use]
pub fn shape_of(v0: f64, v1: f64) -> f32 {
    let sum = v0 + v1;
    // NaN sums count as zero as well.
    if sum.is_nan() || sum <= 1e-12 {
        return 1.0;
    }
    ((2.0 * v0 / sum).clamp(0.0, 2.0)) as f32
}

/// Encodes the payload of `piece`; returns the mask for the header index (0 when no actuator moves).
#[must_use]
pub fn encode(piece: &MovePiece, out: &mut Vec<u8>) -> u8 {
    let mut mask = 0u8;
    put32(out, piece.duration_us.max(1));
    let shape = (piece.shape.clamp(0.0, 2.0) * SHAPE_SCALE).round() as u16;
    put16(out, shape);
    for (slot, delta) in piece.deltas.iter().enumerate() {
        if *delta != 0 || piece.continuing_feed & (1 << slot) != 0 {
            mask |= 1 << slot;
            put_svarint(out, i64::from(*delta));
        }
    }
    mask
}

/// Decodes a payload with header `mask`; `None` when the payload is malformed (short, extra bytes, a delta
/// that does not fit, a zero duration or a mask above bit 5).
#[must_use]
pub fn decode(mask: u8, payload: &[u8]) -> Option<MovePiece> {
    if payload.len() < 6 || mask >= 1 << 6 {
        return None;
    }
    let duration_us = get32(payload);
    if duration_us == 0 {
        return None;
    }
    let shape = f32::from(get16(&payload[4..])) / SHAPE_SCALE;
    if shape > 2.0 {
        return None;
    }
    let mut deltas = [0i32; 6];
    let mut continuing_feed = 0;
    let mut at = 6;
    for (slot, delta) in deltas.iter_mut().enumerate() {
        if mask & (1 << slot) == 0 {
            continue;
        }
        let (raw, used) = get_varint(&payload[at..])?;
        at += used;
        *delta = i32::try_from(unzigzag(raw)).ok()?;
        if *delta == 0 {
            continuing_feed |= 1 << slot;
        }
    }
    (at == payload.len()).then_some(MovePiece { continuing_feed, duration_us, shape, deltas })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_bad_payloads() {
        let piece = MovePiece {
            continuing_feed: 0,
            duration_us: 1234,
            shape: 0.5,
            deltas: [10, 0, -3, 0, 0, 70_000],
        };
        let mut bytes = Vec::new();
        let mask = encode(&piece, &mut bytes);
        assert_eq!(mask, 0b10_0101);
        let back = decode(mask, &bytes).expect("decodes");
        assert_eq!(back.deltas, piece.deltas);
        assert_eq!(back.continuing_feed, 0);
        let mut feeding = Vec::new();
        let with_feed = encode(&MovePiece { continuing_feed: 8, ..piece }, &mut feeding);
        assert_eq!(with_feed, mask | 8);
        let decoded = decode(with_feed, &feeding).unwrap();
        assert_eq!(decoded.continuing_feed, 8);
        assert_eq!(decoded.deltas, piece.deltas);
        assert_eq!(back.duration_us, 1234);
        assert!((back.shape - 0.5).abs() < 1e-4);
        assert!(decode(mask, &bytes[..bytes.len() - 1]).is_none(), "short");
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(decode(mask, &extra).is_none(), "extra byte");
        assert!(decode(0x40, &bytes).is_none(), "mask above slot 5");
    }

    #[test]
    fn shape_and_fraction() {
        assert!((shape_of(0.0, 10.0) - 0.0).abs() < 1e-6, "from rest");
        assert!((shape_of(10.0, 0.0) - 2.0).abs() < 1e-6, "to rest");
        assert!((shape_of(5.0, 5.0) - 1.0).abs() < 1e-6, "cruise");
        let accel = MovePiece { continuing_feed: 0, duration_us: 10, shape: 0.0, deltas: [0; 6] };
        assert!((accel.fraction(0.5) - 0.25).abs() < 1e-9);
        let decel = MovePiece { shape: 2.0, ..accel };
        assert!((decel.fraction(0.5) - 0.75).abs() < 1e-9);
        assert!((decel.fraction(1.0) - 1.0).abs() < 1e-9);
    }
}
