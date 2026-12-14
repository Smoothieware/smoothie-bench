//! The state file through `Recorder::configure`: an intact one replaces the replay of what it covers; a
//! damaged, outdated or foreign one is ignored with a logged reason. Either way the result is the same.
use super::*;
use crate::recovery::{Recovered, Recorder};
use crate::session_journal::{journal_path, read_items_with_ends};
use crate::session_state::{self, previous_path, state_path};
use crate::sink::{ReturnOp, ReturnSink};
use bench_ingest::pipeline::PipelineItem;
use bench_types::{LogEvent, RecordingLogger};
use bench_wire::ipc::ConfigureSim;
use std::path::Path;

struct Discard;

impl ReturnSink for Discard {
    fn write(&mut self, _slot: u8, _ops: &[ReturnOp]) {}
}

fn data_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sbst-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn configuration(dir: &Path, definition_json: &str) -> ConfigureSim {
    ConfigureSim {
        data_dir: dir.display().to_string(),
        machine_id: MACHINE.into(),
        generation: 1,
        definition_json: definition_json.into(),
    }
}

/// A live session: the journal is written as the control loop writes it, with pacing, and the state file is
/// taken after `save_after` pipeline items.
fn live_session(dir: &Path, save_after: usize) -> String {
    let definition = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    let json = setup_json(definition.clone());
    let logger = RecordingLogger::default();
    let mut sim = new_simulation();
    let (mut recorder, _) =
        Recorder::configure(&mut sim, &logger, &configuration(dir, &json), None, None).unwrap();
    recorder.record(&JournalItem::Attach { board_id: "board0".into(), generation: 1 });
    sim.attach("board0", 1);
    let mut wall = 0;
    let mut feed = |sim: &mut Simulation, recorder: &mut Recorder, item: PipelineItem| {
        let mut next = Some(item);
        wall += 2_000;
        crate::run::pump(
            sim,
            &mut || {
                let item = next.take();
                recorder.record_next(item.as_ref());
                item
            },
            &mut Discard,
            wall,
        );
        for update in sim.timeline().take_hold_updates() {
            recorder.record(&JournalItem::Hold(update));
        }
    };
    let probing = probing_journal();
    let mut fed = 0;
    for item in &probing[2..] {
        match item {
            JournalItem::Events(events) => feed(&mut sim, &mut recorder, PipelineItem::Events(events.clone())),
            JournalItem::Command(ControlCommand::CreateWorkpiece(request)) => {
                let command = ControlCommand::CreateWorkpiece(request.clone());
                recorder.record(&JournalItem::Command(command.clone()));
                sim.command(&command, 0).unwrap();
            }
            _ => continue,
        }
        fed += 1;
        if fed == save_after {
            recorder.save_state(&sim, &logger);
        }
        if matches!(item, JournalItem::Events(events) if events.iter().any(|e| e.generation == 2)) {
            break;
        }
    }
    json
}

fn recover(dir: &Path, json: &str) -> (Recovered, Vec<u8>, String) {
    let logger = RecordingLogger::default();
    let mut sim = new_simulation();
    let (_, recovered) =
        Recorder::configure(&mut sim, &logger, &configuration(dir, json), None, None).unwrap();
    let decisions = logger
        .events()
        .into_iter()
        .filter_map(|(_, event)| match event {
            LogEvent::Decision { chosen, because, .. } => Some(format!("{chosen}: {because}")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    (recovered, sim.save_state().expect("writable"), decisions)
}

#[test]
fn recovery_uses_an_intact_state_file_and_ignores_any_other() {
    type Spoil = (&'static str, fn(&Path), &'static str);
    let spoil: [Spoil; 5] = [
        ("intact", |_| {}, "from the state file"),
        (
            "corrupt",
            |journal| {
                let path = state_path(journal);
                let mut bytes = std::fs::read(&path).unwrap();
                let middle = bytes.len() / 2;
                bytes[middle] ^= 1;
                std::fs::write(path, bytes).unwrap();
            },
            "checksum does not match",
        ),
        (
            "previous",
            |journal| {
                std::fs::copy(state_path(journal), previous_path(journal)).unwrap();
                std::fs::write(state_path(journal), b"torn").unwrap();
            },
            "from the state file",
        ),
        (
            "truncated",
            |journal| {
                let (_, ends, _) = read_items_with_ends(journal);
                let file = std::fs::OpenOptions::new().write(true).open(journal).unwrap();
                file.set_len(ends[2]).unwrap();
            },
            "does not end at an intact journal item",
        ),
        (
            "foreign",
            |journal| {
                let (_, ends, _) = read_items_with_ends(journal);
                session_state::write(journal, 1, ends[3], vec![1, 2, 3]).unwrap();
                std::fs::remove_file(previous_path(journal)).unwrap();
            },
            "another machine setup",
        ),
    ];
    for (name, damage, expected) in spoil {
        let dir = data_dir(name);
        let json = live_session(&dir, 6);
        let journal = journal_path(&dir, MACHINE);
        let _ = std::fs::remove_file(previous_path(&journal));
        damage(&journal);
        let copy = std::fs::read(&journal).unwrap();
        let (recovered, state, decisions) = recover(&dir, &json);
        assert!(decisions.contains(expected), "{name}: {decisions}");
        let restored = name == "intact" || name == "previous";
        assert_eq!(restored, !decisions.contains(", 0 of them"), "{name}: {decisions}");
        let _ = std::fs::remove_file(state_path(&journal));
        let _ = std::fs::remove_file(previous_path(&journal));
        std::fs::write(&journal, copy).unwrap();
        let (whole, whole_state, _) = recover(&dir, &json);
        assert_eq!(recovered, whole, "{name}");
        // Pacing runs only live, so only a state-file recovery can remember that the grants were throttled.
        let differing = crate::run::state_differences(&state, &whole_state);
        assert!(
            differing.iter().all(|field| restored && *field == "warnings"),
            "{name}: state differs from a whole replay: {differing:?}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn state_of_a_default_stock_is_measured() {
    let definition = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    let request = serde_json::json!({
        "id": "stock", "name": "Stock",
        "shape": { "kind": "box", "size_mm": [100.0, 100.0, 20.0] },
        "origin_in_machine_mm": [0.0, 0.0, 0.0], "material": "aluminium_6061", "pitch_mm": 0.1,
    });
    let mut items = vec![configure(definition), command(ControlCommand::CreateWorkpiece(request.to_string()))];
    items.extend(hybrid_journal().into_iter().skip(1).take(1));
    let sim = replay_items(&items);
    let started = Instant::now();
    let state = sim.save_state().expect("writable");
    println!("default stock state: {} bytes encoded in {:?}", state.len(), started.elapsed());
}
