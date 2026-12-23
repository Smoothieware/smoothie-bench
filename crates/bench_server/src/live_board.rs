//! One real firmware board of a live machine session (plan 03 step 3.14, spec 13.3 and 13.5; the M2 subset of
//! spec 06 6.6): the board's folder `fleet/board0/` (definition `board.toml`, SD card generated from the machine
//! definition on first start), the firmware process with its port redirects, and a custody thread that keeps the
//! console drained and reports the process exit. The record channel goes to the simulator process; main never
//! reads it (spec 13.3: records never traverse main).
use bench_boards::harness::{BoardHealth, BoardSlot, FleetRunner};
use bench_boards::output::LogLine;
use bench_boards::sd_image::{SdImageEvent, SdImages};
use bench_config::smoothie::generate::{generate_config, generate_simulation_ini, makera_tool_slots};
use bench_config::smoothie::reader::{hex, sha256};
use bench_config::{BoardDefinition, MachineDefinition, PortMap, PortRedirect, SdBacking};
use bench_types::{BenchLogger, BoardId, LogEvent};
use bench_wire::sbrec::BoardContext;
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Generation of a board's first firmware process.
pub const FIRST_GENERATION: u32 = 1;

/// The folder of board 0 under `data_dir`: `fleet/` (the fleet root), `fleet/board0/sd/` and `board.toml`.
#[must_use]
pub fn fleet_root(data_dir: &Path) -> PathBuf {
    data_dir.join("fleet")
}

/// The board definition main writes for board 0 of `machine_id` (folder SD, loopback HTTP and WebSocket
/// redirects to guest port 80, autostart on).
#[must_use]
pub fn board_definition(machine_id: &str, port_base: u16) -> BoardDefinition {
    BoardDefinition {
        board_id: BoardId::from_index(0),
        machine_id: bench_types::MachineId::new(machine_id),
        name: "Board 0".into(),
        sd: SdBacking::Folder,
        ports: PortMap {
            bind: "127.0.0.1".into(),
            redirects: vec![
                PortRedirect { name: "http".into(), host_port: port_base, guest_port: 80 },
                PortRedirect { name: "ws".into(), host_port: port_base + 1, guest_port: 80 },
            ],
        },
        mac: None,
        autostart: true,
    }
}

fn owner_only(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// What [`prepare_card`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPrepared {
    /// Files written on this call (empty when the card already had a `config.ini`).
    pub written: Vec<String>,
}

/// Prepares board 0's folder: owner-only folders, `board.toml`, and on an empty card (no `config.ini`) the
/// generated `config.ini` plus `simulation.ini` when the machine has heaters (spec 13.5). An existing card is
/// never overwritten.
///
/// # Errors
/// A message naming the path or the generator's refusal.
pub fn prepare_card(
    root: &Path,
    definition: &MachineDefinition,
    board: &BoardDefinition,
) -> Result<CardPrepared, String> {
    let board_dir = root.join(board.board_id.as_str());
    let sd = board_dir.join("sd");
    for dir in [root, board_dir.as_path(), sd.as_path()] {
        owner_only(dir)?;
    }
    std::fs::create_dir_all(sd.join("www")).map_err(|e| format!("{}: {e}", sd.display()))?;
    let toml = board.to_toml()?;
    std::fs::write(board_dir.join("board.toml"), toml).map_err(|e| format!("board.toml: {e}"))?;
    let mut written = Vec::new();
    if !sd.join("config.ini").exists() {
        let config = generate_config(definition, &board.board_id)
            .map_err(|e| format!("config.ini generator: {e:?}"))?;
        std::fs::write(sd.join("config.ini"), config).map_err(|e| format!("config.ini: {e}"))?;
        written.push("config.ini".to_owned());
        if let Some(slots) = makera_tool_slots(definition) {
            std::fs::write(sd.join("custom_tool_slots.txt"), slots)
                .map_err(|e| format!("custom_tool_slots.txt: {e}"))?;
            written.push("custom_tool_slots.txt".to_owned());
        }
        if let Some(sim) = generate_simulation_ini(definition, &board.board_id) {
            std::fs::write(sd.join("simulation.ini"), sim).map_err(|e| format!("simulation.ini: {e}"))?;
            written.push("simulation.ini".to_owned());
        }
    }
    Ok(CardPrepared { written })
}

