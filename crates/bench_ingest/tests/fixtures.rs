//! Conversion of the real-firmware `.rawrec` fixtures and cross-checks (plan 02 steps 2.9, 2.10, 2.13).
use bench_ingest::rawrec;
use bench_ingest::replay::{event_hash, replay, ReplayMode};
use bench_ingest::sbrec::{self, Meta};
use bench_ingest::{DecodeOutput, Decoder};

const NAMES: [&str; 8] = [
    "fw_heater",
    "fw_homing",
    "fw_laser_duty",
    "fw_probe",
    "fw_restart",
    "fw_square_20mm",
    "fw_square_full",
    "fw_tool_change",
];

fn raw(name: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../fixtures/streams/{name}.rawrec.fixture"));
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn meta() -> Meta {
    Meta {
        created: String::new(),
        bench_version: "t".into(),
        machine_id: "fixture".into(),
        note: String::new(),
        ..Default::default()
    }
}

fn converted(name: &str) -> sbrec::Recording {
    sbrec::parse(&rawrec::convert(&raw(name), Vec::new(), &meta()).unwrap()).unwrap()
}

#[test]
fn every_fixture_converts_and_decodes_the_same_as_the_raw_packets() {
    for name in NAMES {
        let data = raw(name);
        let recs = rawrec::records(&data).unwrap();
        let mut decoder = Decoder::new(
            0,
            converted(name)
                .entries
                .iter()
                .find(|e| e.kind == sbrec::entry::GENERATION_START)
                .unwrap()
                .generation,
        );
        let mut direct = DecodeOutput::default();
        for p in rawrec::packets(&recs) {
            decoder.decode_packet(&p, &mut direct);
        }
        let conv = converted(name);
        let first =
            conv.entries.iter().find(|e| e.kind == sbrec::entry::GENERATION_START).unwrap().generation;
        let mut replayed = replay(&conv, ReplayMode::AsFastAsPossible);
        assert!(!replayed.events.is_empty(), "{name}");
        // A raw decoder has one continuous ordinal counter. A replay decoder starts a new counter
        // after each firmware restart. Use generation changes in the independent raw Hello records
        // to compute the expected generation-local ordinal before comparing event contents.
        let mut firmware_generation = None;
        let mut generation_base = 0;
        for event in &mut direct.events {
            if let bench_ingest::BenchEventKind::Hello { generation, .. } = event.kind {
                if firmware_generation.replace(generation).is_some_and(|previous| previous != generation) {
                    generation_base = event.ordinal - 1;
                }
            }
            event.ordinal -= generation_base;
        }
        // Events stamped with the decoder cursor can begin at zero when a replay decoder starts.
        for (event, direct) in replayed.events.iter_mut().zip(&direct.events) {
            event.generation = first;
            if event.time.0 == 0 {
                event.time = direct.time;
            }
        }
        let diff = replayed.events.iter().zip(direct.events.iter()).position(|(a, b)| a != b);
        assert_eq!(
            (replayed.events.len(), diff.map(|i| (&replayed.events[i], &direct.events[i]))),
            (direct.events.len(), None),
            "{name}"
        );
        assert_eq!(replayed.events, direct.events, "{name}: converted decode differs from the raw decode");
    }
}

#[test]
fn replaying_a_fixture_twice_gives_the_same_hash_and_compression_changes_nothing() {
    for name in NAMES {
        let r = converted(name);
        let a = event_hash(&replay(&r, ReplayMode::AsFastAsPossible));
        let b = event_hash(&replay(&r, ReplayMode::AsFastAsPossible));
        assert_eq!(a, b, "{name}");
        let bytes = rawrec::convert(&raw(name), Vec::new(), &meta()).unwrap();
        let packed = sbrec::compress(&bytes, 3).unwrap();
        let back = sbrec::read(packed.as_slice()).unwrap();
        assert_eq!(event_hash(&replay(&back, ReplayMode::AsFastAsPossible)), a, "{name} after zstd");
        let stepped = replay(&r, ReplayMode::Stepped { until_us: Some(u64::MAX), events: None });
        assert_eq!(event_hash(&stepped), a, "{name} stepped");
    }
}

#[test]
fn the_square_fixture_has_the_expected_step_totals_and_no_divergence() {
    let r = replay(&converted("fw_square_20mm"), ReplayMode::AsFastAsPossible);
    let (mut up, mut down) = ([0u64; 2], [0u64; 2]);
    for e in &r.events {
        if let bench_ingest::BenchEventKind::Step { actuator, positive } = e.kind {
            if actuator.0 < 2 {
                if positive {
                    up[usize::from(actuator.0)] += 1;
                } else {
                    down[usize::from(actuator.0)] += 1;
                }
            }
        }
    }
    // the stored fixture is cut after the 8000th STEP record (its provenance note), all of them X up
    assert_eq!((up[0], up[1], down[0], down[1]), (8000, 0, 0, 0));
    assert!(r.counters.iter().all(|c| c.2.keyframes_diverged == 0), "{:?}", r.counters);
}

#[test]
fn the_restart_fixture_has_two_generations() {
    let r = converted("fw_restart");
    let starts = r.entries.iter().filter(|e| e.kind == sbrec::entry::GENERATION_START).count();
    let ends = r.entries.iter().filter(|e| e.kind == sbrec::entry::GENERATION_END).count();
    assert_eq!((starts, ends), (2, 1), "one restart means two generations");
    let events = replay(&r, ReplayMode::AsFastAsPossible).events;
    assert!(events.iter().any(|e| e.generation != events[0].generation));
}

#[test]
fn a_truncated_rawrec_is_an_error_not_a_panic() {
    let data = raw("fw_probe");
    assert!(rawrec::records(&data[..data.len() - 3]).is_err());
}

/// Event expectations per fixture: counts per kind, keyframe verdicts and the event hash. Refresh with
/// `scripts/refresh-event-expectations.sh` after a reviewed decoder change.
#[test]
fn expected_events_match_the_reviewed_files() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/expected");
    let mut failures = Vec::new();
    for name in NAMES {
        let r = replay(&converted(name), ReplayMode::AsFastAsPossible);
        let mut kinds = std::collections::BTreeMap::new();
        for e in &r.events {
            let label = format!("{:?}", e.kind);
            let label = label.split([' ', '(', '{']).next().unwrap_or("").to_owned();
            *kinds.entry(label).or_insert(0u64) += 1;
        }
        let (verified, uncertain, diverged) = r.counters.iter().fold((0, 0, 0), |a, c| {
            (a.0 + c.2.keyframes_verified, a.1 + c.2.keyframes_uncertain, a.2 + c.2.keyframes_diverged)
        });
        let actual = serde_json::json!({
            "fixture": name,
            "events": r.events.len(),
            "kinds": kinds,
            "keyframes_verified": verified,
            "keyframes_uncertain": uncertain,
            "keyframes_diverged": diverged,
            "warnings": r.warnings.len(),
            "hash": event_hash(&r),
        });
        assert_eq!(
            diverged, 0,
            "{name}: a real keyframe diverged (an adapter finding, not a decoder rule to relax)"
        );
        let path = dir.join(format!("{name}.events.json"));
        // Tests run on the build host, so the file cannot be rewritten here: the line is printed for the refresh script.
        println!("EXPECTED {name} {actual}");
        let Ok(text) = std::fs::read_to_string(&path) else {
            failures.push(format!(
                "{name}: {} missing (run scripts/refresh-event-expectations.sh)",
                path.display()
            ));
            continue;
        };
        let expected: serde_json::Value = serde_json::from_str(&text).unwrap();
        if actual != expected {
            failures.push(format!("{name}: differs from {}", path.display()));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
