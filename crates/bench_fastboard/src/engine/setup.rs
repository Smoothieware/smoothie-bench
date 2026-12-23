//! Boot: command-line options, `config.ini`, the Board, the first Hello and declarations, `config-override`.
use super::io::{Io, PwmTable};
use super::{Board, Ctx, KEYFRAME_US};
use crate::cfg::{self, Cfg};
use crate::channel::Channel;
use crate::gcode::GcodeProcessor;
use crate::pins::{pin_name, PinSpec, PinTable};
use crate::player::Player;
use crate::robot::Robot;
use crate::sd::SdCard;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::path::PathBuf;

/// Actuator section names in axis order (the firmware's `actuator_names`).
pub const ACTUATOR_NAMES: [&str; 6] = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];
const AXIS_LETTERS: &[u8; 6] = b"xyzabc";

/// Process options. The bench passes the same `--bench-*` options as to the firmware binary.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// SD folder: an inherited directory descriptor (`--sd-fd=N`) or a path (`--sd=PATH`).
    pub sd_fd: Option<RawFd>,
    /// SD folder path (tests and manual runs).
    pub sd_path: Option<PathBuf>,
    /// Listening TCP sockets (`--listen-fd=N`, repeatable) inherited from the bench.
    pub listen_fds: Vec<RawFd>,
    /// TCP ports to bind on 127.0.0.1 (`--listen=PORT`, manual runs).
    pub listen_ports: Vec<u16>,
    /// Record channel datagram socket (`--bench-fd=N`).
    pub bench_fd: Option<RawFd>,
    /// Paced by the bench (`--bench-pace`); otherwise simulated time follows the wall clock.
    pub pace: bool,
    /// Bench generation (`--bench-generation=G`).
    pub generation: u32,
    /// `/demo` volume request socket (`--bench-demo-fd=N`).
    pub demo_fd: Option<RawFd>,
    /// `/demo` volume directory (`--bench-demo-root=N`).
    pub demo_root_fd: Option<RawFd>,
}

/// Errors in the command line.
#[derive(Debug, thiserror::Error)]
pub enum OptionError {
    /// Unknown option.
    #[error("unknown option {0}")]
    Unknown(String),
    /// Bad number.
    #[error("invalid value in {0}")]
    Value(String),
    /// Missing SD folder.
    #[error("no SD folder (--sd-fd=N or --sd=PATH)")]
    NoSd,
}

fn number<T: std::str::FromStr>(arg: &str, value: &str) -> Result<T, OptionError> {
    value.parse().map_err(|_| OptionError::Value(arg.to_owned()))
}

impl Options {
    /// Parses the arguments (without the program name).
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, OptionError> {
        let mut o = Self::default();
        for arg in args {
            let (name, value) = arg.split_once('=').unwrap_or((arg.as_str(), ""));
            match name {
                "--sd-fd" => o.sd_fd = Some(number(&arg, value)?),
                "--sd" => o.sd_path = Some(PathBuf::from(value)),
                "--listen-fd" => o.listen_fds.push(number(&arg, value)?),
                "--listen" => o.listen_ports.push(number(&arg, value)?),
                "--bench-fd" => o.bench_fd = Some(number(&arg, value)?),
                "--bench-pace" => o.pace = true,
                "--bench-generation" => o.generation = number(&arg, value)?,
                "--bench-format" => {}
                "--bench-demo-fd" => o.demo_fd = Some(number(&arg, value)?),
                "--bench-demo-root" => o.demo_root_fd = Some(number(&arg, value)?),
                _ => return Err(OptionError::Unknown(arg.clone())),
            }
        }
        if o.sd_fd.is_none() && o.sd_path.is_none() {
            return Err(OptionError::NoSd);
        }
        Ok(o)
    }

    /// Enters the SD folder (the working directory is the firmware's `/sd` from now on).
    pub fn enter_sd(&self) -> std::io::Result<()> {
        if let Some(fd) = self.sd_fd {
            std::env::set_current_dir(format!("/proc/self/fd/{fd}"))
        } else if let Some(path) = &self.sd_path {
            std::env::set_current_dir(path)
        } else {
            Ok(())
        }
    }

