//! Recompute electrical input transitions from a recording and compare with the sent packets.
use crate::run::Simulation;
use crate::sink::{ReturnOp, ReturnSink};
use bench_config::board::SimulatorSetup;
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, RecordedInput, ReplayMode};
use bench_ingest::sbrec::{self, InitialInput};
use bench_types::logging::NullLogger;
use bench_types::snapshot::ControlCommand;
use clap::Parser;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
#[command(about = "Compare modelled input transitions with the answers in an sbrec file")]
struct Args {
    recording: PathBuf,
    #[arg(long)]
    data_dir: Option<String>,
    /// Initial workpiece JSON accepted by the create-workpiece API.
    #[arg(long)]
    stock: Option<PathBuf>,
    /// Require the model event to match the decoded event count at each return packet.
    /// Live decoder read-ahead can cause harmless differences in this count.
    #[arg(long)]
    strict_packet_position: bool,
}

type PinKey = (u8, u32, u8);

#[derive(Default)]
struct Trace {
    levels: BTreeMap<(u8, u8), u8>,
    edges: BTreeMap<PinKey, Vec<RecordedInput>>,
    generations: BTreeMap<u8, u32>,
    position: u64,
    ordered_edges: BTreeMap<(u8, u32), Vec<RecordedInput>>,
    ordered_inputs: bool,
}

impl Trace {
    fn new(initial: &[InitialInput], ordered_inputs: bool) -> Self {
        let levels = initial.iter().map(|input| ((input.board, input.pin), u8::from(input.level))).collect();
        Self { levels, ordered_inputs, ..Self::default() }
    }

    fn push(&mut self, edge: RecordedInput) {
        let key = (edge.board, edge.generation, edge.pin);
        // A restart reasserts the last physical level even though its board clock resets.
        // Compare transitions across that boundary without assigning a motion time to the reassertion.
        if self.levels.insert((edge.board, edge.pin), edge.level) != Some(edge.level) {
            self.edges.entry(key).or_default().push(edge);
            if self.ordered_inputs {
                self.ordered_edges.entry((edge.board, edge.generation)).or_default().push(edge);
            }
        }
    }
}

impl ReturnSink for Trace {
    fn write(&mut self, slot: u8, ops: &[ReturnOp]) {
        let Some(&generation) = self.generations.get(&slot) else { return };
        let edges = ops.iter().filter_map(|op| match *op {
            ReturnOp::SetInput { pin, level, at_us, source_event } => {
                Some((pin.0, (u8::from(level), at_us, source_event, None)))
            }
            ReturnOp::SetHeldInput { pin, level, at_us, source_event, held_event } => {
                Some((pin.0, (u8::from(level), at_us, source_event, held_event)))
            }
            ReturnOp::ReleaseInput { pin, at_us, source_event } => {
                Some((pin.0, (2, at_us, source_event, None)))
            }
            _ => None,
        });
        let ordered_inputs = self.ordered_inputs;
        let mut deliver = |(pin, (level, at_us, source_event, held_event))| {
            self.push(RecordedInput {
                position: self.position,
                source_event,
                held_event,
                board: slot,
                generation,
                pin,
                level,
                at_us,
            });
        };
        if ordered_inputs {
            edges.for_each(deliver);
        } else {
            edges.collect::<BTreeMap<_, _>>().into_iter().for_each(&mut deliver);
        }
    }
}

fn first_difference(
    expected: &[RecordedInput],
    actual: &[RecordedInput],
    strict_packet_position: bool,
) -> Option<usize> {
    expected
        .iter()
        .zip(actual)
        .position(|(written, model)| {
            written.pin != model.pin
                || written.level != model.level
                || written.at_us.abs_diff(model.at_us) > 1
                || match written.source_event {
                    Some(position) => model.source_event != Some(position),
                    None => model.position > written.position,
                }
                || written.held_event != model.held_event
                || if written.held_event.is_some() {
                    // The held event is the precise release authorization. Multiple already-decoded
                    // events may precede the socket write, but it must never precede that authorization.
                    written.position < model.position
                } else {
                    strict_packet_position && model.position != written.position
                }
        })
        .or_else(|| (expected.len() != actual.len()).then_some(expected.len().min(actual.len())))
}

fn check_observations(events: &[BenchEvent]) -> Result<(usize, usize), String> {
    let mut last_applied = BTreeMap::new();
    let mut last_read = BTreeMap::new();
    let (mut applications, mut reads) = (0, 0);
    for event in events {
        let BenchEventKind::InputObservation(observation) = &event.kind else { continue };
        let key = (event.board, event.generation, observation.pin.0);
        let valid = if observation.first_read {
            reads += 1;
            let distinct = last_read.insert(key, observation.command_id) != Some(observation.command_id);
            // Recording can start after the application and before the read.
            distinct
                && last_applied.get(&key).is_none_or(|applied: &bench_ingest::event::InputObservation| {
                    applied.command_id < observation.command_id
                        || (applied.command_id == observation.command_id
                            && applied.level == observation.level
                            && applied.requested_at == observation.requested_at
                            && applied.observed_at <= observation.observed_at)
                })
        } else {
            applications += 1;
            last_applied.insert(key, *observation).is_none_or(|previous| {
                previous.command_id < observation.command_id
                    && previous.observed_at <= observation.observed_at
            })
        };
        if !valid || observation.observed_at > event.time {
            return Err(format!(
                "invalid input observation for board {} generation {} pin {} command {}",
                event.board, event.generation, observation.pin.0, observation.command_id
            ));
        }
    }
    Ok((applications, reads))
}

