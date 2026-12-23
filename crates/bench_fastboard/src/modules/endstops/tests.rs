//! Endstop tests and the module test rig: a board built from config text, a miniature engine loop, and a bench
//! stand-in that acknowledges Probe/Homing arms and forces switch inputs from the executed machine position.
use crate::cfg::Cfg;
use crate::channel::{BenchSupport, Channel, Control};
use crate::engine::controls::{self, InputCommand};
use crate::engine::io::{Io, PwmTable};
use crate::engine::{clock, dispatch, Board, Ctx, Reply, Sink, Source, KEYFRAME_US};
use crate::gcode::GcodeProcessor;
use crate::pins::{PinSpec, PinTable, PIN_COUNT};
use bench_wire::bytes::get32;
use bench_wire::record::{parse_records, record_kind as k, Record};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use tokio::sync::Notify;

/// Simulated-time step of the rig (the bench's lockstep window while a cycle is armed).
const WINDOW_US: u64 = 200;
/// Safety bound on simulated time per command.
const MAX_US: u64 = 60_000_000;

/// Base machine: three Cartesian actuators at 80 steps/mm.
pub(in crate::modules) const MACHINE: &str = "[motion control]\narm_solution = cartesian\n\
z_axis_max_speed = 60000\n[actuator]\nalpha.steps_per_mm = 80\nbeta.steps_per_mm = 80\ngamma.steps_per_mm = 80\n";

/// Switch model: forced input levels as a function of the board (executed position).
pub(in crate::modules) type BenchModel = Box<dyn FnMut(&Board) -> Vec<(u8, bool)>>;

/// The board, its command context, the bench side of the record socket and the bench stand-in.
pub(in crate::modules) struct Rig {
    pub board: Rc<RefCell<Board>>,
    ctx: Ctx,
    wake: Rc<Notify>,
    peer: std::os::unix::net::UnixDatagram,
    /// Every record the board sent.
    pub records: Vec<Record>,
    /// Arms acknowledged, and Move records seen while an arm was waiting for its acknowledgement.
    pub acked: u32,
    pub moves_before_ack: u32,
    pending_acks: Vec<Control>,
    unacked: bool,
    forced: BTreeMap<u8, bool>,
    model: Option<BenchModel>,
    local: tokio::task::LocalSet,
    rt: tokio::runtime::Runtime,
}

/// Builds a board from `MACHINE` plus `extra` config text; returns the rig and the boot log of the modules.
pub(in crate::modules) fn board(extra: &str) -> (Rig, Vec<String>) {
    board_text(&format!("{MACHINE}{extra}"))
}

/// Builds a board from the whole config text.
pub(in crate::modules) fn board_text(text: &str) -> (Rig, Vec<String>) {
    let cfg = Cfg::parse(text.as_bytes());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let guard = rt.enter();
    let (ours, peer) = tokio::net::UnixDatagram::pair().expect("socket pair");
    let mut motion = crate::motion::Motion::from_config(cfg.document()).expect("motion config");
    let channel = Channel::new(ours, 0, String::new());
    let mut io =
        Io { now_us: 0, channel, pins: PinTable::default(), pwm: PwmTable::from_config(&cfg), started: true };
    io.channel.set_pace(
        u64::MAX,
        BenchSupport {
            probe_ready: true,
            homing_ready: true,
            homing_debounce: true,
            input_observations: false,
        },
    );
    let robot = crate::robot::Robot::from_config(&cfg, motion.is_delta());
    let mut log = Vec::new();
    let modules = crate::modules::configure(&cfg, &mut io, &mut motion, &mut log);
    let mut gcode = GcodeProcessor::new();
    gcode.set_grbl_mode(false);
    let board = Board {
        io,
        motion,
        robot,
        modules,
        sd: crate::sd::SdCard::new(std::env::temp_dir()),
        gcode,
        cfg,
        grbl: false,
        use_override: false,
        halted: false,
        consoles: BTreeMap::new(),
        inbox: VecDeque::new(),
        subroutines: std::collections::BTreeMap::new(),
        subroutine_defs: Vec::new(),
        queries: VecDeque::new(),
        cmd_waiting: false,
        wake_at: None,
        player: crate::player::Player::default(),
        next_keyframe_us: KEYFRAME_US,
        continuous_jog: false,
        override_loaded: false,
        acks: Vec::new(),
        hello_pending: false,
        inputs: vec![InputCommand::default(); PIN_COUNT],
        input_counter: 0,
        deferred_controls: Vec::new(),
        warned: BTreeSet::new(),
        outputs: Vec::new(),
        boot_declarations: String::new(),
    };
    let board = Rc::new(RefCell::new(board));
    let wake = Rc::new(Notify::new());
    let ctx = Ctx::new(board.clone(), wake.clone());
    // The bench side reads with plain non-blocking syscalls: tokio's cached readiness would hide the last
    // packet of a command until the next reactor turn.
    let peer = peer.into_std().expect("std socket");
    peer.set_nonblocking(true).expect("non-blocking");
    drop(guard);
    let rig = Rig {
        board,
        ctx,
        wake,
        peer,
        records: Vec::new(),
        acked: 0,
        moves_before_ack: 0,
        pending_acks: Vec::new(),
        unacked: false,
        forced: BTreeMap::new(),
        model: None,
        local: tokio::task::LocalSet::new(),
        rt,
    };
    (rig, log)
}

