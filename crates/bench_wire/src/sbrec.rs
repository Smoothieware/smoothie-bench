//! `.sbrec` recording files (spec 02 section 2.13.2, format version 1): append-only entries with an optional footer.
use crate::event::{BoardSlot, Generation};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// File magic.
pub const MAGIC: &[u8; 8] = b"SBREC\r\n\x1a";
/// Format version written.
pub const FORMAT_VERSION: u16 = 1;
const INDEX_MAGIC: &[u8; 8] = b"SBIDX\0\0\0";
const END_MAGIC: &[u8; 8] = b"SBEND\0\0\0";
const ENTRY_HEADER: usize = 16;

/// Entry kinds.
pub mod entry {
    /// Packet from the firmware.
    pub const FROM_FIRMWARE: u8 = 1;
    /// Packet to the firmware.
    pub const TO_FIRMWARE: u8 = 2;
    /// Generation start (JSON body).
    pub const GENERATION_START: u8 = 3;
    /// Generation end (JSON body).
    pub const GENERATION_END: u8 = 4;
    /// Operator marker (JSON body).
    pub const MARKER: u8 = 5;
    /// Note (UTF-8 body).
    pub const NOTE: u8 = 6;
    /// Ingest checkpoint.
    pub const CHECKPOINT: u8 = 7;
    /// Source event positions for inputs in the next return packet for this board/generation (JSON pairs).
    pub const INPUT_POSITIONS: u8 = 8;
    /// Machine-session pacing annotation (JSON body).
    pub const HOLD: u8 = 9;
}

/// A live pacing annotation. Session-level metadata, separate from firmware packets and operator labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldUpdate {
    /// A session-local sequence shared by both endpoints of this period.
    pub serial: u64,
    /// Grant hold cause.
    pub cause: bench_types::resolution::FlowCause,
    /// Simulation clock at the transition.
    pub sim_time_us: u64,
    /// End observation, absent at the start of the hold.
    pub end: Option<HoldEnd>,
}

/// How much wall time was observed before a live hold ended or the recording stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldEnd {
    /// Monotonic elapsed microseconds since the cause became active.
    pub wall_duration_us: u64,
    /// A clean stop recorded the observed duration while the live hold remained active.
    pub is_truncated: bool,
}

/// Header metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    /// `YYYY-MM-DD HH:mm:ss`.
    pub created: String,
    /// Bench version.
    pub bench_version: String,
    /// Machine id.
    pub machine_id: String,
    /// Free text.
    #[serde(default)]
    pub note: String,
    /// Boards recorded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub board_ids: Vec<String>,
    /// Revision of the machine definition at the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_revision: Option<u64>,
    /// The machine definition at the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<serde_json::Value>,
    /// The machine's motion state when the recording started mid-generation (`bench_machine::Baseline`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_state: Option<serde_json::Value>,
    /// Electrical levels at recording start. Presence identifies recordings with captured bench answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_inputs: Option<Vec<InitialInput>>,
    /// Whether the return writer preserved every transition in a flush.
    #[serde(default)]
    pub ordered_inputs: bool,
    /// Probe delivery policy when answer capture started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_pacing: Option<bench_types::api::ProbePacing>,
}

/// A pin already driven when the recording started mid-generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialInput {
    /// Owning board's slot.
    pub board: BoardSlot,
    /// Owning board's generation.
    pub generation: Generation,
    /// Physical pin.
    pub pin: u8,
    /// Last level written.
    pub level: bool,
}

/// A board's card files captured at firmware launch, written into the generation-start entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardContext {
    /// Board id.
    pub board_id: String,
    /// Hash of `config.ini`.
    #[serde(default)]
    pub config_ini_sha256: String,
    /// `config.ini` text.
    #[serde(default)]
    pub config_ini: String,
    /// Hash of `simulation.ini`.
    #[serde(default)]
    pub simulation_ini_sha256: String,
    /// `simulation.ini` text.
    #[serde(default)]
    pub simulation_ini: String,
}

/// One entry read from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Entry kind.
    pub kind: u8,
    /// Board slot.
    pub board: BoardSlot,
    /// Generation.
    pub generation: Generation,
    /// Monotonic microseconds since recording start (informational).
    pub wall_offset_us: u64,
    /// Body bytes.
    pub body: Vec<u8>,
    /// Byte offset of the entry in the file.
    pub offset: u64,
}

