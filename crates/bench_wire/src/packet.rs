//! Packet walker (spec 02 section 2.5.3): validates a whole packet first, then iterates it without copying.
use crate::bytes::{get32, get64};
use crate::event::PacketRejectReason;
use crate::RECORD_HEADER_SIZE;

/// One record borrowed from a validated packet.
#[derive(Debug, Clone, Copy)]
pub struct RecordView<'a> {
    /// Record kind.
    pub kind: u8,
    /// Index byte.
    pub index: u8,
    /// Route byte.
    pub route: u8,
    /// Firmware time in microseconds.
    pub time_us: u64,
    /// Payload bytes.
    pub payload: &'a [u8],
}

/// Validates every record header and length; returns the record count (all-or-nothing, like `parse_records`).
///
/// # Errors
/// The reason the packet is rejected whole.
pub fn validate_packet(bytes: &[u8]) -> Result<usize, PacketRejectReason> {
    let (mut at, mut count) = (0usize, 0usize);
    while at < bytes.len() {
        if bytes.len() - at < RECORD_HEADER_SIZE {
            return Err(if count == 0 && at == 0 {
                PacketRejectReason::Truncated
            } else {
                PacketRejectReason::HeaderOverrun
            });
        }
        let length = get32(&bytes[at + 4..]) as usize;
        at += RECORD_HEADER_SIZE;
        if length > bytes.len() - at {
            return Err(PacketRejectReason::PayloadOverrun);
        }
        at += length;
        count += 1;
    }
    Ok(count)
}

/// Iterator over a packet that [`validate_packet`] accepted.
pub struct RecordIter<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> RecordIter<'a> {
    /// Builds the iterator; yields nothing past a malformed spot, so call it on validated packets.
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
}

impl<'a> Iterator for RecordIter<'a> {
    type Item = RecordView<'a>;
    fn next(&mut self) -> Option<RecordView<'a>> {
        let rest = self.bytes.get(self.at..)?;
        if rest.len() < RECORD_HEADER_SIZE {
            return None;
        }
        let length = get32(&rest[4..]) as usize;
        let payload = rest.get(RECORD_HEADER_SIZE..RECORD_HEADER_SIZE + length)?;
        self.at += RECORD_HEADER_SIZE + length;
        Some(RecordView {
            kind: rest[0],
            index: rest[1],
            route: rest[2],
            time_us: get64(&rest[8..]),
            payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_records, put_record};

    fn packet(n: usize) -> Vec<u8> {
        let mut b = Vec::new();
        for i in 0..n {
            put_record(&mut b, 1, (i % 6) as u8, 1, i as u64 * 10, &[1]);
        }
        b
    }

    #[test]
    fn agrees_with_parse_records_on_valid_truncated_and_corrupt_packets() {
        let mut seed = 0x1234_5678_u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for case in 0..20_000 {
            let mut p = packet((next() % 6) as usize);
            match case % 4 {
                1 if !p.is_empty() => p.truncate((next() as usize) % p.len()),
                2 if !p.is_empty() => {
                    let i = (next() as usize) % p.len();
                    p[i] ^= (next() % 255 + 1) as u8;
                }
                3 => p.extend((0..(next() % 20)).map(|_| next() as u8)),
                _ => {}
            }
            let reference = parse_records(&p);
            let walked = validate_packet(&p);
            assert_eq!(reference.is_some(), walked.is_ok(), "case {case}");
            if let (Some(records), Ok(count)) = (reference, walked) {
                assert_eq!(records.len(), count);
                for (r, v) in records.iter().zip(RecordIter::new(&p)) {
                    assert_eq!(
                        (r.kind, r.index, r.route, r.time_us, r.payload.as_slice()),
                        (v.kind, v.index, v.route, v.time_us, v.payload)
                    );
                }
            }
        }
    }

    #[test]
    fn edge_cases() {
        assert_eq!(validate_packet(&[]), Ok(0));
        assert_eq!(validate_packet(&[0; 15]), Err(PacketRejectReason::Truncated));
        let mut p = packet(1);
        p[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(validate_packet(&p), Err(PacketRejectReason::PayloadOverrun));
        let mut two = packet(2);
        let last = two.len() - 1;
        two.truncate(last);
        assert_eq!(validate_packet(&two), Err(PacketRejectReason::PayloadOverrun));
        assert_eq!(validate_packet(&packet(1927)), Ok(1927));
    }
}