/// Bench pin index of a pin name.
pub(in crate::modules) fn pin(name: &str) -> u8 {
    PinSpec::parse(name).expect("pin").index
}

impl Rig {
    /// Installs the switch model.
    pub fn model(&mut self, model: impl FnMut(&Board) -> Vec<(u8, bool)> + 'static) {
        self.model = Some(Box::new(model));
    }

    /// Records of `kind`.
    pub fn kinds(&self, kind: u8) -> Vec<&Record> {
        self.records.iter().filter(|r| r.kind == kind).collect()
    }

    fn read_records(&mut self) {
        let mut buffer = vec![0u8; 64 * 1024];
        while let Ok(n) = self.peer.recv(&mut buffer) {
            for r in parse_records(&buffer[..n]).unwrap_or_default() {
                if (r.kind == k::PROBE || r.kind == k::HOMING) && r.payload.len() > 4 {
                    let pin = if r.kind == k::HOMING { 255 } else { r.index };
                    self.pending_acks.push(Control::ProbeReady { pin, token: get32(&r.payload) });
                    self.unacked = true;
                }
                if r.kind == k::MOVE && self.unacked {
                    self.moves_before_ack += 1;
                }
                self.records.push(r);
            }
        }
    }

    /// Bench side of one step: flush, read records, acknowledge arms (one step later), force inputs.
    fn bench_step(&mut self) {
        let acks = std::mem::take(&mut self.pending_acks);
        loop {
            self.board.borrow_mut().io.channel.try_flush();
            self.read_records();
            if self.board.borrow().io.channel.pending_bytes() == 0 {
                break;
            }
            let socket = self.board.borrow().io.channel.socket();
            self.rt.block_on(async { socket.writable().await }).expect("writable");
        }
        let mut controls = Vec::new();
        if !acks.is_empty() {
            self.acked += acks.len() as u32;
            self.unacked = false;
            controls.extend(acks);
        }
        if let Some(model) = self.model.as_mut() {
            let b = self.board.borrow();
            for (pin, level) in model(&b) {
                if self.forced.get(&pin) != Some(&level) {
                    self.forced.insert(pin, level);
                    controls.push(Control::Input { pin, level: Some(level), requested_at: b.io.now_us });
                }
            }
        }
        if !controls.is_empty() {
            let mut b = self.board.borrow_mut();
            let rest = controls::apply(&mut b, controls);
            b.deferred_controls.extend(rest);
        }
    }

    fn advance_one(&mut self) {
        let mut b = self.board.borrow_mut();
        let limit = b.io.now_us + WINDOW_US;
        let stop = clock::next_stop(&b, limit);
        clock::advance(&mut b, stop);
    }

    /// Forces `pin` at simulated time `at_us` (advancing an idle board until then).
    pub fn force_at(&mut self, at_us: u64, pin: u8, level: Option<bool>) {
        while self.board.borrow().io.now_us < at_us {
            self.bench_step();
            self.advance_one();
        }
        let mut b = self.board.borrow_mut();
        let now = b.io.now_us;
        let _ = controls::apply(&mut b, vec![Control::Input { pin, level, requested_at: now }]);
    }

