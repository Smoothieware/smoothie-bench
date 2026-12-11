//! Renaming and moving a workpiece (spec 06 6.14).
use bench_simulator::run::Simulation;
use bench_types::snapshot::ControlCommand;
use bench_types::NullLogger;
use std::sync::Arc;
use std::time::Instant;

fn update(id: &str, patch: &str) -> ControlCommand {
    ControlCommand::UpdateWorkpiece { id: id.into(), patch: patch.into() }
}

#[test]
fn a_workpiece_is_renamed_moved_and_turned_before_motion() {
    let mut sim = Simulation::new("m", 1, Arc::new(NullLogger));
    let stock = r#"{"id":"stock","shape":{"kind":"box","size_mm":[20,10,5]},"pitch_mm":0.5}"#;
    sim.command(&ControlCommand::CreateWorkpiece(stock.into()), 0).expect("stock");
    let before = sim.host_mut().summary(Instant::now()).expect("summary");

    sim.command(&update("stock", r#"{"name":"blank","origin_in_machine_mm":[1,2,3]}"#), 0).expect("move");
    let moved = sim.host_mut().summary(Instant::now()).expect("summary");
    assert_eq!((moved.name.as_str(), moved.origin_in_machine_mm), ("blank", [1.0, 2.0, 3.0]));
    assert_eq!(moved.epoch, before.epoch);

    sim.command(&update("stock", r#"{"orientation_deg":[0,0,90]}"#), 0).expect("turn");
    let turned = sim.host_mut().summary(Instant::now()).expect("summary");
    assert!(turned.epoch > moved.epoch);
    assert_eq!((turned.name.as_str(), turned.origin_in_machine_mm), ("blank", [1.0, 2.0, 3.0]));
    let size = |axis: usize| turned.bounds_max_mm[axis] - turned.bounds_min_mm[axis];
    assert!(size(1) > size(0), "{turned:?}");

    let unknown = sim.command(&update("other", "{}"), 0).expect_err("unknown id");
    assert_eq!(unknown.code, "workpiece.not_found");
    let bad = sim.command(&update("stock", r#"{"colour":1}"#), 0).expect_err("unknown field");
    assert_eq!(bad.code, "command.invalid_argument");
}

#[test]
fn a_loose_body_is_removed_on_request() {
    let mut sim = Simulation::new("m", 1, Arc::new(NullLogger));
    let stock = r#"{"id":"stock","shape":{"kind":"box","size_mm":[20,10,5]},"pitch_mm":0.5}"#;
    sim.command(&ControlCommand::CreateWorkpiece(stock.into()), 0).expect("stock");
    let remove = |seed_mm| ControlCommand::RemoveBody { id: "stock".into(), seed_mm };
    let outside = sim.command(&remove([100.0, 0.0, 0.0]), 0).expect_err("no material there");
    assert_eq!(outside.code, "command.invalid_argument");
    let before = sim.host_mut().workpiece().expect("workpiece").checksum();
    sim.command(&remove([5.0, 5.0, 2.0]), 0).expect("remove");
    assert_ne!(sim.host_mut().workpiece().expect("workpiece").checksum(), before);
    let again = sim.command(&remove([5.0, 5.0, 2.0]), 0).expect_err("already gone");
    assert_eq!(again.code, "command.invalid_argument");
}