/// Index record: where a board's entry for a second of simulated time starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexEntry {
    /// Generation.
    pub generation: Generation,
    /// Board slot.
    pub board: BoardSlot,
    /// Simulated microseconds.
    pub sim_time_us: u64,
    /// File offset.
    pub offset: u64,
}

/// Writer; call [`Writer::finish`] for a clean close (footer).
pub struct Writer<W: Write> {
    out: W,
    position: u64,
    index: Vec<IndexEntry>,
    entries: u32,
    last_indexed: std::collections::BTreeMap<BoardSlot, u64>,
    /// Set when entries were dropped by the recorder.
    pub lossy: bool,
}

impl<W: Write> Writer<W> {
    /// Writes the file header.
    ///
    /// # Errors
    /// I/O errors.
    pub fn new(mut out: W, meta: &Meta) -> io::Result<Self> {
        let json = serde_json::to_vec(meta).map_err(io::Error::other)?;
        out.write_all(MAGIC)?;
        out.write_all(&FORMAT_VERSION.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&u32::try_from(json.len()).map_err(io::Error::other)?.to_le_bytes())?;
        out.write_all(&json)?;
        Ok(Self {
            out,
            position: 16 + json.len() as u64,
            index: Vec::new(),
            entries: 0,
            last_indexed: std::collections::BTreeMap::new(),
            lossy: false,
        })
    }

    /// Appends one entry; `sim_time_us` (the packet's latest record time, when known) feeds the footer index
    /// at most once per simulated second per board.
    ///
    /// # Errors
    /// I/O errors.
    pub fn append(
        &mut self,
        kind: u8,
        board: BoardSlot,
        generation: Generation,
        wall_offset_us: u64,
        sim_time_us: Option<u64>,
        body: &[u8],
    ) -> io::Result<()> {
        let length = u32::try_from(ENTRY_HEADER + body.len()).map_err(io::Error::other)?;
        if let Some(t) = sim_time_us {
            let last = self.last_indexed.get(&board).copied();
            if last.is_none_or(|l| t >= l + 1_000_000) {
                self.last_indexed.insert(board, t);
                self.index.push(IndexEntry { generation, board, sim_time_us: t, offset: self.position });
            }
        }
        self.out.write_all(&length.to_le_bytes())?;
        self.out.write_all(&[kind, board, 0, 0])?;
        self.out.write_all(&generation.to_le_bytes())?;
        self.out.write_all(&wall_offset_us.to_le_bytes())?;
        self.out.write_all(body)?;
        self.position += 4 + u64::from(length);
        self.entries += 1;
        Ok(())
    }

    /// Flushes buffered entries to the inner writer.
    ///
    /// # Errors
    /// I/O errors.
    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }

    /// The inner writer.
    pub fn get_ref(&self) -> &W {
        &self.out
    }

    /// Bytes written so far (without the footer).
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.position
    }

    /// Entries appended so far.
    #[must_use]
    pub fn entries(&self) -> u32 {
        self.entries
    }

    /// Writes the footer and returns the inner writer.
    ///
    /// # Errors
    /// I/O errors.
    pub fn finish(mut self) -> io::Result<W> {
        let footer_offset = self.position;
        self.out.write_all(INDEX_MAGIC)?;
        self.out.write_all(&u32::try_from(self.index.len()).map_err(io::Error::other)?.to_le_bytes())?;
        for e in &self.index {
            self.out.write_all(&e.generation.to_le_bytes())?;
            self.out.write_all(&[e.board, 0, 0, 0])?;
            self.out.write_all(&e.sim_time_us.to_le_bytes())?;
            self.out.write_all(&e.offset.to_le_bytes())?;
        }
        self.out.write_all(&[u8::from(self.lossy)])?;
        self.out.write_all(&footer_offset.to_le_bytes())?;
        self.out.write_all(END_MAGIC)?;
        self.out.flush()?;
        let _ = self.entries;
        Ok(self.out)
    }
}

/// Why reading stopped early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// Not an `.sbrec` file or an unsupported version (offset of the problem).
    Format(u64, String),
}

/// A recording read fully into memory.
#[derive(Debug, Clone)]
pub struct Recording {
    /// Header metadata.
    pub meta: Meta,
    /// Complete entries in file order.
    pub entries: Vec<Entry>,
    /// True when the file ended inside an entry or had trailing garbage after the last complete one.
    pub truncated: bool,
    /// Footer index, when the footer was present and valid.
    pub index: Option<Vec<IndexEntry>>,
    /// Footer lossy flag (false when no footer).
    pub lossy: bool,
}