    /// Runs one line through the dispatcher to completion; returns the console text.
    pub fn run_line(&mut self, line: &str) -> String {
        let gc = self.board.borrow_mut().gcode.parse(line).expect("parse").remove(0);
        let ctx = self.ctx.clone();
        let handle = self.local.spawn_local(async move {
            let mut reply = Reply::new(Sink::Capture(String::new()));
            dispatch::dispatch_gcode(&ctx, Source::Internal, &gc, &mut reply, true).await;
            reply.captured().unwrap_or_default().to_owned()
        });
        let start = self.board.borrow().io.now_us;
        loop {
            self.bench_step();
            let board = self.board.clone();
            let wake = self.wake.clone();
            board.borrow_mut().cmd_waiting = false;
            wake.notify_one();
            let finished = self.rt.block_on(self.local.run_until(async {
                loop {
                    tokio::task::yield_now().await;
                    if handle.is_finished() {
                        return true;
                    }
                    if board.borrow().cmd_waiting {
                        return false;
                    }
                }
            }));
            if finished {
                break;
            }
            assert!(self.board.borrow().io.now_us - start < MAX_US, "command did not finish: {line}");
            self.advance_one();
        }
        self.bench_step();
        self.rt.block_on(self.local.run_until(handle)).expect("command task")
    }
}

/// Free-function forms for the other modules' tests.
pub(in crate::modules) fn run_line(rig: &mut Rig, line: &str) -> String {
    rig.run_line(line)
}

/// Forces `pin` to `level` at `at_us`.
pub(in crate::modules) fn drive(rig: &mut Rig, at_us: u64, pin: u8, level: Option<bool>) {
    rig.force_at(at_us, pin, level);
}

const ENDSTOPS: &str = "[endstops]\ncommon.debounce_ms = 0\n\
minx.enable = true\nminx.pin = PF1^\nminx.axis = X\nminx.homing_direction = home_to_min\nminx.homing_position = 0\n\
minx.fast_rate = 50\nminx.slow_rate = 5\nminx.retract = 2\nminx.max_travel = 30\nminx.limit_enable = false\n\
miny.enable = true\nminy.pin = PF2^\nminy.axis = Y\nminy.homing_direction = home_to_min\nminy.homing_position = 0\n\
miny.fast_rate = 50\nminy.slow_rate = 5\nminy.retract = 2\nminy.max_travel = 30\n\
maxz.enable = true\nmaxz.pin = PF3^!\nmaxz.axis = Z\nmaxz.homing_direction = home_to_max\nmaxz.homing_position = 100\n\
maxz.fast_rate = 20\nmaxz.slow_rate = 2\nmaxz.retract = 1\nmaxz.max_travel = 20\nmaxz.limit_enable = true\n\
bad.enable = true\nbad.pin = nc\nbad.axis = X\n";

/// Switches `x_at` mm below the X start, `y_at` below Y, `z_at` above Z, in the physical (actuator) frame.
fn switches(rig: &mut Rig, x_at: f64, y_at: f64, z_at: f64) {
    let pins = [pin("PF1"), pin("PF2"), pin("PF3")];
    let mut origin: Option<[f64; 3]> = None;
    rig.model(move |board| {
        let act = board.motion.executed_actuator_position();
        let start = *origin.get_or_insert([act[0], act[1], act[2]]);
        let moved: [f64; 3] = std::array::from_fn(|i| act[i] - start[i]);
        // Electrical levels; PF3 is inverted (`!`), so its switch pulls the line low when triggered.
        vec![(pins[0], moved[0] <= -x_at), (pins[1], moved[1] <= -y_at), (pins[2], moved[2] < z_at)]
    });
}