    /// The listening sockets: inherited descriptors plus freshly bound ports.
    pub fn listeners(&self) -> std::io::Result<Vec<std::net::TcpListener>> {
        let mut out = Vec::new();
        for fd in &self.listen_fds {
            // SAFETY: the bench passes each listening socket descriptor exactly once and nothing else in this
            // process owns it.
            #[allow(unsafe_code)]
            let owned = unsafe { OwnedFd::from_raw_fd(*fd) };
            out.push(std::net::TcpListener::from(owned));
        }
        for port in &self.listen_ports {
            out.push(std::net::TcpListener::bind(("127.0.0.1", *port))?);
        }
        Ok(out)
    }
}

/// The record channel socket from `--bench-fd`, or a pair end whose peer is closed when the board runs alone:
/// sends then fail at once and the channel drops the batch, so a board without a bench never blocks on a
/// full socket that nobody reads.
pub fn bench_socket(options: &Options) -> std::io::Result<tokio::net::UnixDatagram> {
    let std_socket = if let Some(fd) = options.bench_fd {
        // SAFETY: the bench passes its end of the record socketpair once; this process owns it from here.
        #[allow(unsafe_code)]
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        std::os::unix::net::UnixDatagram::from(owned)
    } else {
        let (ours, theirs) = std::os::unix::net::UnixDatagram::pair()?;
        drop(theirs);
        ours
    };
    std_socket.set_nonblocking(true)?;
    tokio::net::UnixDatagram::from_std(std_socket)
}

/// Builds the board from the SD folder's `config.ini` (working directory = SD root).
pub fn build_board(options: &Options, socket: tokio::net::UnixDatagram) -> Result<Board, String> {
    let bytes = std::fs::read("config.ini").map_err(|e| format!("cannot read /sd/config.ini: {e}"))?;
    board_from_config(&bytes, options, socket)
}

