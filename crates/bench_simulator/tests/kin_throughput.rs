//! Plan 03 step 3.19: the machine model with its solver and segmenter keeps up with 300 000 step pulses per second
//! on the linear delta, the slowest solver. Run in release; debug builds only print the figure.
use bench_config::machine_template;
use bench_ingest::event::BenchEventKind;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_machine::Machine;
use bench_types::{BoardId, NullLogger};
use std::sync::Arc;
use std::time::Instant;

#[test]
fn delta_model_and_segmenter_keep_up_with_300k_pulses_per_second() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/streams/kin_linear_delta.sbrec.zst");
    let raw = std::fs::read(path).expect("fixture");
    let events = replay(&sbrec::read(raw.as_slice()).expect("parses"), ReplayMode::AsFastAsPossible).events;
    let pulses = events.iter().filter(|e| matches!(e.kind, BenchEventKind::Step { .. })).count();
    assert!(pulses > 1000, "{pulses}");
    let def = Arc::new(machine_template("delta_printer_r120").unwrap().definition().unwrap());
    let board = BoardId::from_index(0);
    // Best of five: the figure is a capability, not the load of the host at one moment.
    let best = (0..5)
        .map(|_| {
            let mut machine = Machine::new(def.clone(), &[], Arc::new(NullLogger)).expect("machine builds");
            let start = Instant::now();
            for event in &events {
                std::hint::black_box(machine.apply(&board, event).len());
            }
            start.elapsed()
        })
        .min()
        .unwrap();
    #[allow(clippy::cast_precision_loss)]
    let rate = pulses as f64 / best.as_secs_f64();
    println!("THROUGHPUT pulses={pulses} best_ms={:.3} pulses_per_s={rate:.0}", best.as_secs_f64() * 1e3);
    if !cfg!(debug_assertions) {
        assert!(rate >= 300_000.0, "{rate} pulses/s");
    }
}