/// What the custody thread knows about the firmware process.
#[derive(Debug, Clone, Default)]
pub struct Health {
    /// Current process id.
    pub pid: i32,
    /// Generation of the current process.
    pub generation: u32,
    /// Automatic restarts of this start.
    pub restarts: u32,
    /// How the last exited process ended.
    pub last_exit: Option<String>,
    /// The crash limit was reached; no process runs.
    pub is_failed: bool,
    /// The newest console lines.
    pub log: Vec<LogLine>,
}

/// A running board: its custody thread owns the firmware process.
pub struct LiveBoard {
    /// Board id.
    pub board_id: String,
    /// Main's copy of the bench end of the record channel (the simulator received its own over `SCM_RIGHTS`).
    channel_fd: RawFd,
    health: Arc<Mutex<Health>>,
    stop: Arc<AtomicU32>,
    thread: Option<JoinHandle<bool>>,
}

/// Called with the new generation after the crash policy restarted the firmware.
pub type OnRestart = Box<dyn Fn(u32, BoardContext) + Send>;

pub(crate) fn recording_context(fleet: &Path, board_id: &str) -> BoardContext {
    let sd = fleet.join(board_id).join("sd");
    let read = |name| {
        bench_config::ini_io::read_ini(&sd.join(name))
            .ok()
            .map_or_else(|| (String::new(), String::new()), |text| (hex(&sha256(text.as_bytes())), text))
    };
    let (config_ini_sha256, config_ini) = read("config.ini");
    let (simulation_ini_sha256, simulation_ini) = read("simulation.ini");
    BoardContext {
        board_id: board_id.to_owned(),
        config_ini_sha256,
        config_ini,
        simulation_ini_sha256,
        simulation_ini,
    }
}

struct Custody {
    firmware: String,
    root: String,
    slot: BoardSlot,
    board_id: String,
    stop: Arc<AtomicU32>,
    health: Arc<Mutex<Health>>,
    on_restart: OnRestart,
    logger: Arc<dyn BenchLogger>,
    images: Option<SdImages>,
}

/// How often a changed working copy is written back into a running board's image.
const WRITE_BACK_EVERY: Duration = Duration::from_secs(2);