#[test]
fn configures_with_firmware_texts() {
    let (rig, log) = board(ENDSTOPS);
    assert!(log.contains(&"DEBUG: configure endstops\n".to_owned()));
    assert!(log.contains(&"ERROR: configure-endstop: no pin defined or illegal pin for bad\n".to_owned()));
    assert!(
        !log.contains(&"WARNING: configure-endstop: no common settings found. Using defaults\n".to_owned())
    );
    let b = rig.board.borrow();
    let es = b.modules.endstops.as_ref().expect("endstops");
    assert_eq!(es.homing.len(), 3);
    assert!(es.can_z_home() && !es.is_homed() && !es.is_homing());
    assert!(es.limit_enabled);
    let (none, log) = board("[endstops]\nx.enable = false\n");
    assert!(none.board.borrow().modules.endstops.is_none());
    assert!(log.contains(&"INFO: No endstops enabled\n".to_owned()));
}

#[test]
fn m119_and_offsets_texts() {
    let (mut rig, _) = board(ENDSTOPS);
    rig.force_at(0, pin("PF1"), Some(true));
    rig.force_at(0, pin("PF2"), Some(false));
    rig.force_at(0, pin("PF3"), Some(true));
    let text = rig.run_line("M119");
    assert_eq!(text, "X_min:1 Y_min:0 Z_max:0 pins- (Z:H:L)PF3! (X:H)PF1 (Y:H)PF2 \nok\n");
    assert_eq!(rig.run_line("M206 X1.5"), "X: 1.500 Y: 0.000 Z: 0.000  will take effect next home\nok\n");
    assert!(rig.run_line("M500").ends_with(";Home offset (mm):\nM206 X1.50 Y0.00 Z0.00 \nok\n"));
    assert_eq!(rig.run_line("G28.6"), "X:0 Y:0 Z:0 \nok\n");
    assert_eq!(rig.run_line("G28.3 X10"), "ok\n");
    assert_eq!(rig.run_line("G28.6"), "X:1 Y:0 Z:0 \nok\n");
    assert_eq!(rig.run_line("M306 Y3"), "error: Axis Y must be homed before setting Homing offset\nok\n");
    assert_eq!(rig.run_line("M666 X0.25"), "X: 0.2500 Y: 0.0000 Z: 0.0000\nok\n");
}

#[test]
fn homes_with_handshakes_and_stops_at_the_switches() {
    let (mut rig, _) = board(ENDSTOPS);
    switches(&mut rig, 12.0, 7.0, 5.0);
    let reply = rig.run_line("G28");
    assert_eq!(reply, "ok\n");
    let b = rig.board.borrow();
    let es = b.modules.endstops.as_ref().expect("endstops");
    assert!(es.is_homed() && !es.is_homing());
    let pos = b.machine_xyz();
    assert!((pos[0] - 0.0).abs() < 1e-3 && (pos[1] - 0.0).abs() < 1e-3, "{pos:?}");
    // Z is a limit switch: homed to 100, then backed off by its 1 mm retract.
    assert!((pos[2] - 99.0).abs() < 1e-3, "{pos:?}");
    drop(b);
    // Arms: XY fast, Z fast, retract, slow approach, Z back-off; each acknowledged and disarmed.
    let homing = rig.kinds(k::HOMING);
    let arms = homing.iter().filter(|r| r.payload.len() > 4).count();
    let disarms = homing.iter().filter(|r| r.payload.len() == 4).count();
    let seq: Vec<_> = homing.iter().map(|r| (r.time_us, r.payload.len(), get32(&r.payload))).collect();
    assert_eq!((arms, disarms), (5, 5), "{seq:?}");
    assert_eq!(rig.acked, 5);
    assert_eq!(rig.moves_before_ack, 0, "no motion before the bench acknowledged the arm");
    // First arm: X and Y bits, 50 mm/s, approach (not backing off), 0 debounce polls.
    let first = homing[0];
    assert_eq!(get32(&first.payload[4..]), 50_000);
    assert_eq!(first.payload[8], 0b011);
    assert_eq!(first.payload[9], 0);
    assert_eq!(get32(&first.payload[10..]), 0);
}

