//! The fast board engine: one actor on simulated time.
//!
//! The engine loop ([`run::run`]) applies bench controls, feeds console bytes to the line assemblers, lets the
//! command coroutine ([`dispatch`]) run until it waits, then advances simulated time up to the bench's grant
//! ([`clock`]), emitting whole-move records, pin and duty changes, temperatures and keyframes on the way.
use crate::cfg::Cfg;
use crate::console::line::{LineAssembler, QueryKind};
use crate::gcode::GcodeProcessor;
use crate::modules::Modules;
use crate::motion::Motion;
use crate::net::{ConsoleId, ConsoleOutput};
use crate::player::Player;
use crate::robot::Robot;
use crate::sd::SdCard;
use std::collections::{BTreeMap, VecDeque};

pub mod clock;
pub mod config_set;
pub mod console;
pub mod controls;
pub mod ctx;
pub mod dispatch;
pub mod file_editor;
pub mod io;
pub mod jog;
pub mod net_cmds;
pub mod run;
pub mod setup;
pub mod shell;
pub mod status;
pub mod subroutines;
pub mod test_cmd;
mod ymodem;

pub use ctx::{Ctx, Reply, Sink};
use io::Io;

/// Interval of State keyframes and forced pace reports, µs (`emit_full` every 2 s).
pub const KEYFRAME_US: u64 = 2_000_000;

/// Who sent a queued line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A network console.
    Console(ConsoleId),
    /// The SD player (output discarded).
    Player,
    /// A switch input command or another internal line (output discarded).
    Internal,
}

/// One connected console.
#[derive(Debug)]
pub struct ConsoleState {
    /// Frames back to the client.
    pub output: ConsoleOutput,
    /// Line assembly state.
    pub assembler: LineAssembler,
    pub(crate) editor: Option<crate::console::editor::Editor>,
    pub(crate) capture: Option<VecDeque<u8>>,
    /// `M28` upload in progress: firmware path and collected text.
    pub upload: Option<(String, std::fs::File)>,
    /// ^Y stop request (aborts `cat`, `$J -c`).
    pub stop_request: bool,
}

/// Warning codes the fast board reports for behaviour it does not emulate.
pub const UNSUPPORTED: &str = "fastboard.unsupported_command";

/// The whole board.
#[allow(clippy::struct_excessive_bools)] // firmware state flags, kept as the firmware names them
pub struct Board {
    /// Outputs and the record channel.
    pub io: Io,
    /// Planner and executor.
    pub motion: Motion,
    /// Robot modal state.
    pub robot: Robot,
    /// Hardware modules.
    pub modules: Modules,
    /// SD card.
    pub sd: SdCard,
    /// The shared G-code processor.
    pub gcode: GcodeProcessor,
    /// Board configuration.
    pub cfg: Cfg,
    /// `[general] grbl_mode`.
    pub grbl: bool,
    /// HALT / alarm state.
    pub halted: bool,
    /// Connected consoles.
    pub consoles: BTreeMap<ConsoleId, ConsoleState>,
    /// The command queue (all consoles and the player).
    pub inbox: VecDeque<(Source, String)>,
    /// Defined subroutines (`o NAME sub`), shared by every console.
    pub subroutines: BTreeMap<String, Vec<String>>,
    /// The subroutine each source is defining.
    pub subroutine_defs: Vec<(Source, String)>,
    /// Pending instant queries (`?`, `$I`, `$S`).
    pub queries: VecDeque<(ConsoleId, QueryKind, String)>,
    /// The command coroutine is waiting (engine may advance time).
    pub cmd_waiting: bool,
    /// Earliest simulated time a sleeping command must be woken at.
    pub wake_at: Option<u64>,
    /// SD player.
    pub player: Player,
    /// Next keyframe time.
    pub next_keyframe_us: u64,
    /// A `$J -c` continuous jog is running.
    pub continuous_jog: bool,
    /// `config-override` was loaded at boot.
    pub override_loaded: bool,
    /// Probe / homing ready acknowledgements not consumed yet (`pin`, token; pin 255 for homing).
    pub acks: Vec<(u8, u32)>,
    /// The bench asked for a new Hello.
    pub hello_pending: bool,
    /// Last override per pin.
    pub inputs: Vec<controls::InputCommand>,
    /// Override counter.
    pub input_counter: u64,
    /// Controls deferred to the next batch.
    pub deferred_controls: Vec<crate::channel::Control>,
    /// Unsupported-command warnings already printed to stdout.
    pub warned: std::collections::BTreeSet<String>,
    /// Scratch buffer of motion outputs (reused every step).
    pub outputs: Vec<crate::motion::MotionOutput>,
    /// `[general] config-override`: load `/sd/config-override` at boot.
    pub use_override: bool,
    /// Axis declarations collected at boot, sent with the first Hello.
    pub boot_declarations: String,
}

impl Board {
    /// Prints a debug/console line to stdout (the firmware's `printf`), which the bench keeps as the board log.
    pub fn log(&mut self, text: &str) {
        print!("{text}");
        if !text.ends_with('\n') {
            println!();
        }
    }

    /// Reports an unsupported feature once per name (`fastboard.unsupported_command` on stdout).
    pub fn unsupported(&mut self, what: &str) {
        if self.warned.insert(what.to_owned()) {
            self.log(&format!("WARNING: {UNSUPPORTED}: {what} is not emulated in fast mode\n"));
        }
    }

    /// Text that the firmware broadcasts to USB/UART consoles only (never to network consoles): goes to stdout.
    pub fn broadcast(&mut self, text: &str) {
        self.log(text);
    }

    /// `Module::broadcast_halt(true)`: stop, flush, modules to their halt state, position re-synced.
    pub fn halt(&mut self) {
        if self.halted {
            return;
        }
        self.halted = true;
        self.motion.stop_now();
        self.robot.s_value = 0.0;
        self.robot.clear_tags();
        self.continuous_jog = false;
        self.player.on_halt();
        crate::modules::on_halt(self);
    }

    /// `broadcast_halt(false)`.
    pub fn unhalt(&mut self) {
        self.halted = false;
        crate::modules::on_unhalt(self);
    }

    /// Sends text to a console (no-op for the player and internal sources).
    pub fn send_to(&self, source: Source, text: &str) {
        if let Source::Console(id) = source {
            if let Some(console) = self.consoles.get(&id) {
                console.output.send(text.as_bytes().to_vec());
            }
        }
    }

    /// Reply sink for a source.
    pub fn sink(&self, source: Source) -> Sink {
        match source {
            Source::Console(id) => {
                self.consoles.get(&id).map_or(Sink::Null, |c| Sink::Console(c.output.clone()))
            }
            _ => Sink::Null,
        }
    }

    /// Machine position of the last milestone, X Y Z, as `f32`.
    pub fn machine_xyz(&self) -> [f32; 3] {
        let m = self.motion.milestone();
        std::array::from_fn(|i| m.get(i).copied().unwrap_or(0.0) as f32)
    }

    /// Real-time machine position (from executed steps), X Y Z.
    pub fn realtime_xyz(&self) -> [f32; 3] {
        let m = self.motion.executed_position();
        std::array::from_fn(|i| m.get(i).copied().unwrap_or(0.0) as f32)
    }
}