fn locked(health: &Mutex<Health>) -> std::sync::MutexGuard<'_, Health> {
    health.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl LiveBoard {
    /// Starts `board` from `root` (prepared by [`prepare_card`]); returns it with main's copy of the bench end of
    /// its record channel, for the simulator supervisor (it stays open until the board stops).
    ///
    /// # Errors
    /// The fleet runner's message (module policy, port in use, firmware not startable).
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        root: &Path,
        firmware: &Path,
        emulation: bench_types::firmware::BoardEmulation,
        makera_model: Option<u8>,
        board: &BoardDefinition,
        generation: u32,
        images: Option<SdImages>,
        on_restart: OnRestart,
        logger: &Arc<dyn BenchLogger>,
    ) -> Result<(Self, RawFd), String> {
        let board_id = board.board_id.as_str().to_owned();
        let stop = Arc::new(AtomicU32::new(0));
        let health = Arc::new(Mutex::new(Health { generation, ..Health::default() }));
        let custody = Custody {
            firmware: firmware.to_string_lossy().into_owned(),
            root: root.to_string_lossy().into_owned(),
            slot: BoardSlot {
                index: u16::from(board.board_id.index()),
                ports: board.ports.clone(),
                generation,
                emulation,
                makera_model,
            },
            board_id: board_id.clone(),
            stop: Arc::clone(&stop),
            health: Arc::clone(&health),
            on_restart,
            logger: Arc::clone(logger),
            images,
        };
        logger.log(LogEvent::BoardStarting {
            board_id: board_id.clone(),
            generation,
            ports: board
                .ports
                .redirects
                .iter()
                .map(|r| format!("{} {}:{}", r.name, board.ports.bind, r.host_port))
                .collect(),
        });
        // Transfer custody only while the starter is still waiting. A buffered reply can outlive
        // a startup timeout and leave the board running without a supervisor handle.
        let (tx, rx) = mpsc::sync_channel::<Result<OwnedFd, String>>(0);
        // The runner (and its user network) lives on this thread from start to stop: it is never moved.
        let thread = std::thread::Builder::new()
            .name(format!("{board_id}-custody"))
            .spawn(move || custody.run(&tx))
            .map_err(|e| e.to_string())?;
        let started = Instant::now();
        let fd = rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|e| format!("{board_id} did not start: {e}"))??
            .into_raw_fd();
        logger.log(LogEvent::BoardRunning {
            board_id: board_id.clone(),
            pid: u32::try_from(locked(&health).pid).unwrap_or(0),
            startup_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
        Ok((Self { board_id, channel_fd: fd, health, stop, thread: Some(thread) }, fd))
    }

    /// The firmware process as last observed.
    #[must_use]
    pub fn health(&self) -> Health {
        locked(&self.health).clone()
    }

    /// Stops the firmware (TERM, then KILL); true when it stopped without being forced.
    pub fn stop(mut self, deadline_ms: u32) -> bool {
        self.halt(deadline_ms)
    }

    fn halt(&mut self, deadline_ms: u32) -> bool {
        self.stop.store(deadline_ms, Ordering::SeqCst);
        let clean = self.thread.take().and_then(|t| t.join().ok()).unwrap_or(false);
        if self.channel_fd >= 0 {
            // SAFETY: main's own duplicate, closed once.
            #[allow(unsafe_code)]
            unsafe {
                libc::close(self.channel_fd);
            }
            self.channel_fd = -1;
        }
        clean
    }
}

impl Drop for LiveBoard {
    fn drop(&mut self) {
        let _ = self.halt(1000);
    }
}

