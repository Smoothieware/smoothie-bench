//! IPC envelope and message round trips.
use super::*;
use bench_types::snapshot::BoardDeclarationsView;

#[test]
fn round_trips_and_rejects_garbage() {
    let message =
        MainToSim::AttachBoard { board_id: "board0".into(), board_generation: 3, boot_errors: Vec::new() };
    let packet = encode(7, 0, &message).unwrap();
    assert_eq!(&packet[..4], b"SBIP");
    let (header, back): (Header, MainToSim) = decode(&packet).unwrap();
    assert_eq!((header.kind, header.seq, header.request_id), (2, 7, 0));
    assert_eq!(back, message);
    assert_eq!(decode::<MainToSim>(&packet[..10]).unwrap_err(), IpcError::BadEnvelope);
    let mut wrong = packet.clone();
    wrong[4] = 9;
    assert_eq!(decode::<MainToSim>(&wrong).unwrap_err(), IpcError::BadVersion(9));
    let mut kind = packet.clone();
    kind[6] = 77;
    assert_eq!(decode::<MainToSim>(&kind).unwrap_err(), IpcError::UnknownKind(77));
    assert!(matches!(decode::<MainToSim>(&packet[..=HEADER_SIZE]), Err(IpcError::BadBody(_))));
}

#[test]
fn every_message_round_trips() {
    let hello = SimToMain::Hello(SimHello {
        pid: 5,
        build_id: build_id(),
        machine_id: "m".into(),
        generation: 2,
        recovery: RecoverySummary { recovered: true },
    });
    let time = SimToMain::BoardTime(vec![BoardTimeEntry {
        board_id: "board0".into(),
        board_generation: 1,
        stream_epoch: 0,
        sim_time_us: 10,
        paced_limit_us: 20,
        records: 30,
        dropped: 0,
        input: Some(BoardStreamInput {
            records: 35,
            events: 33,
            bytes: 500,
            last_record_sim_time_us: Some(15),
            last_full_state_sim_time_us: Some(5),
        }),
        sampled_at_us: 1_000,
        last_applied_full_state_us: Some(5),
        declared_actuators: 3,
        declared_pins: 9,
    }]);
    let result =
        SimToMain::QueryReply(QueryReply { result: Ok(QueryData::Inline(r#"{"root":"frame"}"#.into())) });
    let metrics = SimToMain::Metrics(SimulatorMetrics {
        records: vec![(3, 500)],
        dropped: vec![(3, 2)],
        held_ms: vec![(FlowCause::UserPause, 1500)],
    });
    for message in [hello, time, result, metrics, SimToMain::Exiting { reason: "bye".into() }] {
        let (_, back): (Header, SimToMain) = decode(&encode(1, 0, &message).unwrap()).unwrap();
        assert_eq!(back, message);
    }
    for message in [
        MainToSim::Configure(ConfigureSim {
            machine_id: "m".into(),
            generation: 1,
            definition_json: "{}".into(),
            data_dir: "/x".into(),
        }),
        MainToSim::DetachBoard { board_id: "b".into() },
        MainToSim::Query(SimQuery::KinematicTree),
        MainToSim::Query(SimQuery::InspectForClient {
            client: 17,
            query: InspectQuery::Trace { after: Some(23), before: None, limit: 32 },
        }),
        MainToSim::CancelInspection { request_id: 23 },
        MainToSim::Quiesce,
        MainToSim::Shutdown { deadline_ms: 500 },
    ] {
        let (_, back): (Header, MainToSim) = decode(&encode(1, 9, &message).unwrap()).unwrap();
        assert_eq!(back, message);
    }
    for command in [
        ControlCommand::Pause,
        ControlCommand::ResetSession { keep_workpieces: true },
        ControlCommand::SetPlaybackSpeed(0.5),
        ControlCommand::StepTo { sim_time_us: 9 },
        ControlCommand::CreateWorkpiece("{}".into()),
        ControlCommand::ResetWorkpiece { id: "stock".into() },
        ControlCommand::ExportWorkpiece {
            id: "stock".into(),
            format: "stl".into(),
            path: "/x/a.stl".into(),
            level: Some(2),
        },
    ] {
        let message = MainToSim::Command(command);
        let (header, back): (Header, MainToSim) = decode(&encode(1, 4, &message).unwrap()).unwrap();
        assert_eq!((header.kind, back), (4, message));
    }
    let replies = [
        SimToMain::CommandReply(CommandReply { command: "pause".into(), result: Ok(()) }),
        SimToMain::CommandReply(CommandReply {
            command: "seek".into(),
            result: Err(CommandError::new("command.unsupported", "replay only")),
        }),
        SimToMain::Log("{\"type\":\"decision\"}".into()),
        SimToMain::Snapshot(Box::new(sample_snapshot())),
        SimToMain::TileStore(TileStoreAnnounce {
            store_id: 7,
            workpiece_epoch: 2,
            directory: true,
            slots: false,
            segments: vec![0, 1],
        }),
        SimToMain::JournalBatch(JournalBatch {
            workpiece_id: "stock".into(),
            epoch: 2,
            changes: vec![bench_types::workpiece::WorkpieceChangeEntry {
                version: 3,
                kind: "edit".into(),
                tiles: vec!["z/0/0/0/0".into()],
                source: "mill".into(),
                sim_time_us: 1_000,
            }],
        }),
    ];
    for message in replies {
        let (_, back): (Header, SimToMain) = decode(&encode(1, 0, &message).unwrap()).unwrap();
        assert_eq!(back, message);
    }
    let renderer = RendererToMain::Hello(RendererHello {
        pid: 1,
        build_id: build_id(),
        backend: "software".into(),
        adapter: "none".into(),
        software: true,
    });
    let (_, back): (Header, RendererToMain) = decode(&encode(1, 0, &renderer).unwrap()).unwrap();
    assert_eq!(back, renderer);
    let shutdown = MainToRenderer::Shutdown { deadline_ms: 1 };
    let (_, back): (Header, MainToRenderer) = decode(&encode(1, 0, &shutdown).unwrap()).unwrap();
    assert_eq!(back, shutdown);
}

fn sample_snapshot() -> Snapshot {
    use bench_types::snapshot::{
        ActuatorView, AxisView, BoardPhase, BoardSessionView, FullStateCheckView, InputView,
        MachineStateView, PeripheralView, SensorView, SessionState, SessionSummary, SnapshotCounters,
        ToolView,
    };
    use bench_types::warning::SessionWarning;
    use bench_types::WarningSeverity;
    Snapshot {
        recording: None,
        snapshot_id: 3,
        generation: 1,
        machine_id: "m".into(),
        sim_time_us: 1_000,
        wall_time_ms: 2,
        session: SessionSummary {
            machine_revision: None,
            state: SessionState::Running,
            is_paused: false,
            playback_speed: 1.0,
            is_unpaced: false,
            is_answer_required: false,
            can_step: false,
            can_seek: false,
            max_sim_time_us: 1_000,
            wall_to_sim_ratio: 0.5,
            hold_causes: vec!["user_pause".into()],
            boards: vec![BoardSessionView {
                board_id: "board0".into(),
                generation: Some(1),
                phase: BoardPhase::Running,
                sim_time_us: 1_000,
                granted_us: 101_000,
                records: 5,
                buffered: 0,
                dropped: 0,
                uncertain: false,
                declared: BoardDeclarationsView::default(),
            }],
        },
        machine: Some(MachineStateView {
            frame_impact_us: None,
            impact_joint: None,
            impact_positive: false,
            impact_servo: false,
            parts: bench_types::snapshot::PartsView::default(),
            sim_time_us: 1_000,
            epoch: 0,
            axes: vec![AxisView {
                axis_id: "X".into(),
                position: 150.0,
                firmware_position: 0.0,
                homed: false,
                min: 0.0,
                max: 300.0,
            }],
            actuators: vec![ActuatorView {
                board_id: "board0".into(),
                actuator: 0,
                steps: -4,
                position: -0.005,
                forward_total: 1,
                backward_total: 5,
            }],
            joint_values: vec![1.0],
            tool: ToolView {
                tip_mm: [1.0, 2.0, 3.0],
                tip_part_mm: [4.0, 5.0, 6.0],
                rest_tip_part_mm: [7.0, 8.0, 9.0],
                axis: [0.0, 0.0, 1.0],
                active_tool: None,
                selected_tool_number: Some(1),
                loaded_slot: Some(2),
                assemblies: Vec::new(),
            },
            pose_valid: true,
            endstops: vec![SensorView { id: "x_min".into(), triggered: false }],
            probes: vec![],
            inputs: vec![InputView {
                input_id: "x_min".into(),
                board_id: "board0".into(),
                pin: Some(3),
                active: false,
                level: true,
                firmware_read: None,
            }],
            peripherals: vec![PeripheralView {
                peripheral_id: "spindle".into(),
                kind: "spindle".into(),
                is_on: true,
                value: 12_000.0,
                detail: String::new(),
                spindle: None,
                heater: None,
            }],
            last_check: Some(FullStateCheckView {
                sim_time_us: 900,
                board_id: "board0".into(),
                max_axis_error: 0.0,
                positions_match: true,
                totals_match: true,
                outcome: "matched".into(),
            }),
        }),
        counters: SnapshotCounters { events: 5, ..SnapshotCounters::default() },
        warnings: vec![SessionWarning {
            warning_id: "w_1".into(),
            sim_time_us: 950,
            code: "ingest.dropped".into(),
            severity: WarningSeverity::Problem,
            subject: Some("board0".into()),
            message: "lost".into(),
            context: bench_types::warning::WarningContext {
                board_id: Some("board0".into()),
                position_mm: Some([1.0, 2.0, 3.0]),
                ..Default::default()
            },
            is_unsupported_notice: false,
        }],
        warning_history_cursor: 1,
        workpiece: Some(bench_types::workpiece::WorkpieceSummary {
            id: "stock".into(),
            name: "Stock".into(),
            full_pitch_mm: 0.1,
            mode: "full".into(),
            bounds_min_mm: [0.0; 3],
            bounds_max_mm: [20.0, 20.0, 10.0],
            origin_in_machine_mm: [100.0, -200.0, -40.0],
            cell_edge_mm: 25.6,
            tile_edge_nominal: 32,
            tile_count_allocated: 12,
            memory_bytes: 4096,
            materials_present: vec!["aluminium_6061".into()],
            epoch: 1,
            version: 9,
            volume_mm3: 3900.0,
            removed_mm3: 100.0,
            added_mm3: None,
            milling_removed_mm3: None,
            milling_tip_part_mm: None,
            checksum: "00000000deadbeef".into(),
            frame: "part".into(),
            notes: Vec::new(),
        }),
        flow: bench_types::resolution::FlowStatus {
            flow: bench_types::resolution::FlowState {
                state: bench_types::resolution::FlowStateKind::Held,
                primary: Some(bench_types::resolution::FlowCause::MemoryBudget),
                others: vec![bench_types::resolution::FlowCause::SimulationLag],
                window_us: 0,
            },
            suggestions: vec!["raise_memory_budget".into()],
            override_until_unix_ms: Some(5),
            ..bench_types::resolution::FlowStatus::default()
        },
        resolution: Some(bench_types::resolution::ResolutionStats {
            workpiece_id: "stock".into(),
            level_histogram: [("0".to_owned(), 3_u64), ("4".to_owned(), 9)].into_iter().collect(),
            pins: vec![bench_types::resolution::PinView {
                pin_id: "p1".into(),
                min: [0.0; 3],
                max: [1.0; 3],
                level: 0,
            }],
            ..bench_types::resolution::ResolutionStats::default()
        }),
        consumables: vec![],
        extruders: Vec::new(),
        driven_inputs: Vec::new(),
        input_history_epoch: 0,
        input_revision: 0,
        probe_result_cursor: 0,
        probe_evidence_revision: 0,
    }
}
