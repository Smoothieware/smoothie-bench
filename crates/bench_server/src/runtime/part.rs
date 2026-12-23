//! Part of `runtime`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use bench_types::firmware::BoardEmulation;
use super::*;

impl FleetRuntime {
    /// A runtime without executables: starts answer `firmware_missing` until [`Self::configure`].
    #[must_use]
    pub fn new(data_dir: PathBuf, logger: Arc<dyn BenchLogger>) -> Self {
        let library = Arc::new(crate::definition_library::DefinitionLibrary::new(data_dir.clone()));
        Self::with_library(data_dir, logger, library, Arc::default())
    }

    pub(crate) fn with_library(
        data_dir: PathBuf,
        logger: Arc<dyn BenchLogger>,
        library: Arc<crate::definition_library::DefinitionLibrary>,
        settings: Arc<crate::settings::Settings>,
    ) -> Self {
        Self {
            data_dir,
            logger,
            library,
            settings,
            options: Mutex::new(None),
            inner: Mutex::new(Inner::default()),
        }
    }

    /// Sets the executables.
    pub fn configure(&self, options: RuntimeOptions) {
        *self.options.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(options);
    }

    pub(super) fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The run-time facts of `board`.
    #[must_use]
    pub fn status(&self, board: &BoardId) -> BoardRun {
        let inner = self.inner();
        let past = inner.past.get(&board.index());
        let earlier = past.map_or(0, |p| p.restarts);
        match inner.running.get(&board.index()) {
            Some(running) => {
                let health = running.live.health();
                BoardRun {
                    state: Some(state_of(&inner, running)),
                    pid: u32::try_from(health.pid).ok().filter(|pid| *pid != 0),
                    started_at: Some(running.started_at.clone()),
                    restarts: earlier + health.restarts,
                    last_exit: health.last_exit.or_else(|| past.and_then(|p| p.last_exit.clone())),
                    log: health.log,
                    emulation: Some(running.emulation),
                }
            }
            None => BoardRun {
                restarts: earlier,
                last_exit: past.and_then(|p| p.last_exit.clone()),
                log: past.map(|p| p.log.clone()).unwrap_or_default(),
                ..BoardRun::default()
            },
        }
    }

    /// What the firmware of a running board declared; `None` while it is stopped or still starting.
    #[must_use]
    pub fn declarations(&self, board: &BoardId) -> Option<BoardDeclarationsView> {
        let inner = self.inner();
        let running = inner.running.get(&board.index())?;
        let session = inner.sessions.get(&running.machine_id)?;
        let snapshot = session.handle.snapshots.borrow().clone()?;
        let generation = running.live.health().generation;
        snapshot
            .session
            .boards
            .iter()
            .find(|b| {
                b.board_id == running.live.board_id
                    && b.generation == Some(generation)
                    && b.phase == BoardPhase::Running
            })
            .map(|b| b.declared.clone())
    }

    pub(super) fn require(
        inner: &Inner,
        board: &BoardId,
        allowed: &'static [BoardState],
    ) -> Result<(), StartError> {
        let current = inner.running.get(&board.index()).map_or(BoardState::Stopped, |r| state_of(inner, r));
        if allowed.contains(&current) {
            Ok(())
        } else {
            Err(StartError::State { current, allowed })
        }
    }

    /// The file hashes the running firmware of `board` started with (`None`: not running).
    #[must_use]
    pub fn booted_hashes(&self, board: &BoardId) -> Option<BootedHashes> {
        let inner = self.inner();
        let running = inner.running.get(&board.index())?;
        running.booted.lock().ok().map(|hashes| *hashes)
    }

