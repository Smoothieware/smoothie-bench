//! Part of `control`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;
use crate::run::RestartPolicy;

/// Serves `channel` until `Shutdown` or until main closes it; returns the process exit code.
#[must_use]
pub fn serve(channel: &ControlChannel) -> i32 {
    let build = std::env::var("BENCH_TEST_BUILD_ID").unwrap_or_else(|_| build_id());
    if channel.send(0, &hello(&build, "", 0, false), &[]).is_err() {
        return 2;
    }
    let logger = Arc::new(QueueLogger::default());
    let ingest_wakeup = IngestWakeup::new().ok().map(Arc::new);
    let output_ready = ingest_wakeup.clone().map(|wakeup| {
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wakeup.signal());
        notify
    });
    let config = PipelineConfig { logger: logger.clone(), output_ready, ..PipelineConfig::default() };
    let Ok((pipeline, rx)) = Pipeline::start(&config) else { return 2 };
    let (progress, capacity) = (pipeline.progress(), pipeline.output_queue().max(1));
    let mut received: u64 = 0;
    let mut recordings = RecordingHost::default();
    let mut sim = Simulation::new("", 0, logger.clone());
    let journal_id = arg("journal-id").filter(|id| {
        !id.is_empty()
            && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    });
    let speed = arg("replay-speed").and_then(|s| s.parse::<f64>().ok());
    let mut replay = if let Some(path) = arg("replay") {
        match ReplaySource::load(std::path::Path::new(&path)) {
            Ok(source) => Some(source.with_speed(speed)),
            Err(error) => {
                eprintln!("simulator: cannot replay {path}: {error}");
                return 2;
            }
        }
    } else {
        None
    };
    if replay.is_some() {
        sim.configure_replay_speed(speed);
    }
    sim.set_restart_policy(
        arg("on-board-restart").as_deref().map_or(RestartPolicy::Keep, RestartPolicy::parse),
    );
    if let Some(json) = arg("resolution-defaults") {
        if let Err(error) = sim.apply_resolution_defaults(&json) {
            eprintln!("simulator: resolution defaults refused: {error:?}");
        }
    }
    if let Some(json) = arg("flow-defaults") {
        if let Err(error) = sim.apply_flow_defaults(&json) {
            eprintln!("simulator: pace defaults refused: {error:?}");
        }
    }
    sim.set_strict_compatibility(arg("strict-compatibility").as_deref() == Some("true"));
    let recording_timeline = replay.as_ref().map(ReplaySource::timeline);
    let started = Instant::now();
    let wall_us = || u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    let mut last_report = Instant::now();
    let mut stream_epoch = 0u64;
    let mut playback_clock = PlaybackClock::default();
    let mut recorder = Recorder::default();
    let mut store: Option<StorePublisher> = None;
    let mut libraries_dir = String::new();
    let mut detached = std::collections::BTreeMap::<String, Result<(), CommandError>>::new();
    let mut inspection = super::inspection_worker::InspectionWorker::default();
    loop {
        inspection.advance(&sim, channel);
        let mut seek_reply = None;
        let queued = replay.is_none() && progress.items_sent() > received;
        let timeout = if queued { 0 } else { POLL_MS };
        let message = if let Some(wakeup) = &ingest_wakeup {
            wakeup.wait(channel.raw_fd(), timeout);
            channel.recv::<MainToSim>(0)
        } else {
            channel.recv::<MainToSim>(timeout)
        };
        match message {
            Received::Message { header, message, fds } => match message {
                MainToSim::Configure(configure) => {
                    libraries_dir.clone_from(&configure.data_dir);
                    sim.set_mesh_data_dir(std::path::Path::new(&configure.data_dir));
                    load_libraries(&mut sim, logger.as_ref(), &libraries_dir);
                    let (journal, recovered) = match Recorder::configure(
                        &mut sim,
                        logger.as_ref(),
                        &configure,
                        journal_id.as_deref(),
                        replay.as_ref(),
                    ) {
                        Ok(recovered) => recovered,
                        Err(error) => {
                            eprintln!("simulator: cannot recover replay position: {}", error.message);
                            return finish(rx, pipeline, 2);
                        }
                    };
                    recorder = journal;
                    if recovered.items == 0 {
                        create_stock(&mut sim, &mut recorder, logger.as_ref());
                    }
                    if let Some(source) = &mut replay {
                        source.resume(recovered.events, recovered.flushed, !sim.boards().is_empty());
                        source.retime(sim.replay_speed());
                        if recovered.flushed {
                            let hash = sim
                                .host_mut()
                                .workpiece()
                                .map_or_else(String::new, |wp| format!("{:016x}", wp.checksum()));
                            logger.log(LogEvent::ReplayFinished {
                                events: source.total() as u64,
                                warnings: sim.warnings_raised(),
                                truncated: false,
                                hash,
                            });
                        }
                    }
                    let message =
                        hello(&build, &configure.machine_id, configure.generation, recovered.items > 0);
                    let _ = channel.send(0, &message, &[]);
                    let store_id = (u64::from(std::process::id()) << 32) | u64::from(configure.generation);
                    store = match StorePublisher::create(store_id) {
                        Ok(created) => {
                            let _ = announce(channel, &created.full_announcement(), sim.host_mut().epoch());
                            Some(created)
                        }
                        Err(error) => {
                            logger.log(LogEvent::Fatal {
                                component: "tile_store".into(),
                                message: error.to_string(),
                            });
                            None
                        }
                    };
                }
                MainToSim::AttachBoard { board_id, board_generation, boot_errors } => {
                    let mut fds = fds.into_iter();
                    let Some(fd) = fds.next() else { continue };
                    let context = launch_context(&board_id, fds);
                    recorder.record(&JournalItem::Attach {
                        board_id: board_id.clone(),
                        generation: board_generation,
                    });
                    if let Some(slot) = sim.attach(&board_id, board_generation) {
                        detached.remove(&board_id);
                        sim.set_boot_errors(slot, &boot_errors);
                        pipeline.attach_with_context(slot, board_generation, fd, None, context);
                    } else {
                        eprintln!("simulator: refusing board id {board_id:?}");
                        // SAFETY: the descriptor was received for this message and is owned here.
                        unsafe { libc::close(fd) };
                    }
                }
                MainToSim::DetachBoard { board_id } => {
                    let board = sim.board_times().into_iter().find(|board| board.board_id == board_id);
                    let result = if let Some(board) = &board {
                        let outcome = release_board_inputs(
                            &pipeline,
                            board,
                            Instant::now() + INPUT_RELEASE_DRAIN,
                            |wait| {
                                received +=
                                    u64::from(consume_stop_events(&rx, &mut sim, &mut recorder, wait));
                            },
                        );
                        detached.insert(board_id.clone(), outcome.clone());
                        outcome
                    } else {
                        detached.get(&board_id).cloned().unwrap_or_else(|| {
                            Err(CommandError::new(
                                "input_release.no_board",
                                "the simulator had no attached board to acknowledge",
                            ))
                        })
                    };
                    recorder.record(&JournalItem::Detach { board_id: board_id.clone() });
                    if let Some(slot) = sim.detach(&board_id) {
                        pipeline.detach(slot);
                    }
                    let metrics = sim.metric_sample(&pipeline.stream_totals(), wall_us() / 1_000);
                    let _ = channel.send(0, &SimToMain::Metrics(metrics), &[]);
                    let reply =
                        SimToMain::CommandReply(CommandReply { command: "detach_board".into(), result });
                    let _ = channel.send(header.request_id, &reply, &[]);
                }
                MainToSim::Command(command) => {
                    if matches!(&command, ControlCommand::ApplyDefinition { .. }) {
                        use bench_types::snapshot::{CommandError, SessionState};
                        let result = if replay.is_none()
                            && matches!(
                                sim.session_state(),
                                SessionState::WaitingForBoard | SessionState::Held
                            ) {
                            sim.command(&command, wall_us())
                        } else {
                            Err(CommandError::new(
                                "command.reload_state",
                                "reload requires a live session that is held or waiting for a board",
                            ))
                        };
                        let name = command.name().into();
                        if result.is_ok() {
                            recorder.record(&JournalItem::Command(command));
                        }
                        let reply = SimToMain::CommandReply(CommandReply { command: name, result });
                        let _ = channel.send(header.request_id, &reply, &[]);
                        continue;
                    }
                    // The user may have added or edited a material or tool since the session started.
                    if matches!(command, ControlCommand::CreateWorkpiece(_)) {
                        load_libraries(&mut sim, logger.as_ref(), &libraries_dir);
                    }
                    // Recordings end with the process, so they are not journaled.
                    let was_paused = sim.paused();
                    let replay_step = match &command {
                        ControlCommand::Seek { sim_time_us } => Some(match &mut replay {
                            Some(source) => source.seek(&mut sim, *sim_time_us).map(|position| {
                                *source = position;
                                stream_epoch = stream_epoch.wrapping_add(1);
                                playback_clock = PlaybackClock::default();
                                recorder.record(&JournalItem::Command(command.clone()));
                            }),
                            None => Err(bench_types::snapshot::CommandError::new(
                                "not_replay",
                                "seek requires a replay session",
                            )),
                        }),
                        ControlCommand::StepReplayEvents(_) | ControlCommand::StepReplayTime(_) => {
                            use bench_types::snapshot::CommandError;
                            Some(
                                replay
                                    .as_mut()
                                    .ok_or_else(|| {
                                        CommandError::new("not_replay", "step requires a replay session")
                                    })
                                    .and_then(|source| source.arm_step(&command, was_paused)),
                            )
                        }
                        _ => None,
                    };
                    let result = replay_step
                        .or_else(|| {
                            recordings.command(&command, &pipeline, &mut sim, replay.is_some(), wall_us())
                        })
                        .unwrap_or_else(|| {
                            if matches!(
                                command,
                                ControlCommand::ResetSessionAndStock
                                    | ControlCommand::SetInputOverride { .. }
                                    | ControlCommand::SetInputFirmwareIdle { .. }
                                    | ControlCommand::SetProbePacing(_)
                            ) {
                                let result = sim.command(&command, wall_us());
                                if result.is_ok() {
                                    recorder.record(&JournalItem::Command(command.clone()));
                                }
                                return result;
                            }
                            if !matches!(
                                command,
                                ControlCommand::ExportWorkpiece { .. } | ControlCommand::StepLiveTime(_)
                            ) {
                                recorder.record(&JournalItem::Command(command.clone()));
                            }
                            sim.command(&command, wall_us())
                        });
                    if let Some(source) = replay.as_mut().filter(|_| result.is_ok()) {
                        match command {
                            ControlCommand::SetPlaybackSpeed(_) | ControlCommand::SetPlaybackUnpaced => {
                                source.retime(sim.replay_speed());
                            }
                            ControlCommand::Resume if was_paused => {
                                source.cancel_step();
                                source.reanchor();
                            }
                            _ => {}
                        }
                    }
                    sim.set_recording(recordings.status());
                    let reply =
                        SimToMain::CommandReply(CommandReply { command: command.name().into(), result });
                    if matches!(command, ControlCommand::Seek { .. }) {
                        seek_reply = Some((header.request_id, reply));
                    } else {
                        let _ = channel.send(header.request_id, &reply, &[]);
                    }
                }
                MainToSim::Query(bench_wire::ipc::SimQuery::Inspect(query))
                    if !matches!(query, bench_wire::ipc::InspectQuery::Trace { .. }) =>
                {
                    inspection.submit(&sim, channel, 0, header.request_id, query);
                }
                MainToSim::Query(bench_wire::ipc::SimQuery::InspectForClient { client, query })
                    if !matches!(query, bench_wire::ipc::InspectQuery::Trace { .. }) =>
                {
                    inspection.submit(&sim, channel, client, header.request_id, query);
                }
                MainToSim::CancelInspection { request_id } => inspection.cancel(request_id),
                MainToSim::Query(query) => {
                    crate::query::reply(
                        channel,
                        header.request_id,
                        sim.query(query, recording_timeline.as_ref()),
                    );
                }
                MainToSim::Quiesce => {
                    sim.quiesce();
                    if let Some(source) = &mut replay {
                        source.cancel_step();
                    }
                    let reply =
                        SimToMain::CommandReply(CommandReply { command: "quiesce".into(), result: Ok(()) });
                    let _ = channel.send(header.request_id, &reply, &[]);
                }
                MainToSim::Shutdown { deadline_ms } => {
                    let deadline =
                        Instant::now() + INPUT_RELEASE_DRAIN.min(Duration::from_millis(deadline_ms.into()));
                    let (confirmed, finalized) = finalize_session(
                        &mut sim,
                        &mut recorder,
                        &mut recordings,
                        ShutdownContext {
                            pipeline: &pipeline,
                            rx: &rx,
                            is_replay: replay.is_some(),
                            deadline,
                            started,
                        },
                    );
                    let code = finish(rx, pipeline, u8::from(!finalized).into());
                    let reason = if !finalized {
                        "shutdown_persistence_failed"
                    } else if confirmed {
                        "shutdown"
                    } else {
                        "shutdown_input_release_unconfirmed"
                    };
                    let _ = channel.send(0, &SimToMain::Exiting { reason: reason.into() }, &[]);
                    return code;
                }
            },
            Received::Timeout => {}
            Received::Closed => {
                let (_, finalized) = finalize_session(
                    &mut sim,
                    &mut recorder,
                    &mut recordings,
                    ShutdownContext {
                        pipeline: &pipeline,
                        rx: &rx,
                        is_replay: replay.is_some(),
                        deadline: Instant::now() + LOST_MAIN_DRAIN,
                        started,
                    },
                );
                return finish(rx, pipeline, u8::from(!finalized).into());
            }
            Received::Invalid(error) => {
                eprintln!("simulator: protocol error: {error}");
                return finish(rx, pipeline, 3);
            }
        }
        let replaying = replay.as_mut().is_some_and(|r| {
            let was = r.attached();
            if r.attach(&mut sim) && !was {
                recorder.record(&JournalItem::Attach { board_id: r.board_id(), generation: r.generation() });
            }
            r.attached() && r.remaining() > 0
        });
        sim.set_ingest_records(progress.received_records());
        let record = &mut recorder;
        match replay.as_mut().filter(|_| replaying) {
            Some(source) => {
                let stepping = source.is_stepping();
                let consume = !sim.paused() || stepping;
                pump_items(
                    &mut sim,
                    &mut || {
                        let item = if stepping { source.step_item() } else { source.next_item() };
                        record.record_next(item.as_ref());
                        item
                    },
                    &mut PipelineSink(&pipeline),
                    wall_us(),
                    consume,
                )
            }
            None => pump_items(
                &mut sim,
                &mut || {
                    let item = rx.try_recv().ok();
                    received += u64::from(item.is_some());
                    record.record_next(item.as_ref());
                    item
                },
                &mut PipelineSink(&pipeline),
                wall_us(),
                replay.is_none(),
            ),
        };
        for update in sim.timeline().take_hold_updates() {
            recorder.record(&JournalItem::Hold(update));
            pipeline.record_hold(update);
        }
        if replay.is_none() {
            recorder.save_state_if_due(&sim, logger.as_ref());
        }
        if replaying {
            sim.set_ingest_load(0.0, 0);
        } else {
            let backlog = progress.items_sent().saturating_sub(received);
            sim.set_ingest_load(backlog as f64 / capacity as f64, progress.last_event_us());
        }
        if let Some(source) = replay.as_mut() {
            if source.take_finished() {
                finish_replay(&mut sim, &mut recorder, source.total(), logger.as_ref());
            }
        }
        if let Some(store) = &mut store {
            publish(channel, store, &mut sim, logger.as_ref());
        }
        sim.set_recording(recordings.status());
        let now = Instant::now();
        if sim.snapshot_due(now) {
            let mut snapshot = sim.snapshot(now);
            if let Some(source) = &replay {
                snapshot.session.can_step = source.can_step(sim.paused());
                snapshot.session.can_seek = source.attached();
                snapshot.session.max_sim_time_us = source.end_time_us().max(snapshot.sim_time_us);
            }
            let board_generation = snapshot.session.boards.first().and_then(|board| board.generation);
            snapshot.session.wall_to_sim_ratio =
                playback_clock.observe(now, snapshot.sim_time_us, (snapshot.generation, board_generation));
            let snapshot = SimToMain::Snapshot(Box::new(snapshot));
            if seek_reply.is_some() {
                // The API reads the rebuilt position after the command acknowledgment.
                let _ = channel.send(0, &snapshot, &[]);
            } else {
                // Latest wins: a full socket drops this one; the next replaces it.
                let _ = channel.try_send(0, &snapshot);
            }
        }
        if let Some((request_id, reply)) = seek_reply {
            let _ = channel.send(request_id, &reply, &[]);
        }
        if now.duration_since(last_report) >= BOARD_TIME_EVERY {
            last_report = now;
            // Never block the loop on main: a full control socket drops this report (grants must keep flowing).
            let mut boards = sim.board_times();
            let totals = pipeline.stream_totals();
            let sampled_at_us = wall_us();
            for board in &mut boards {
                board.sampled_at_us = sampled_at_us;
                board.stream_epoch = stream_epoch;
                let Some((_, slot)) = crate::boards::slot_of(&board.board_id) else { continue };
                if let Some(source) = &replay {
                    board.input = Some(source.stream_input(slot, board.board_generation));
                    continue;
                }
                let Some(input) =
                    totals.get(&slot).filter(|input| input.generation == board.board_generation)
                else {
                    continue;
                };
                board.input = Some(bench_wire::ipc::BoardStreamInput {
                    records: input.records,
                    events: input.events,
                    bytes: input.bytes,
                    last_record_sim_time_us: input.last_event_us,
                    last_full_state_sim_time_us: input.last_full_state_us,
                });
            }
            let _ = channel.try_send(0, &SimToMain::BoardTime(boards));
            let metrics = sim.metric_sample(&totals, sampled_at_us / 1_000);
            let _ = channel.try_send(0, &SimToMain::Metrics(metrics));
        }
        for event in logger.take() {
            if let Ok(json) = serde_json::to_string(&event) {
                let _ = channel.try_send(0, &SimToMain::Log(json));
            }
        }
    }
}

/// Gives the simulation the built-in libraries plus the user's of `data_dir`; an unreadable user file is
/// logged and the built-ins are used.
pub(crate) fn load_libraries(sim: &mut Simulation, logger: &dyn BenchLogger, data_dir: &str) {
    if data_dir.is_empty() {
        return;
    }
    let dir = std::path::Path::new(data_dir);
    let mut libraries = Libraries::default();
    let skipped = |topic: &str, because: String| {
        logger.log(LogEvent::Decision {
            topic: topic.into(),
            chosen: "use the built-ins only".into(),
            because,
        });
    };
    match ToolLibrary::with_user(dir) {
        Ok(tools) => libraries.tools = tools,
        Err(reason) => skipped("simulator.tools", reason),
    }
    match MaterialTable::with_user(dir) {
        Ok(materials) => libraries.materials = materials,
        Err(error) => skipped("simulator.materials", error.to_string()),
    }
    sim.host_mut().set_libraries(libraries);
}
