//! Reader for plan 13's `.rawrec` fixtures (repeated `u32` little-endian length plus one record) and conversion to `.sbrec`.
use crate::sbrec::{entry, Meta, Writer};
use bench_wire::record_kind as k;
use std::io::Write;

/// Largest packet the converter builds (the firmware flushes 32 KB at most; keep fixtures readable).
const PACKET_MAX: usize = 4096;

/// Splits a `.rawrec` byte stream into its records (each with its 16-byte header).
///
/// # Errors
/// A message when a length runs past the end.
pub fn records(data: &[u8]) -> Result<Vec<&[u8]>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let head = data.get(at..at + 4).ok_or("length cut short")?;
        let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let rec = data.get(at + 4..at + 4 + n).ok_or_else(|| format!("record at {at} runs past the end"))?;
        out.push(rec);
        at += 4 + n;
    }
    Ok(out)
}

/// Groups records into packets of at most [`PACKET_MAX`] bytes, starting a new packet at each `Hello`.
#[must_use]
pub fn packets(records: &[&[u8]]) -> Vec<Vec<u8>> {
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    for r in records {
        let is_hello = r.first() == Some(&k::HELLO);
        if !current.is_empty() && (is_hello || current.len() + r.len() > PACKET_MAX) {
            packets.push(std::mem::take(&mut current));
        }
        current.extend_from_slice(r);
    }
    if !current.is_empty() {
        packets.push(current);
    }
    packets
}

/// Generation announced by a `Hello` record (format 2), if `record` is one.
fn hello_generation(record: &[u8]) -> Option<u32> {
    (record.first() == Some(&k::HELLO) && record.len() >= 16 + 6)
        .then(|| u32::from_le_bytes([record[18], record[19], record[20], record[21]]))
}

/// Converts a `.rawrec` stream into an `.sbrec` file for board 0.
///
/// # Errors
/// A message for malformed input or a write error.
pub fn convert<W: Write>(rawrec: &[u8], out: W, meta: &Meta) -> Result<W, String> {
    let recs = records(rawrec)?;
    let mut w = Writer::new(out, meta).map_err(|e| e.to_string())?;
    let mut generation = 1u32;
    w.append(entry::GENERATION_START, 0, generation, 0, None, b"{}").map_err(|e| e.to_string())?;
    let mut group: Vec<&[u8]> = Vec::new();
    let flush = |w: &mut Writer<W>, group: &mut Vec<&[u8]>, generation: u32| -> Result<(), String> {
        for p in packets(group) {
            w.append(entry::FROM_FIRMWARE, 0, generation, 0, crate::sbrec::packet_time(&p), &p)
                .map_err(|e| e.to_string())?;
        }
        group.clear();
        Ok(())
    };
    let mut seen_hello = false;
    for r in recs {
        if let Some(g) = hello_generation(r) {
            if seen_hello && g != generation {
                flush(&mut w, &mut group, generation)?;
                w.append(entry::GENERATION_END, 0, generation, 0, None, b"{}").map_err(|e| e.to_string())?;
                generation = g;
                w.append(entry::GENERATION_START, 0, generation, 0, None, b"{}")
                    .map_err(|e| e.to_string())?;
            } else if !seen_hello {
                generation = g;
            }
            seen_hello = true;
        }
        group.push(r);
    }
    flush(&mut w, &mut group, generation)?;
    w.finish().map_err(|e| e.to_string())
}