    /// The configured executables.
    #[must_use]
    pub fn options(&self) -> Option<RuntimeOptions> {
        self.options.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Starts `board`.
    ///
    /// # Errors
    /// [`StartError`].
    pub fn start(&self, context: &StartContext<'_>, board: &BoardDefinition) -> Result<(), StartError> {
        let mut inner = self.inner();
        Self::require(&inner, &board.board_id, STARTABLE)?;
        self.start_locked(&mut inner, context, board)
    }

    pub(super) fn start_locked(
        &self,
        inner: &mut Inner,
        context: &StartContext<'_>,
        board: &BoardDefinition,
    ) -> Result<(), StartError> {
        let index = board.board_id.index();
        let machine_id = board.machine_id.as_str().to_owned();
        // A failed board keeps its slot until it is started again.
        Self::halt(inner, index);
        if let Some((other, _)) = inner.running.iter().find(|(_, r)| r.machine_id == machine_id) {
            return Err(StartError::MultiBoard(BoardId::from_index(*other).as_str().into()));
        }
        let options = self.options.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let emulation = self.settings.emulation();
        let controller = context
            .library
            .read(&machine_id)
            .map_err(|e| StartError::Failed(format!("machine {machine_id}: {e}")))?
            .definition
            .controller;
        let makera_model = controller.makera_model();
        if makera_model.is_some() && emulation == BoardEmulation::Fast {
            self.logger.log(LogEvent::ProcessWarning {
                code: bench_types::warning::MAKERA_FAST_UNSUPPORTED.into(),
                subject: Some(machine_id.clone()),
                message: "Fast mode lacks Makera commands. Running the Makera firmware in exact mode.".into(),
            });
        }
        let emulation = if makera_model.is_some() { BoardEmulation::Exact } else { emulation };
        let is_fast = emulation == BoardEmulation::Fast;
        let executable = |o: &RuntimeOptions| match makera_model {
            Some(model) => {
                let family = if model > 2 { "z1" } else { "carvera" };
                o.firmware.with_file_name(format!("smoothie-bench-makera-{family}"))
            }
            None if is_fast => o.fastboard.clone(),
            None => o.firmware.clone(),
        };
        let options = options.ok_or_else(|| StartError::FirmwareMissing("(not configured)".into()))?;
        let binary = executable(&options);
        if !binary.is_file() {
            return Err(StartError::FirmwareMissing(binary.display().to_string()));
        }
        if !is_fast
            && makera_model.is_none()
            && firmware_status(&options.firmware, options.is_unpinned_allowed).state == FirmwareState::Mismatch
        {
            return Err(StartError::FirmwareUnpinned(options.firmware.display().to_string()));
        }
        let others = context.boards.list().map_err(|e| StartError::Failed(e.to_string()))?;
        // Boards that are stopped do not hold their ports, so only the bind test and the API port count here.
        let ports = PortContext { api_port: context.api_port, ..PortContext::default() };
        let issue = validate_ports(&board.ports, &ports)
            .into_iter()
            .find(|i| matches!(i.code, PortIssueCode::PortInUse | PortIssueCode::PortConflictApi));
        if let Some(issue) = issue {
            let port = board
                .ports
                .redirects
                .iter()
                .find(|r| Some(&r.name) == issue.redirect.as_ref())
                .map_or(0, |r| r.host_port);
            let process_name = issue
                .owner_pid
                .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
                .map(|name| name.trim().to_owned());
            let board_id = others
                .iter()
                .find(|o| {
                    inner.running.contains_key(&o.board_id.index())
                        && o.ports.redirects.iter().any(|r| r.host_port == port)
                })
                .map(|o| o.board_id.as_str().to_owned());
            return Err(StartError::PortInUse {
                port,
                pid: issue.owner_pid,
                process_name,
                board_id,
                message: issue.message,
            });
        }
        let root = fleet_root(&self.data_dir);
        // An image-backed card fills its working folder first: the checks read what the firmware will see.
        let images = match &board.sd {
            SdBacking::Folder => None,
            SdBacking::Image { size_mib } => Some(
                sd_images::prepare_running(&root, u16::from(index), *size_mib)
                    .map_err(|e| StartError::Failed(e.to_string()))?,
            ),
        };
        let card = root.join(board.board_id.as_str()).join("sd").join("config.ini");
        let config = std::fs::read(&card).map_err(|_| StartError::ConfigMissing)?;
        if let Some(refused) = check_module_policy(&ConfigDocument::parse(&config)).first().filter(|_| makera_model.is_none()) {
            return Err(StartError::ConfigRejected { module: refused.module.clone(), line: refused.line });
        }
        let machine = context
            .library
            .read(&machine_id)
            .map_err(|e| StartError::Failed(format!("machine {machine_id}: {e}")))?
            .definition;
        prepare_card(&root, &machine, board).map_err(StartError::Failed)?;
        let boards = others.into_iter().filter(|other| other.machine_id == board.machine_id).collect();
        self.ensure_live_locked(inner, context.registry, &machine_id, boards, &options)
            .map_err(StartError::Failed)?;
        let Some(session) = inner.sessions.get(&machine_id) else {
            return Err(StartError::Failed("the session is gone".into()));
        };
        let changes = session.bridge.boards.clone();
        let board_id = board.board_id.as_str().to_owned();
        let generation = inner.past.get(&index).map_or(FIRST_GENERATION, |p| p.generation + 1);
        // A restarted firmware gets a new record channel under the same descriptor; the simulator receives it
        // with the new generation.
        let channel = Arc::new(Mutex::new(None::<BoardLink>));
        let (link, restart_changes) = (Arc::clone(&channel), changes.clone());
        let folder = BoardFolder::in_fleet(&root, &board.board_id);
        let booted = Arc::new(Mutex::new(hashes_on_card(&folder)));
        let errors = if makera_model.is_some() { Vec::new() } else { boot_errors(&machine, &board.board_id, &folder) };
        let rebooted = Arc::clone(&booted);
        let restart_board_id = board.board_id.clone();
        let on_restart = Box::new(move |generation, context| {
            if let Ok(mut slot) = rebooted.lock() {
                *slot = hashes_on_card(&folder);
            }
            let link = link.lock().ok().and_then(|l| l.clone());
            if let Some(link) = link {
                let boot_errors = if makera_model.is_some() { Vec::new() } else { boot_errors(&machine, &restart_board_id, &folder) };
                restart_changes.apply(BoardChange::Attach(BoardLink {
                    generation,
                    boot_errors,
                    recording_context: Some(Arc::new(context)),
                    ..link
                }));
            }
        });
        let context = recording_context(&root, &board_id);
        let (live, fd) =
            LiveBoard::start(&root, &binary, emulation, makera_model, board, generation, images, on_restart, &self.logger)
                .map_err(StartError::Failed)?;
        let link = BoardLink {
            board_id: board_id.clone(),
            generation,
            fd,
            boot_errors: errors,
            recording_context: Some(Arc::new(context)),
        };
        if let Ok(mut slot) = channel.lock() {
            *slot = Some(link.clone());
        }
        if !changes.apply(BoardChange::Attach(link)) {
            return Err(StartError::Failed("the session did not take the board".into()));
        }
        self.logger.log(LogEvent::RecordChannelHandedOff {
            board_id,
            machine_id: machine_id.clone(),
            generation,
        });
        inner.running.insert(
            index,
            Running {
                is_restart: false,
                booted,
                live,
                machine_id,
                started_at: time_text(SystemTime::now()),
                emulation,
                supports_fast: makera_model.is_none(),
            },
        );
        Ok(())
    }

    pub(crate) fn create_live(
        &self,
        registry: &SessionRegistry,
        machine_id: &str,
        boards: Vec<BoardDefinition>,
    ) -> Result<(SessionHandle, bool), String> {
        let mut inner = self.inner();
        if let Some(handle) = registry.get(&live::session_id(machine_id)) {
            return Ok((handle, false));
        }
        let options = self.options().ok_or("simulator executable is not configured")?;
        self.ensure_live_locked(&mut inner, registry, machine_id, boards, &options)
            .map(|handle| (handle, true))
    }

    pub(super) fn ensure_live_locked(
        &self,
        inner: &mut Inner,
        registry: &SessionRegistry,
        machine_id: &str,
        boards: Vec<BoardDefinition>,
        options: &RuntimeOptions,
    ) -> Result<SessionHandle, String> {
        if let Some(session) = inner.sessions.get(machine_id) {
            return Ok(session.handle.clone());
        }
        if registry.get(&live::session_id(machine_id)).is_some() {
            return Err(format!("a simulator outside the fleet already uses machine {machine_id}"));
        }
        let mut args = options.simulator_args.clone();
        if self.settings.strict_compatibility() {
            args.push("--strict-compatibility=true".into());
        }
        args.push(format!("--on-board-restart={}", self.settings.on_board_restart()));
        args.push(format!("--resolution-defaults={}", self.settings.resolution_command()));
        args.push(format!("--flow-defaults={}", self.settings.flow_command()));
        let session = live::start_with_journal(
            &self.data_dir,
            &self.library,
            machine_id,
            &options.simulator,
            &Source::None,
            boards,
            &args,
            Arc::clone(&self.logger),
            true,
        )?;
        let handle = session.handle.clone();
        if self.settings.recorder_auto_start() {
            let result =
                recordings::start_command(&RecordingStore::new(&self.data_dir), &self.library, &handle, None)
                    .map_err(|error| error.message)
                    .and_then(|command| {
                        session.bridge.request_sync(MainToSim::Command(command), COMMAND_TIMEOUT)
                    });
            if let Err(error) = result {
                self.logger.log(LogEvent::Decision {
                    topic: "recorder.auto_start".into(),
                    chosen: "continue the session without a confirmed recording".into(),
                    because: format!("{machine_id}: {error}"),
                });
            }
        }
        registry.insert(handle.clone());
        inner.sessions.insert(machine_id.to_owned(), session);
        Ok(handle)
    }

    pub(crate) fn remove_session(
        &self,
        registry: &SessionRegistry,
        handle: &SessionHandle,
        stop_boards: bool,
        discard: bool,
    ) -> Result<(), RemoveSessionError> {
        let mut inner = self.inner();
        if handle.is_replay {
            let Some(session) = inner.replays.remove(&handle.id) else {
                return Err(RemoveSessionError::Unmanaged);
            };
            registry.remove(&handle.id);
            session.stop();
            return discard_journal(&self.data_dir, &handle.id).map_err(RemoveSessionError::Journal);
        }
        let machine = &handle.machine_id;
        let Some(session) = inner.sessions.get(machine) else { return Err(RemoveSessionError::Unmanaged) };
        if session.handle.id != handle.id || !Arc::ptr_eq(&session.handle.process, &handle.process) {
            return Err(RemoveSessionError::Unmanaged);
        }
        let boards: Vec<u8> = inner
            .running
            .iter()
            .filter(|(_, board)| &board.machine_id == machine)
            .map(|(&id, _)| id)
            .collect();
        if !stop_boards && !boards.is_empty() {
            let ids = boards.into_iter().map(|id| BoardId::from_index(id).as_str().to_owned()).collect();
            return Err(RemoveSessionError::BoardsRunning(ids));
        }
        for board in boards {
            Self::halt(&mut inner, board);
        }
        if let Some(session) = inner.sessions.remove(machine) {
            registry.remove(&handle.id);
            session.stop();
        }
        if discard {
            discard_journal(&self.data_dir, machine).map_err(RemoveSessionError::Journal)?;
        }
        Ok(())
    }

    /// Running boards whose emulation differs from `boards.emulation`: they restart when the setting changes.
    #[must_use]
    pub fn boards_in_other_mode(&self) -> Vec<BoardId> {
        let wanted = self.settings.emulation();
        let inner = self.inner();
        inner
            .running
            .iter()
            .filter(|(_, r)| r.supports_fast && r.emulation != wanted)
            .map(|(i, _)| BoardId::from_index(*i))
            .collect()
    }

    /// Detaches and stops the board in slot `index`, keeping what is known about it.
    pub(super) fn halt(inner: &mut Inner, index: u8) {
        Self::halt_with_timeout(inner, index, Duration::from_secs(10), 2000);
    }

    pub(super) fn halt_with_timeout(
        inner: &mut Inner,
        index: u8,
        detach_timeout: Duration,
        deadline_ms: u32,
    ) {
        let Some(running) = inner.running.remove(&index) else { return };
        if let Some(session) = inner.sessions.get(&running.machine_id) {
            if !session
                .bridge
                .boards
                .apply_with_timeout(BoardChange::Detach(running.live.board_id.clone()), detach_timeout)
            {
                eprintln!("{} stopped with final input release unconfirmed", running.live.board_id);
            }
        }
        let health = running.live.health();
        let past = inner.past.entry(index).or_default();
        past.generation = health.generation;
        past.restarts += health.restarts;
        past.last_exit.clone_from(&health.last_exit);
        past.log = health.log;
        if running.live.stop(deadline_ms) && !health.is_failed {
            past.last_exit = Some("stopped".into());
        }
    }

    /// Stops `board`.
    ///
    /// # Errors
    /// [`StartError::State`] when it is not running.
    pub fn stop(&self, board: &BoardId) -> Result<(), StartError> {
        let mut inner = self.inner();
        Self::require(&inner, board, STOPPABLE)?;
        Self::halt(&mut inner, board.index());
        Ok(())
    }

    /// Stops and starts `board`, keeping ports and card.
    ///
    /// # Errors
    /// [`StartError`].
    pub fn restart(&self, context: &StartContext<'_>, board: &BoardDefinition) -> Result<(), StartError> {
        let mut inner = self.inner();
        Self::require(&inner, &board.board_id, STOPPABLE)?;
        Self::halt(&mut inner, board.board_id.index());
        self.start_locked(&mut inner, context, board)?;
        if let Some(running) = inner.running.get_mut(&board.board_id.index()) {
            running.is_restart = true;
        }
        inner.past.entry(board.board_id.index()).or_default().restarts += 1;
        Ok(())
    }

    /// Freezes firmware time, stops the boards, then flushes their simulators.
    pub fn shutdown(&self) {
        let deadlines = self.settings.shutdown_deadlines();
        let mut inner = self.inner();
        for session in inner.sessions.values().chain(inner.replays.values()) {
            if let Err(error) = session.bridge.request_sync(MainToSim::Quiesce, Duration::from_secs(2)) {
                self.logger.log(LogEvent::Decision {
                    topic: "session.shutdown".into(),
                    chosen: format!("stop {} with pause unconfirmed", session.handle.id),
                    because: error,
                });
            }
        }
        let boards: Vec<_> = inner.running.keys().copied().collect();
        for board in boards {
            Self::halt_with_timeout(&mut inner, board, Duration::from_secs(2), deadlines.board_ms);
        }
        for (_, session) in std::mem::take(&mut inner.sessions) {
            session.stop_with_deadline(deadlines.simulator_ms);
        }
        for (id, session) in std::mem::take(&mut inner.replays) {
            session.stop_with_deadline(deadlines.simulator_ms);
            let _ = discard_journal(&self.data_dir, &id);
        }
    }
}
