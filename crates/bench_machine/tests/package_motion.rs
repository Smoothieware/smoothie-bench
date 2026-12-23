//! Replay identical synthetic step events through both storage representations.
use bench_config::{package::Package, MACHINE_TEMPLATES};
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_machine::Machine;
use bench_types::{BoardId, NullLogger, SimTime};
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn split_preserves_machine_events_and_link_poses() {
    for template in MACHINE_TEMPLATES {
        let id = template.template_id;
        let model = template.definition().unwrap();
        let recovered = Package::split(&model).unwrap().resolve().unwrap();
        let build = |definition| Machine::new(Arc::new(definition), &[], Arc::new(NullLogger)).unwrap();
        let mut original = build(model);
        let mut split = build(recovered);
        assert_eq!(original.state(), split.state(), "{id}: initial state");
        let links = original.tree().links();
        assert_eq!(links.len(), original.state().link_poses.len());
        let frames: BTreeMap<_, _> = links
            .iter()
            .zip(&original.state().link_poses)
            .map(|(link, pose)| (link.link_id.as_str(), pose))
            .collect();
        println!("{}", serde_json::json!({"type":"pose","machine":id,"frames":frames}));
        let board = BoardId::from_index(0);
        let mut ordinal = 0;
        for actuator in original.state().actuators.clone() {
            for positive in [true, false] {
                for _ in 0..64 {
                    ordinal += 1;
                    let event = BenchEvent {
                        ordinal,
                        board: 0,
                        generation: 1,
                        time: SimTime(ordinal * 100),
                        kind: BenchEventKind::Step { actuator: actuator.actuator, positive },
                    };
                    assert_eq!(original.apply(&board, &event), split.apply(&board, &event), "{id}: {ordinal}");
                }
                original.refresh_pose();
                split.refresh_pose();
                assert_eq!(original.state(), split.state(), "{id}: {ordinal}");
            }
        }
        assert!(ordinal > 0);
    }
}