fn verify(args: &Args) -> Result<bool, String> {
    let bytes = std::fs::read(&args.recording).map_err(|err| err.to_string())?;
    let recording = sbrec::read(bytes.as_slice()).map_err(|err| format!("{err:?}"))?;
    if recording.truncated || recording.lossy || recording.index.is_none() {
        return Err("verification requires a complete recording with no dropped packets".into());
    }
    let meta = &recording.meta;
    let initial = meta.initial_inputs.as_deref().ok_or("recording predates input-answer capture")?;
    let definition = meta.definition.clone().ok_or("recording has no machine definition")?;
    let setup = SimulatorSetup {
        definition: serde_json::from_value(definition).map_err(|err| err.to_string())?,
        machine_revision: meta.machine_revision,
        boards: vec![],
    };
    let mut sim = Simulation::new(&meta.machine_id, 1, Arc::new(NullLogger));
    sim.configure_replay_speed(None);
    sim.configure_probe_answer_replay(meta.probe_pacing);
    if let Some(dir) = &args.data_dir {
        sim.set_mesh_data_dir(std::path::Path::new(dir));
        crate::control::load_libraries(&mut sim, &NullLogger, dir);
    }
    sim.configure(&meta.machine_id, 1, &setup.to_json()?);
    if sim.machine_state().is_none() {
        return Err("recorded machine definition could not be configured".into());
    }
    if let Some(stock) = &args.stock {
        let request = std::fs::read_to_string(stock).map_err(|err| err.to_string())?;
        sim.command(&ControlCommand::CreateWorkpiece(request), 0).map_err(|err| err.message)?;
    }
    if let Some(baseline) = &meta.initial_state {
        sim.set_motion_baseline(serde_json::from_value(baseline.clone()).map_err(|err| err.to_string())?);
    }
    let decoded = replay(&recording, ReplayMode::AsFastAsPossible);
    if decoded.events.is_empty() {
        return Err("recording contains no decoded firmware events".into());
    }
    let (applications, reads) = check_observations(&decoded.events)?;
    let mut expected = Trace::new(initial, meta.ordered_inputs);
    let mut final_releases = std::collections::BTreeSet::new();
    for drain in &decoded.input_drains {
        if !drain.applied || drain.release_indices.len() != usize::from(drain.release_count) {
            return Err(format!(
                "unconfirmed final input release on board {} generation {}",
                drain.board, drain.generation
            ));
        }
        final_releases.extend(drain.release_indices.iter().copied());
    }
    for (index, edge) in decoded.recorded_returns.into_iter().enumerate() {
        // Final releases are an explicit stop action. Their firmware receipt proves application
        // independently of the motion model being replayed here.
        if !final_releases.contains(&index) {
            expected.push(edge);
        }
    }
    let mut actual = Trace::new(initial, meta.ordered_inputs);
    for event in decoded.events {
        if actual.generations.insert(event.board, event.generation).is_none() {
            sim.attach(&format!("board{}", event.board), event.generation)
                .ok_or("recording contains an invalid board slot")?;
        }
        actual.position += 1;
        let finish_declaration = matches!(event.kind, bench_ingest::BenchEventKind::FullState(_));
        sim.on_item(PipelineItem::Events(vec![event]));
        if finish_declaration {
            sim.on_idle();
        }
        sim.flush(&mut actual);
    }
    sim.on_idle();
    sim.flush(&mut actual);
    let pins: std::collections::BTreeSet<_> = expected.edges.keys().chain(actual.edges.keys()).collect();
    let mut mismatched_pins = 0;
    for key in pins {
        let written = expected.edges.get(key).map_or(&[][..], Vec::as_slice);
        let modelled = actual.edges.get(key).map_or(&[][..], Vec::as_slice);
        if let Some(index) = first_difference(written, modelled, args.strict_packet_position) {
            mismatched_pins += 1;
            if mismatched_pins <= 20 {
                println!(
                    "{}",
                    json!({ "type": "error", "code": "ANSWER_MISMATCH",
                    "board": key.0, "generation": key.1, "pin": key.2,
                    "recorded": written.get(index), "modelled": modelled.get(index) })
                );
            }
        }
    }
    let ordered_keys: std::collections::BTreeSet<_> =
        expected.ordered_edges.keys().chain(actual.ordered_edges.keys()).collect();
    let mut mismatched_board_orders = 0;
    for key in ordered_keys {
        let written = expected.ordered_edges.get(key).map_or(&[][..], Vec::as_slice);
        let modelled = actual.ordered_edges.get(key).map_or(&[][..], Vec::as_slice);
        if let Some(index) = first_difference(written, modelled, args.strict_packet_position) {
            mismatched_board_orders += 1;
            println!(
                "{}",
                json!({ "type": "error", "code": "ANSWER_ORDER_MISMATCH",
                "board": key.0, "generation": key.1,
                "recorded": written.get(index), "modelled": modelled.get(index) })
            );
        }
    }
    println!(
        "{}",
        json!({ "type": "summary", "events": actual.position,
        "recorded_transitions": expected.edges.values().map(Vec::len).sum::<usize>(),
        "mismatched_pins": mismatched_pins, "mismatched_board_orders": mismatched_board_orders,
        "recorded_input_applications": applications, "recorded_first_reads": reads })
    );
    Ok(mismatched_pins == 0 && mismatched_board_orders == 0)
}