impl Custody {
    /// Starts the runner, hands back the channel duplicate, then drains the console every 50 ms (a full terminal
    /// would block the firmware) and applies the crash policy. Returns the clean-stop flag.
    fn run(mut self, tx: &mpsc::SyncSender<Result<OwnedFd, String>>) -> bool {
        let slots = std::slice::from_ref(&self.slot);
        let window = Duration::from_mins(10);
        let mut fleet = match FleetRunner::start_boards(&self.firmware, &self.root, slots, 3, window) {
            Ok(fleet) => fleet,
            Err(error) => {
                let _ = tx.send(Err(error));
                return false;
            }
        };
        // SAFETY: plain dup of the bench end the runner keeps open; the copy goes to the simulator.
        #[allow(unsafe_code)]
        let fd = unsafe { libc::dup(fleet.channels[0].raw_fd()) };
        if fd < 0 {
            let _ = tx.send(Err(format!("dup: {}", std::io::Error::last_os_error())));
            return fleet.stop();
        }
        locked(&self.health).pid = fleet.pid(0);
        // SAFETY: fd is the fresh duplicate returned by dup above.
        #[allow(unsafe_code)]
        let channel = unsafe { OwnedFd::from_raw_fd(fd) };
        if tx.send(Ok(channel)).is_err() {
            return fleet.stop();
        }
        // Main's copy keeps its number for the whole board run; a restart points it at the new channel.
        let main_copy = fd;
        let mut seen = 0;
        let mut images = self.images.take();
        let mut synced = Instant::now();
        let deadline_ms = loop {
            let deadline_ms = self.stop.load(Ordering::SeqCst);
            if deadline_ms != 0 {
                break deadline_ms;
            }
            fleet.outputs[0].drain();
            let fresh = fleet.outputs[0].entries_after(seen);
            if let Some(last) = fresh.last() {
                seen = last.seq;
                let log = &mut locked(&self.health).log;
                log.extend(fresh);
                let excess = log.len().saturating_sub(bench_boards::output::RING_LINES);
                log.drain(..excess);
            }
            let failed = locked(&self.health).is_failed;
            if !failed {
                self.watch(&mut fleet, main_copy);
            }
            // A failed board writes its card back once and lets go: the stopped card may then be changed.
            if locked(&self.health).is_failed {
                if let Some(mut images) = images.take() {
                    self.report(images.sync_final());
                }
            }
            if let Some(images) = images.as_mut().filter(|_| synced.elapsed() >= WRITE_BACK_EVERY) {
                self.report(images.sync_changed());
                synced = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let exit = fleet.stop_with_deadline(deadline_ms);
        let card_ok = images.as_mut().is_none_or(|images| {
            let events = images.sync_final();
            let ok = events.iter().all(|event| event.error == 0);
            self.report(events);
            ok
        });
        let clean = self.record_clean_stop(&exit, card_ok);
        self.logger.log(LogEvent::BoardExited {
            board_id: self.board_id.clone(),
            status: if clean { "stopped".into() } else { "killed".into() },
            requested: true,
        });
        clean
    }

    fn record_clean_stop(&self, exit: &bench_boards::fleet::StopResult, card_ok: bool) -> bool {
        use bench_boards::child::ChildState;
        let [status] = exit.processes.as_slice() else { return false };
        let status = status.process;
        let ended_cleanly = match status.state {
            ChildState::Exited => status.exit_code == 0,
            ChildState::Signalled => status.signal == libc::SIGTERM,
            _ => false,
        };
        if exit.error != 0
            || exit.forced != [false]
            || exit.terminated != [true]
            || !ended_cleanly
            || !card_ok
        {
            return false;
        }
        let folder = Path::new(&self.root).join(&self.board_id).join("state");
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let generation = locked(&self.health).generation;
        let marker = format!(
            "unix_ms = {timestamp}\ngeneration = {generation}\nexit_code = {}\nsignal = {}\n",
            status.exit_code, status.signal
        );
        let result =
            bench_config::ini_io::write_ini_atomic(&folder.join("clean-stop"), &marker).and_then(|()| {
                std::fs::File::open(&folder)
                    .and_then(|file| file.sync_all())
                    .map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            eprintln!("{}: writing clean-stop: {error}", self.board_id);
            return false;
        }
        true
    }

    fn report(&self, events: Vec<SdImageEvent>) {
        for event in events {
            self.logger.log(LogEvent::Decision {
                topic: "board.sd_image".into(),
                chosen: format!("{} {} {}", event.board, event.action, event.message),
                because: format!("error {}, {} bytes", event.error, event.bytes),
            });
        }
    }

    fn watch(&self, fleet: &mut FleetRunner, main_copy: RawFd) {
        let mut context = None;
        let state = fleet
            .watch_before_restart(|_| {
                context = Some(recording_context(Path::new(&self.root), &self.board_id));
            })
            .into_iter()
            .next();
        if matches!(state, Some(BoardHealth::Running) | None) {
            return;
        }
        let record = fleet.logs[0].clone();
        self.logger.log(LogEvent::BoardExited {
            board_id: self.board_id.clone(),
            status: record.last_exit.clone(),
            requested: false,
        });
        {
            let mut health = locked(&self.health);
            health.last_exit = Some(record.last_exit);
            health.restarts = record.restarts;
            health.generation = record.generation;
            health.is_failed = matches!(state, Some(BoardHealth::Failed(_)));
            health.pid = if health.is_failed { 0 } else { fleet.pid(0) };
        }
        if let (Some(BoardHealth::Restarted), Some(context)) = (state, context) {
            // SAFETY: both descriptors are open; `main_copy` stays owned by the `LiveBoard`, which joins this
            // thread before closing it.
            #[allow(unsafe_code)]
            let replaced = unsafe { libc::dup2(fleet.channels[0].raw_fd(), main_copy) };
            if replaced < 0 {
                let error = std::io::Error::last_os_error();
                eprintln!("{}: replacing the record channel: {error}", self.board_id);
                return;
            }
            (self.on_restart)(record.generation, context);
        }
    }
}

#[cfg(test)]
mod tests;
