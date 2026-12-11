//! AB-05 tests: record codec, state codec, bounds.
use bench_wire::state::{decode_state, encode_state, AxisTotals, ChannelState, FullState, PwmState};
use bench_wire::{parse_records, put_record, record_kind, ROUTE_BENCH};

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 24
    }
}

/// Kind, index, route, time and payload of one generated record.
type Spec = (u8, u8, u8, u64, Vec<u8>);

fn random_batch(rng: &mut Lcg) -> (Vec<u8>, Vec<Spec>) {
    let mut batch = Vec::new();
    let mut want = Vec::new();
    for _ in 0..=(rng.next() % 12) {
        let kind = (rng.next() % 13 + 1) as u8;
        let payload: Vec<u8> = (0..rng.next() % 40).map(|_| rng.next() as u8).collect();
        let (index, route, time) = ((rng.next() % 8) as u8, ROUTE_BENCH, rng.next());
        put_record(&mut batch, kind, index, route, time, &payload);
        want.push((kind, index, route, time, payload));
    }
    (batch, want)
}

#[test]
fn records_round_trip() {
    let mut rng = Lcg(1);
    for _ in 0..300 {
        let (batch, want) = random_batch(&mut rng);
        let got = parse_records(&batch).expect("parse");
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert_eq!((g.kind, g.index, g.route, g.time_us, &g.payload), (w.0, w.1, w.2, w.3, &w.4));
        }
    }
}

#[test]
fn truncation_and_corruption_never_panic() {
    let mut rng = Lcg(2);
    for _ in 0..300 {
        let (batch, _) = random_batch(&mut rng);
        for cut in 0..batch.len() {
            let _ = parse_records(&batch[..cut]);
        }
        let mut bad = batch.clone();
        let at = (rng.next() as usize) % bad.len();
        bad[at] ^= 0xFF;
        let _ = parse_records(&bad);
        // Length-field corruption of the first record: larger than the packet is rejected.
        let mut huge = batch.clone();
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_records(&huge).is_none());
    }
}

#[test]
fn bounds() {
    assert_eq!(parse_records(&[]).map(|r| r.len()), Some(0));
    let mut batch = Vec::new();
    put_record(&mut batch, record_kind::HELLO, 0, ROUTE_BENCH, 5, &[]);
    assert_eq!(parse_records(&batch).unwrap().len(), 1);
    batch.extend_from_slice(&[1, 2, 3]);
    assert!(parse_records(&batch).is_none());
}

fn state(rng: &mut Lcg) -> FullState {
    let mut pins = [0u8; bench_wire::state::PIN_BITMAP_BYTES];
    for b in &mut pins {
        *b = rng.next() as u8;
    }
    FullState {
        axes: (0..(rng.next() % 6) as u8)
            .map(|axis| AxisTotals {
                axis,
                position: rng.next() as i64 - (1 << 39),
                up: rng.next(),
                down: rng.next(),
            })
            .collect(),
        pins,
        channels: (0..rng.next() % 4)
            .map(|_| ChannelState { centi: rng.next() as i64 % 30000 - 1000, heater: rng.next() as u8 })
            .collect(),
        pwm: (0..rng.next() % 4)
            .map(|c| PwmState { channel: c as u8, duty: rng.next() as u16, frequency: rng.next() as u32 })
            .collect(),
    }
}

#[test]
fn state_round_trip_both_formats() {
    let mut rng = Lcg(3);
    for _ in 0..200 {
        let s = state(&mut rng);
        assert_eq!(decode_state(&encode_state(&s, 2), 2), Some(s.clone()));
        let mut f1 = s.clone();
        f1.pwm.clear();
        assert_eq!(decode_state(&encode_state(&s, 1), 1), Some(f1));
    }
    assert!(decode_state(&[9], 2).is_none());
}

#[test]
fn no_udp_layer_identifiers() {
    let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap().to_ascii_lowercase();
            for word in ["udp", "crc", "datagram"] {
                assert!(!text.contains(word), "{word} found in {}", path.display());
            }
        }
    }
}

#[test]
fn probe_cycle_records_report_arm_and_disarm() {
    use bench_wire::decoder::{DecodeOutput, Decoder};

    let mut decoder = Decoder::new(0, 1);
    let mut bytes = Vec::new();
    let mut armed = 41u32.to_le_bytes().to_vec();
    armed.extend_from_slice(&5_000u32.to_le_bytes());
    put_record(&mut bytes, 14, 26, ROUTE_BENCH, 10, &armed);
    put_record(&mut bytes, 14, 26, ROUTE_BENCH, 20, &41u32.to_le_bytes());
    let mut output = DecodeOutput::default();
    decoder.decode_packet(&bytes, &mut output);
    use bench_wire::event::BenchEventKind::ProbeCycle;
    assert!(output.warnings.is_empty(), "{:?}", output.warnings);
    assert!(
        matches!(
            output.events.as_slice(),
            [first, second]
            if first.time.0 == 10 && second.time.0 == 20
                && matches!(first.kind, ProbeCycle { pin, token: 41, feed_um_s: Some(5_000) } if pin.0 == 26)
                && matches!(second.kind, ProbeCycle { pin, token: 41, feed_um_s: None } if pin.0 == 26)
        ),
        "{:?}",
        output.events
    );
}

#[test]
fn homing_cycle_requires_a_nonzero_token_and_axis_mask() {
    use bench_wire::decoder::{DecodeOutput, Decoder};
    use bench_wire::event::{BenchEventKind::HomingCycle, HomingMotion};
    let mut decoder = Decoder::new(0, 1);
    let mut bytes = Vec::new();
    let mut arm = 41u32.to_le_bytes().to_vec();
    arm.extend_from_slice(&5_000u32.to_le_bytes());
    arm.extend_from_slice(&[0b101, 1]);
    put_record(&mut bytes, bench_wire::record_kind::HOMING, 0, ROUTE_BENCH, 10, &arm);
    arm.extend_from_slice(&2u32.to_le_bytes());
    put_record(&mut bytes, bench_wire::record_kind::HOMING, 0, ROUTE_BENCH, 15, &arm);
    put_record(&mut bytes, bench_wire::record_kind::HOMING, 0, ROUTE_BENCH, 20, &41u32.to_le_bytes());
    arm[8] = 0;
    put_record(&mut bytes, bench_wire::record_kind::HOMING, 0, ROUTE_BENCH, 25, &arm);
    arm[..4].fill(0);
    put_record(&mut bytes, bench_wire::record_kind::HOMING, 0, ROUTE_BENCH, 30, &arm[..4]);
    let mut output = DecodeOutput::default();
    decoder.decode_packet(&bytes, &mut output);
    assert!(matches!(output.events.as_slice(), [armed, extended_arm, timing, disarmed]
        if matches!(armed.kind, HomingCycle {
            token: 41, motion: Some(HomingMotion { axes: 0b101, feed_milli_units_s: 5_000, backing_off: true }),
        }) && extended_arm.kind == armed.kind
        && matches!(timing.kind, bench_wire::event::BenchEventKind::HomingDebounce { token: 41, polls: 2 })
        && matches!(disarmed.kind, HomingCycle { token: 41, motion: None })));
    assert_eq!(decoder.counters.records_bad, 2);
}