/// CLI exit 1 identifies changed answers. Exit 2 identifies an unavailable reference.
pub fn run_cli(args: &[String]) -> i32 {
    match verify(&Args::parse_from(args)) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(message) => {
            println!(
                "{}",
                json!({ "type": "error", "code": "replay.reference_unavailable", "message": message })
            );
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_batch_pulse_and_cross_pin_order_are_retained_in_new_recordings() {
        use bench_types::PinIndex;
        for ordered in [false, true] {
            let mut trace = Trace::new(&[], ordered);
            trace.generations.insert(0, 3);
            let edge =
                |pin, level| ReturnOp::SetInput { pin: PinIndex(pin), level, at_us: 50, source_event: None };
            trace.write(0, &[edge(23, true), edge(24, true), edge(23, false)]);
            let pulse = &trace.edges[&(0, 3, 23)];
            if ordered {
                assert_eq!(pulse.iter().map(|edge| edge.level).collect::<Vec<_>>(), [1, 0]);
                let board = &trace.ordered_edges[&(0, 3)];
                assert_eq!(board.iter().map(|edge| edge.pin).collect::<Vec<_>>(), [23, 24, 23]);
                assert_eq!(first_difference(board, &[board[1], board[0], board[2]], false), Some(0));
            } else {
                assert_eq!(pulse.iter().map(|edge| edge.level).collect::<Vec<_>>(), [0]);
            }
        }
    }

    #[test]
    fn pin_trace_ignores_reassertions_and_checks_time_and_order() {
        let initial = InitialInput { board: 1, generation: 3, pin: 23, level: false };
        let mut trace = Trace::new(&[initial], true);
        let low = RecordedInput {
            source_event: None,
            held_event: None,
            position: 2,
            board: 1,
            generation: 3,
            pin: 23,
            level: 0,
            at_us: 10,
        };
        trace.push(low);
        assert!(trace.edges.is_empty());
        let high = RecordedInput { position: 9, level: 1, at_us: 20, ..low };
        trace.push(high);
        trace.push(high);
        let expected = &trace.edges[&(1, 3, 23)];
        assert_eq!(expected, &[high]);
        assert_eq!(first_difference(expected, &[RecordedInput { at_us: 21, ..high }], true), None);
        let read_ahead = [RecordedInput { position: 8, ..high }];
        assert_eq!(first_difference(expected, &read_ahead, false), None);
        assert_eq!(first_difference(expected, &read_ahead, true), Some(0));
        assert_eq!(first_difference(expected, &[RecordedInput { at_us: 22, ..high }], false), Some(0));
        assert_eq!(first_difference(expected, &[RecordedInput { position: 10, ..high }], false), Some(0));
        assert_eq!(first_difference(expected, &[], false), Some(0));

        let origin = bench_ingest::event::EventPosition { board: 1, generation: 3, ordinal: 42 };
        let positioned = RecordedInput { source_event: Some(origin), ..high };
        assert_eq!(
            first_difference(&[positioned], &[RecordedInput { position: 55, ..positioned }], false),
            None
        );
        assert_eq!(
            first_difference(
                &[positioned],
                &[RecordedInput {
                    source_event: Some(bench_ingest::event::EventPosition { ordinal: 43, ..origin }),
                    ..positioned
                }],
                false
            ),
            Some(0)
        );
        let held = bench_ingest::event::EventPosition { ordinal: 45, ..origin };
        let modelled = RecordedInput { held_event: Some(held), ..positioned };
        let written = RecordedInput { position: modelled.position + 2, ..modelled };
        assert_eq!(first_difference(&[written], &[modelled], true), None);
        assert_eq!(first_difference(&[positioned], &[modelled], true), Some(0));
        assert_eq!(
            first_difference(
                &[RecordedInput { position: modelled.position - 1, ..written }],
                &[modelled],
                true
            ),
            Some(0),
        );
        let wrong_hold = bench_ingest::event::EventPosition { ordinal: 46, ..held };
        for strict in [false, true] {
            assert_eq!(
                first_difference(
                    &[RecordedInput { held_event: Some(wrong_hold), ..written }],
                    &[modelled],
                    strict
                ),
                Some(0),
            );
        }
    }
}