/// zstd frame magic.
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// Compresses a recording (`.sbrec.zst`).
///
/// # Errors
/// I/O errors.
pub fn compress(data: &[u8], level: i32) -> io::Result<Vec<u8>> {
    zstd::stream::encode_all(data, level)
}

/// Reads a whole recording; a zstd-compressed file is detected by its magic and decompressed first.
///
/// # Errors
/// A [`ReadError`] for a bad magic or version; truncation is not an error.
pub fn read<R: Read>(mut input: R) -> Result<Recording, ReadError> {
    let mut data = Vec::new();
    input.read_to_end(&mut data).map_err(|e| ReadError::Format(0, e.to_string()))?;
    if data.starts_with(&ZSTD_MAGIC) {
        data = zstd::stream::decode_all(data.as_slice())
            .map_err(|e| ReadError::Format(0, format!("zstd: {e}")))?;
    }
    parse(&data)
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?))
}

/// Parses `data` as a recording.
///
/// # Errors
/// See [`read`].
pub fn parse(data: &[u8]) -> Result<Recording, ReadError> {
    if data.get(..8) != Some(MAGIC.as_slice()) {
        return Err(ReadError::Format(0, "bad magic".into()));
    }
    let version = u16::from_le_bytes([*data.get(8).unwrap_or(&0), *data.get(9).unwrap_or(&0)]);
    if version != FORMAT_VERSION {
        return Err(ReadError::Format(8, format!("unsupported format version {version}")));
    }
    let meta_length = u32_at(data, 12).ok_or_else(|| ReadError::Format(12, "short header".into()))? as usize;
    let meta_bytes =
        data.get(16..16 + meta_length).ok_or_else(|| ReadError::Format(16, "meta cut short".into()))?;
    let meta: Meta = serde_json::from_slice(meta_bytes).map_err(|e| ReadError::Format(16, e.to_string()))?;
    let mut at = 16 + meta_length;
    let mut entries = Vec::new();
    let mut truncated = false;
    let footer_start = footer_offset(data);
    let end = footer_start.map_or(data.len(), |f| f as usize);
    while at < end {
        let Some(length) = u32_at(data, at).map(|l| l as usize) else {
            truncated = true;
            break;
        };
        if length < ENTRY_HEADER || at + 4 + length > end {
            truncated = true;
            break;
        }
        let e = &data[at + 4..at + 4 + length];
        entries.push(Entry {
            kind: e[0],
            board: e[1],
            generation: u32_at(e, 4).unwrap_or(0),
            wall_offset_us: u64_at(e, 8).unwrap_or(0),
            body: e[ENTRY_HEADER..].to_vec(),
            offset: at as u64,
        });
        at += 4 + length;
    }
    let (index, lossy) = footer_start.map_or((None, false), |f| parse_footer(data, f as usize));
    Ok(Recording { meta, entries, truncated, index, lossy })
}

fn footer_offset(data: &[u8]) -> Option<u64> {
    let n = data.len();
    if n < 17 || &data[n - 8..] != END_MAGIC {
        return None;
    }
    let offset = u64_at(data, n - 16)?;
    let start = usize::try_from(offset).ok()?;
    (data.get(start..start.checked_add(8)?) == Some(INDEX_MAGIC.as_slice())).then_some(offset)
}

fn parse_footer(data: &[u8], at: usize) -> (Option<Vec<IndexEntry>>, bool) {
    let Some(count) = u32_at(data, at + 8).map(|c| c as usize) else { return (None, false) };
    // A corrupt count must not drive a huge allocation: no more entries than the file can hold.
    let mut index = Vec::with_capacity(count.min(data.len() / 24));
    for i in 0..count {
        let base = at + 12 + i * 24;
        let (Some(generation), Some(&board), Some(sim_time_us), Some(offset)) =
            (u32_at(data, base), data.get(base + 4), u64_at(data, base + 8), u64_at(data, base + 16))
        else {
            return (None, false);
        };
        index.push(IndexEntry { generation, board, sim_time_us, offset });
    }
    let lossy = data.get(at + 12 + count * 24).copied().unwrap_or(0) != 0;
    (Some(index), lossy)
}