#[test]
fn stops_within_one_poll_of_the_switch() {
    let (mut rig, _) = board(ENDSTOPS);
    let x = pin("PF1");
    let mut start: Option<f64> = None;
    let furthest = Rc::new(RefCell::new(0.0f64));
    let seen = furthest.clone();
    rig.model(move |b| {
        let act = b.motion.executed_actuator_position()[0];
        let p = act - *start.get_or_insert(act);
        let mut f = seen.borrow_mut();
        *f = f.min(p);
        vec![(x, p <= -12.0)]
    });
    assert_eq!(rig.run_line("G28 X0"), "ok\n");
    // Overshoot past the switch: at most one 10 ms poll at 50 mm/s plus one bench window.
    let overshoot = -12.0 - *furthest.borrow();
    assert!(overshoot > 0.0 && overshoot <= 50.0 * (0.010 + 2.0 * WINDOW_US as f64 * 1e-6), "{overshoot}");
}

#[test]
fn missing_switch_fails_the_cycle() {
    let (mut rig, _) = board(ENDSTOPS);
    let y = pin("PF2");
    rig.model(move |_| vec![(y, false)]);
    let reply = rig.run_line("G28 Y0");
    assert_eq!(reply, "ERROR: Homing cycle failed\nok\n");
    let b = rig.board.borrow();
    assert!(b.halted);
    assert!(!b.modules.endstops.as_ref().expect("endstops").is_homed());
    drop(b);
    let disarms = rig.kinds(k::HOMING).iter().filter(|r| r.payload.len() == 4).count();
    assert_eq!(disarms, 1, "the armed fast move is disarmed after the halt");
}

#[test]
fn hard_limit_halts_a_move_and_rearms_when_cleared() {
    let (mut rig, _) = board(ENDSTOPS);
    let z = pin("PF3");
    let mut start: Option<f64> = None;
    rig.model(move |b| {
        let act = b.motion.executed_actuator_position()[2];
        let s = *start.get_or_insert(act);
        vec![(z, act - s < 3.0)]
    });
    assert_eq!(rig.run_line("G1 Z10 F600"), "ok\n");
    rig.run_line("G4 P2000");
    let b = rig.board.borrow();
    assert!(b.halted, "Z limit hit while moving up");
    assert_eq!(b.modules.endstops.as_ref().expect("endstops").status, super::Status::LimitTriggered);
    let z_now = b.machine_xyz()[2];
    assert!(z_now < 3.5, "stopped near the switch: {z_now}");
    drop(b);
    rig.model(move |_| vec![(z, true)]);
    let later = rig.board.borrow().io.now_us + 1_000;
    rig.force_at(later, z, Some(true));
    assert_eq!(
        rig.board.borrow().modules.endstops.as_ref().expect("endstops").status,
        super::Status::LimitTriggered
    );
    rig.force_at(later + 10_000, z, Some(true));
    assert_eq!(
        rig.board.borrow().modules.endstops.as_ref().expect("endstops").status,
        super::Status::NotHoming
    );
}

#[test]
fn held_limit_uses_the_moving_motor_even_when_the_queue_returns_home() {
    let (mut rig, _) = board(ENDSTOPS);
    let z = pin("PF3");
    rig.force_at(0, z, Some(false));
    rig.run_line("G1 X1 F600");
    rig.run_line("M400");
    assert!(!rig.board.borrow().halted, "Z is stationary");
    rig.run_line("G1 Z10 F600");
    rig.run_line("G1 Z0 F600");
    rig.run_line("M400");
    let b = rig.board.borrow();
    assert!(b.halted);
    assert!(b.machine_xyz()[2] < 0.2);
}

#[test]
fn hard_limit_pulse_between_samples_does_not_halt() {
    let (mut rig, _) = board(ENDSTOPS);
    let z = pin("PF3");
    rig.model(move |b| vec![(z, !(501_000..505_000).contains(&b.io.now_us))]);
    rig.run_line("G1 Z10 F600");
    rig.run_line("M400");
    let b = rig.board.borrow();
    assert!(!b.halted);
    assert!((b.machine_xyz()[2] - 10.0).abs() < 1e-6);
}

