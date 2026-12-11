//! Robustness (plan 02 step 2.15): the proptest-style equivalent of the fuzz targets with a deterministic generator,
//! plus bounded memory. `cargo-fuzz` needs a nightly toolchain, which the build host does not provide.
use bench_ingest::declare;
use bench_ingest::packet::{validate_packet, RecordIter};
use bench_ingest::sbrec;
use bench_ingest::{DecodeOutput, Decoder};
use bench_wire::bytes::{put16, put32, put64};
use bench_wire::{put_record, record_kind as k};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
    /// Random bytes of a random length below `max`.
    fn some(&mut self, max: u64) -> Vec<u8> {
        let n = (self.next() % max) as usize;
        self.bytes(n)
    }
}

fn declared_decoder() -> Decoder {
    let mut d = Decoder::new(0, 1);
    let mut out = DecodeOutput::default();
    let mut hello = Vec::new();
    put16(&mut hello, 2);
    put32(&mut hello, 1);
    put64(&mut hello, 0);
    put32(&mut hello, 65536);
    hello.push(0);
    let mut p = Vec::new();
    put_record(&mut p, k::HELLO, 0, 1, 0, &hello);
    put_record(&mut p, k::DECLARE, 0, 1, 0, b"R\nA x alpha PA0 PA1 0 80\n");
    d.decode_packet(&p, &mut out);
    d
}

/// Mostly valid records with random fields and random corruption.
fn structured(rng: &mut Rng) -> Vec<u8> {
    let mut p = Vec::new();
    for _ in 0..(rng.next() % 12) {
        let payload = rng.some(24);
        let (kind, index, route, time) =
            ((rng.next() % 16) as u8, rng.next() as u8, (rng.next() % 4) as u8, rng.next() % 1_000_000);
        put_record(&mut p, kind, index, route, time, &payload);
    }
    if !p.is_empty() && rng.next().is_multiple_of(3) {
        let at = (rng.next() as usize) % p.len();
        p[at] ^= rng.next() as u8;
    }
    if rng.next().is_multiple_of(5) {
        p.truncate((rng.next() as usize) % (p.len() + 1));
    }
    p
}

#[test]
fn a_million_random_and_structured_packets_never_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut decoder = declared_decoder();
    let mut out = DecodeOutput::default();
    for i in 0..1_000_000u32 {
        let packet = if i % 2 == 0 { structured(&mut rng) } else { rng.some(200) };
        if validate_packet(&packet).is_ok() {
            let _ = RecordIter::new(&packet).count();
        }
        decoder.decode_packet(&packet, &mut out);
        out.events.clear();
        out.warnings.clear();
    }
}

#[test]
fn random_declaration_text_state_bodies_and_recordings_never_panic() {
    let mut rng = Rng(42);
    let words =
        ["A", "R", "N", "C", "W", "x", "alpha", "PA0", "PK15", "P", "-1", "80", "1e999", "\u{ff}", "\n", " "];
    for _ in 0..200_000 {
        let mut text = String::new();
        for _ in 0..(rng.next() % 20) {
            text.push_str(words[(rng.next() % words.len() as u64) as usize]);
            text.push(if rng.next().is_multiple_of(4) { '\n' } else { ' ' });
        }
        let mut thermal = 0;
        let _ = declare::parse(&text, &mut thermal);
    }
    for _ in 0..200_000 {
        let body = rng.some(120);
        let _ = bench_wire::state::decode_state(&body, 2);
        let _ = bench_wire::state::decode_state(&body, 1);
    }
    for _ in 0..100_000 {
        let mut data = b"SBREC\r\n\x1a\x01\x00\x00\x00".to_vec();
        data.extend_from_slice(&rng.some(300));
        let _ = sbrec::parse(&data);
    }
}

fn resident_kib() -> u64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    statm.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 4
}

#[test]
fn a_gibibyte_of_random_packets_stays_within_64_mib_of_baseline() {
    let mut rng = Rng(7);
    let mut decoder = declared_decoder();
    let mut out = DecodeOutput::default();
    let block = rng.bytes(1 << 20);
    let baseline = resident_kib();
    let mut peak = baseline;
    for round in 0..1024usize {
        // 1 MiB of random bytes cut into 4000-byte packets at a rotating offset
        for chunk in block[(round * 37) % 1000..].chunks(4000) {
            decoder.decode_packet(chunk, &mut out);
            out.events.clear();
            out.warnings.clear();
        }
        peak = peak.max(resident_kib());
    }
    assert!(peak - baseline < 64 * 1024, "resident memory grew by {} KiB", peak - baseline);
}