/// Builds the board from the bytes of its `config.ini` (the SD card is the working directory).
fn board_from_config(
    bytes: &[u8],
    options: &Options,
    socket: tokio::net::UnixDatagram,
) -> Result<Board, String> {
    let cfg = Cfg::parse(bytes);
    let player = Player::configure(&cfg);
    let general = cfg.section("general");
    let grbl = cfg::boolean(&general, "grbl_mode", false);
    let use_override = cfg::boolean(&general, "config-override", false);
    let mut motion =
        crate::motion::Motion::from_config(cfg.document()).map_err(|e| format!("motion config: {e}"))?;
    let channel = Channel::new(socket, options.generation, super::shell::VERSION.to_owned());
    let mut io = Io {
        now_us: 0,
        channel,
        pins: PinTable::default(),
        pwm: PwmTable::from_config(&cfg),
        started: false,
    };
    let mut robot = Robot::from_config(&cfg, motion.is_delta());
    let mut declarations = String::new();
    let actuators: BTreeMap<String, cfg::Keys> = cfg.sub_sections("actuator").into_iter().collect();
    let steps = motion.steps_per_mm();
    for (i, name) in ACTUATOR_NAMES.iter().enumerate() {
        let master = (0..3).find(|&a| motion.slave_slot(a) == Some(i));
        if i >= motion.axis_count() && master.is_none() {
            continue;
        }
        let Some(keys) = actuators.get(*name) else { continue };
        let step = PinSpec::parse(&cfg::string(keys, "step_pin", "nc"));
        let dir = PinSpec::parse(&cfg::string(keys, "dir_pin", "nc"));
        if let Some(en) = PinSpec::parse(&cfg::string(keys, "en_pin", "nc")) {
            io.pins.add_output(en.index, !en.inverted);
            robot.enable_pins.push(en);
        }
        let (Some(step), Some(dir)) = (step, dir) else { continue };
        io.pins.add_output(step.index, step.inverted);
        io.pins.add_output(dir.index, dir.inverted);
        // A declared actuator gets step counters: Move records update them and State keyframes carry them.
        io.channel.axes[i] = Some(crate::channel::AxisCounter::default());
        let _ = writeln!(
            declarations,
            "A {} {name} {} {} {} {}",
            char::from(AXIS_LETTERS[i]),
            pin_name(step.index),
            pin_name(dir.index),
            u8::from(dir.inverted),
            crate::cfmt::g(steps[master.unwrap_or(i)])
        );
    }
    let mut log = Vec::new();
    let modules = crate::modules::configure(&cfg, &mut io, &mut motion, &mut log);
    if let Some(laser) = &modules.laser {
        // The firmware's Laser module puts `default_power` into the Robot's S value at boot.
        robot.s_value = laser.default_power();
    }
    let mut gcode = GcodeProcessor::new();
    gcode.set_grbl_mode(grbl);
    let mut sd = SdCard::new(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    if let (Some(socket), Some(root)) = (options.demo_fd, options.demo_root_fd) {
        match crate::sd::Demo::from_descriptors(socket, root) {
            Some(demo) => sd.set_demo(demo),
            None => eprintln!("fastboard: the /demo volume descriptors are unusable; /demo names nothing"),
        }
    }
    let mut board = Board {
        io,
        motion,
        robot,
        modules,
        sd,
        gcode,
        cfg,
        grbl,
        use_override,
        halted: false,
        consoles: BTreeMap::new(),
        inbox: VecDeque::new(),
        subroutines: BTreeMap::new(),
        subroutine_defs: Vec::new(),
        queries: VecDeque::new(),
        cmd_waiting: false,
        wake_at: None,
        player,
        next_keyframe_us: KEYFRAME_US,
        continuous_jog: false,
        override_loaded: false,
        acks: Vec::new(),
        hello_pending: false,
        inputs: vec![super::controls::InputCommand::default(); crate::pins::PIN_COUNT],
        input_counter: 0,
        deferred_controls: Vec::new(),
        warned: BTreeSet::new(),
        outputs: Vec::new(),
        boot_declarations: declarations,
    };
    board.log(&format!("INFO: grbl mode {}\n", if grbl { "set" } else { "not set" }));
    for line in log {
        board.log(&line);
    }
    Ok(board)
}

/// First records: Hello, the boot declarations (axes, pins, thermal channels), a State keyframe.
pub fn announce(b: &mut Board) {
    b.io.started = true;
    let now = b.io.now_us;
    let parts = super::clock::state_parts(b);
    b.io.channel.hello(now, &parts);
    let mut text = format!("R\n{}", std::mem::take(&mut b.boot_declarations));
    for (index, direction) in b.io.pins.take_new_declarations() {
        text.push_str(&super::clock::pin_declaration(index, direction));
    }
    text.push_str(&crate::modules::declarations(b));
    b.io.channel.declare(&text, now);
    let parts = super::clock::state_parts(b);
    b.io.channel.state(now, &parts);
    b.io.channel.report_pace(now, true);
}

/// Boot-time command work: `config-override` (when enabled) and `/sd/on_boot.gcode`.
pub async fn boot_commands(ctx: &Ctx) {
    if ctx.with(|b| b.use_override) && std::path::Path::new(super::dispatch::OVERRIDE_FILE).exists() {
        let loaded = super::dispatch::load_override(ctx, super::dispatch::OVERRIDE_FILE).await;
        ctx.with(|b| {
            b.log(if loaded {
                "INFO: config override loaded\n"
            } else {
                "WARNING: config override failed\n"
            });
        });
    }
    let player = ctx.with(|b| b.cfg.section("player"));
    if cfg::boolean(&player, "on_boot_gcode_enable", true) {
        let name = cfg::string(&player, "on_boot_gcode", "/sd/on_boot.gcode");
        ctx.with(|b| {
            if let Some(path) = b.sd.resolve(&name) {
                if path.is_file() {
                    b.inbox.push_back((super::Source::Internal, format!("play {name}")));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Options;
    use crate::channel::Control;

    /// Every pin of a booted board takes the bench's overrides: an endstop input idles high (pull-up, so
    /// "pressed" for a plain pin) until the bench forces it low. Regression: the override table started empty,
    /// so the bench's levels were dropped and `$H` stopped at once.
    #[test]
    fn a_booted_board_applies_input_overrides() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (socket, _bench) = tokio::net::UnixDatagram::pair().unwrap();
            let options = Options::parse(["--sd=/nonexistent".to_owned()]).unwrap();
            let config = b"[motion control]\narm_solution = cartesian\n[actuator]\nalpha.steps_per_mm = 80\n\
beta.steps_per_mm = 80\ngamma.steps_per_mm = 80\n[endstops]\nminx.enable = true\nminx.pin = PD0\nminx.axis = X\n\
minx.homing_direction = home_to_min\n";
            let mut b = super::board_from_config(config, &options, socket).unwrap();
            let pd0 = crate::pins::PinSpec::parse("PD0").unwrap();
            assert!(b.io.pins.is_input(pd0.index), "the endstop allocates its pin");
            assert!(b.io.pins.get(&pd0), "an unforced pull-up input reads high");
            let rest = super::super::controls::apply(
                &mut b,
                vec![Control::Input { pin: pd0.index, level: Some(false), requested_at: 0 }],
            );
            assert!(rest.is_empty());
            assert!(!b.io.pins.get(&pd0), "the bench's low level is applied");
        });
    }

    #[test]
    fn applying_an_input_is_not_a_firmware_read() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (socket, bench) = tokio::net::UnixDatagram::pair().unwrap();
            let options = Options::parse(["--sd=/nonexistent".to_owned()]).unwrap();
            use bench_wire::bytes::get64;
            use bench_wire::record::{parse_records, record_kind};
            let config = b"[motion control]\narm_solution = cartesian\n[actuator]\nalpha.steps_per_mm = 80\n\
beta.steps_per_mm = 80\ngamma.steps_per_mm = 80\n";
            let mut b = super::board_from_config(config, &options, socket).unwrap();
            let pin = crate::pins::PinSpec::parse("PD0!").unwrap();
            b.io.pins.add_input(&pin);
            // Legacy observers receive only first reads, never applications.
            b.io.channel.support.input_observations = false;
            let before = b.io.channel.pending_bytes();
            let edge = Control::Input { pin: pin.index, level: Some(false), requested_at: 20 };
            b.io.now_us = 22;
            assert!(super::super::controls::apply(&mut b, vec![edge]).is_empty());
            let _ = b.io.pins.bitmap();
            assert_eq!(b.io.channel.pending_bytes(), before, "unread override");
            // The first edge expires unread. Its replacement is sampled twice.
            b.io.channel.support.input_observations = true;
            b.io.now_us = 45;
            let next = Control::Input { pin: pin.index, level: Some(true), requested_at: 40 };
            assert!(super::super::controls::apply(&mut b, vec![next]).is_empty());
            b.io.now_us = 1000;
            assert!(!b.io.pins.get(&pin));
            super::super::controls::report_reads(&mut b);
            b.io.now_us = 2000;
            assert!(!b.io.pins.get(&pin));
            super::super::controls::report_reads(&mut b);
            b.io.channel.socket().writable().await.unwrap();
            b.io.channel.try_flush();
            let mut packet = [0; 4096];
            let length = tokio::time::timeout(std::time::Duration::from_secs(2), bench.recv(&mut packet))
                .await
                .unwrap()
                .unwrap();
            let records = parse_records(&packet[..length]).unwrap();
            let reports: Vec<_> = records.iter().filter(|r| r.kind == record_kind::INPUT).collect();
            assert_eq!(reports.len(), 2);
            for (record, expected) in reports.iter().zip([45, 1000]) {
                assert_eq!(record.index, pin.index);
                assert_eq!(record.payload[0], 1, "electrical high despite logical inversion");
                assert_eq!(record.payload[1], u8::from(expected == 1000));
                assert_eq!(get64(&record.payload[2..]), 2);
                assert_eq!(get64(&record.payload[10..]), 40);
                assert_eq!(get64(&record.payload[18..]), expected);
            }
        });
    }

    #[test]
    fn parses_options() {
        let o = Options::parse(
            [
                "--sd=/tmp/x",
                "--listen-fd=7",
                "--bench-fd=5",
                "--bench-pace",
                "--bench-generation=3",
                "--bench-format=moves",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(o.listen_fds, vec![7]);
        assert_eq!(o.bench_fd, Some(5));
        assert!(o.pace);
        assert_eq!(o.generation, 3);
        assert!(Options::parse(["--bogus".to_owned()]).is_err());
        assert!(Options::parse(Vec::<String>::new()).is_err());
    }
}