#[test]
fn observed_clear_limit_sleeps_until_the_next_override() {
    let (mut rig, _) = board(ENDSTOPS);
    let z = pin("PF3");
    rig.force_at(0, z, Some(true));
    rig.force_at(15_000, z, Some(true));
    assert_eq!(super::next_tick_us(&rig.board.borrow()), Some(20_000));
    rig.run_line("G1 Z1 F600");
    rig.run_line("M400");
    assert_eq!(super::next_tick_us(&rig.board.borrow()), None);
    let now = rig.board.borrow().io.now_us;
    rig.force_at(now, z, Some(false));
    assert_eq!(super::next_tick_us(&rig.board.borrow()), Some(super::bench::next_tick(now, 10_000)));
    rig.run_line("G1 Z2 F600");
    rig.run_line("M400");
    assert!(rig.board.borrow().halted);
}

/// M114 through the whole dispatcher: the Robot prints the axes and only the extruder module appends ` E:`
/// (regression: both did, so the fast board printed `E:` twice).
#[test]
fn m114_prints_the_extruder_once() {
    let (mut rig, _) =
        board("delta.steps_per_mm = 140\n[extruder]\nhotend.enable = true\nhotend.tool_id = 0\n");
    assert_eq!(rig.run_line("G92 E2.5"), "ok\n");
    assert_eq!(rig.run_line("M114"), "ok C: X:0.0000 Y:0.0000 Z:0.0000 E:2.5000 \n");
}

/// SCARA homing: X and Y home in actuator space (arm solution disabled) from the -30/30 start, Z normally; the
/// positions end at the homing positions through the arm solution.
#[test]
fn scara_homes_in_actuator_space() {
    let machine = "[motion control]\narm_solution = morgan\nz_axis_max_speed = 60000\n[actuator]\n\
alpha.steps_per_mm = 80\nbeta.steps_per_mm = 80\ngamma.steps_per_mm = 80\n";
    let endstops =
        ENDSTOPS.replace("common.debounce_ms = 0\n", "common.debounce_ms = 0\ncommon.scara_homing = true\n");
    let (mut rig, _) = board_text(&format!("{machine}{endstops}"));
    switches(&mut rig, 12.0, 7.0, 5.0);
    let reply = rig.run_line("G28");
    assert_eq!(reply, "ok\n");
    let b = rig.board.borrow();
    let es = b.modules.endstops.as_ref().expect("endstops");
    assert!(es.is_homed() && !es.is_homing(), "not homed");
    assert!(b.warned.is_empty(), "{:?}", b.warned);
    let pos = b.machine_xyz();
    // X Y at their homing positions (0, 0) through IK/FK; Z homed to 100 then backed off its 1 mm limit retract.
    assert!(pos[0].abs() < 1e-2 && pos[1].abs() < 1e-2, "{pos:?}");
    assert!((pos[2] - 99.0).abs() < 1e-3, "{pos:?}");
}

#[test]
fn secondary_motor_tracks_then_homes_independently() {
    let (mut rig, _) = board(&format!(
        "delta.slaved_to = alpha\n{ENDSTOPS}aux.enable = true\naux.axis = A\naux.pin = PF4\n"
    ));
    {
        let mut b = rig.board.borrow_mut();
        assert_eq!(b.motion.axis_count(), 3);
        for slot in [0, 3] {
            b.io.channel.axes[slot] = Some(crate::channel::AxisCounter::default());
        }
    }
    let switch = pin("PF4");
    rig.model(move |b| vec![(switch, b.io.channel.axes[3].as_ref().unwrap().position <= -8)]);
    assert_eq!(rig.run_line("G28.3 X0"), "ok\n");
    assert_eq!(rig.run_line("G1 X1 F300"), "ok\n");
    rig.run_line("M400");
    let position =
        |rig: &Rig, slot: usize| rig.board.borrow().io.channel.axes[slot].as_ref().unwrap().position;
    assert_eq!((position(&rig, 0), position(&rig, 3)), (80, 80));
    let text = rig.run_line("G28.7 X0");
    assert!(text.contains("moved 88 steps, 1.1000 mm"), "{text}");
    assert_eq!((position(&rig, 0), position(&rig, 3)), (80, 80));
    rig.run_line("M666 X0.25");
    let text = rig.run_line("G28.7 X1");
    assert!(text.contains("adjusted 20 steps, 0.2500 mm"), "{text}");
    assert_eq!((position(&rig, 0), position(&rig, 3)), (80, 12));
}