impl Recording {
    /// File offset of the last indexed entry at or before `sim_time_us` for `board`, using the footer, or a scan
    /// of packet entries when there is no footer; the two agree.
    #[must_use]
    pub fn seek(&self, board: BoardSlot, sim_time_us: u64) -> Option<u64> {
        if let Some(index) = &self.index {
            return index
                .iter()
                .rfind(|e| e.board == board && e.sim_time_us <= sim_time_us)
                .map(|e| e.offset);
        }
        let mut found = None;
        let mut last = None::<u64>;
        for e in self.entries.iter().filter(|e| e.kind == entry::FROM_FIRMWARE && e.board == board) {
            let Some(t) = packet_time(&e.body) else { continue };
            if last.is_none_or(|l| t >= l + 1_000_000) {
                last = Some(t);
                if t <= sim_time_us {
                    found = Some(e.offset);
                }
            }
        }
        found
    }
}

/// Largest record time in a packet (the value the writer indexes).
#[must_use]
pub fn packet_time(packet: &[u8]) -> Option<u64> {
    crate::packet::validate_packet(packet).ok()?;
    crate::packet::RecordIter::new(packet).map(|r| r.time_us).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> Meta {
        Meta {
            created: "2026-11-22 10:00:00".into(),
            bench_version: "0".into(),
            machine_id: "m".into(),
            note: String::new(),
            ..Default::default()
        }
    }

    fn sample(finish: bool) -> Vec<u8> {
        let mut w = Writer::new(Vec::new(), &meta()).unwrap();
        w.append(entry::GENERATION_START, 0, 1, 0, None, b"{}").unwrap();
        for i in 0..5u64 {
            w.append(entry::FROM_FIRMWARE, 0, 1, i * 10, Some(i * 1_000_000), &[i as u8; 33]).unwrap();
        }
        w.append(entry::TO_FIRMWARE, 0, 1, 99, None, &[7]).unwrap();
        w.append(entry::NOTE, 1, 1, 100, None, b"hi").unwrap();
        if finish {
            w.finish().unwrap()
        } else {
            w.out
        }
    }

    #[test]
    fn round_trip_is_exact() {
        let r = parse(&sample(true)).unwrap();
        assert_eq!(r.meta, meta());
        assert_eq!(r.entries.len(), 8);
        assert_eq!(r.entries[1].body, vec![0u8; 33]);
        assert_eq!((r.entries[6].kind, r.entries[6].body.as_slice()), (entry::TO_FIRMWARE, [7].as_slice()));
        assert!(!r.truncated && !r.lossy);
        assert_eq!(r.index.as_ref().map(Vec::len), Some(5));
    }

    #[test]
    fn every_truncation_point_keeps_the_complete_prefix() {
        let full = sample(true);
        let whole = parse(&full).unwrap().entries.len();
        let header = 16 + serde_json::to_vec(&meta()).unwrap().len();
        let mut last = 0;
        for cut in header..full.len() {
            let r = parse(&full[..cut]).unwrap();
            assert!(r.entries.len() >= last && r.entries.len() <= whole, "cut {cut}");
            last = r.entries.len();
            for (a, b) in r.entries.iter().zip(parse(&full).unwrap().entries.iter()) {
                assert_eq!(a, b);
            }
        }
    }

    #[test]
    fn corrupt_length_is_truncation_and_bad_magic_is_an_error() {
        let mut data = sample(false);
        let first = 16 + serde_json::to_vec(&meta()).unwrap().len();
        data[first..first + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        let r = parse(&data).unwrap();
        assert!(r.truncated && r.entries.is_empty());
        let mut bad = sample(false);
        bad[0] = b'X';
        assert!(matches!(parse(&bad), Err(ReadError::Format(0, _))));
    }

    #[test]
    fn seek_by_footer_and_by_scan_agree() {
        // entries carry packets that are not valid records, so the scan path has no times; compare on a real packet
        let mut packet = Vec::new();
        for t in [0u64, 2_500_000, 5_100_000] {
            let mut p = Vec::new();
            crate::put_record(&mut p, 1, 0, 1, t, &[1]);
            packet.push(p);
        }
        let mut w = Writer::new(Vec::new(), &meta()).unwrap();
        for p in &packet {
            let t = packet_time(p).unwrap();
            w.append(entry::FROM_FIRMWARE, 0, 1, 0, Some(t), p).unwrap();
        }
        let with = parse(&w.finish().unwrap()).unwrap();
        let mut without = with.clone();
        without.index = None;
        for t in [0, 2_400_000, 2_600_000, 9_000_000] {
            assert_eq!(with.seek(0, t), without.seek(0, t), "time {t}");
        }
        assert_eq!(with.seek(0, 3_000_000), Some(with.entries[1].offset));
    }
}
