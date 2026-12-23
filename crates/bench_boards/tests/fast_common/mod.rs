//! Shared by the fast board live tests (`fast_live.rs`, `fast_bench.rs`): boots one board in either emulation
//! through `FleetRunner::start_boards`, streams a program over its WebSocket console, grants time until it is
//! done, and measures it (wall time, simulated time, board CPU time, records and wire bytes).
#![allow(dead_code)]

use crate::live::{declarations, firmware, free_base, last_state};
use bench_boards::harness::{BoardSlot, FleetRunner};
use bench_ingest::{rawrec, sbrec};
use bench_types::firmware::BoardEmulation;
use bench_wire::{moves, record_kind, Record};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// CPU time (user + system, all threads) of process `pid` so far, from `/proc/<pid>/stat` (10 ms resolution).
pub fn cpu_time(pid: i32) -> Duration {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return Duration::ZERO };
    // Fields after the parenthesised command name: state is field 3, utime 14, stime 15.
    let after = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    let fields: Vec<&str> = after.split_whitespace().collect();
    let ticks = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok()).unwrap_or(0);
    // SAFETY: sysconf has no preconditions.
    #[allow(unsafe_code)]
    let hz = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap_or(100).max(1);
    Duration::from_millis((ticks(11) + ticks(12)) * 1000 / hz)
}

/// Starts board 0 of `root` in `emulation` on free ports; tries other ports when one was taken meanwhile.
pub fn start_one(
    executable: &str,
    root: &std::path::Path,
    emulation: BoardEmulation,
    salt: u64,
) -> FleetRunner {
    let mut last = String::new();
    for attempt in 0..5u64 {
        let mut slot = BoardSlot::numbered(0, free_base(salt.wrapping_add(attempt * 0x9e37)));
        slot.emulation = emulation;
        match FleetRunner::start_boards(
            executable,
            root.to_str().unwrap(),
            &[slot],
            3,
            Duration::from_mins(10),
        ) {
            Ok(fleet) => return fleet,
            Err(e) if e.contains("in use") => last = e,
            Err(e) => panic!("start {emulation:?}: {e}"),
        }
    }
    panic!("start {emulation:?}: {last}");
}

/// The fast board binary.
pub fn fastboard() -> String {
    std::env::var("BENCH_FASTBOARD").unwrap_or_else(|_| {
        // target/<profile>/deps/<test> -> target/<profile>/smoothie-bench-fastboard
        let exe = std::env::current_exe().expect("test path");
        let profile: PathBuf = exe.parent().and_then(|deps| deps.parent()).expect("profile folder").into();
        profile.join("smoothie-bench-fastboard").to_string_lossy().into_owned()
    })
}

/// One finished run: its record log, console answers and wall time.
pub struct Run {
    pub log: Vec<Record>,
    /// Index in `log` of the first record after boot.
    pub start: usize,
    pub answers: String,
    pub boot: Duration,
    pub program: Duration,
    /// Simulated time from the first program line to the last motion record.
    pub sim_us: u64,
    /// Board process CPU time during boot.
    pub cpu_boot: Duration,
    /// Board process CPU time from the first program line to the end.
    pub cpu_program: Duration,
    pub console: String,
}

/// A WebSocket console on `/command` that sends without waiting and collects every text frame.
pub struct Console {
    pub stream: std::net::TcpStream,
    pub raw: Vec<u8>,
    pub text: String,
}

impl Console {
    pub fn open(port: u16) -> Self {
        Self::open_path(port, "/command")
    }

    pub fn open_path(port: u16, path: &str) -> Self {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("console connects");
        stream
            .write_all(format!("GET {path} HTTP/1.1\r\nHost: smoothie\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").as_bytes())
            .unwrap();
        let mut raw = Vec::new();
        let mut buffer = [0u8; 4096];
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buffer).expect("handshake");
            assert!(n > 0, "console closed during the handshake");
            raw.extend_from_slice(&buffer[..n]);
        }
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(raw.starts_with(b"HTTP/1.1 101"), "{}", String::from_utf8_lossy(&raw));
        stream.set_nonblocking(true).unwrap();
        Self { stream, raw: raw[split..].to_vec(), text: String::new() }
    }

    pub fn send(&mut self, lines: &[&str]) {
        self.try_send(lines).expect("console write");
    }

    /// `send` that reports a closed connection (a board that exited) instead of panicking.
    pub fn try_send(&mut self, lines: &[&str]) -> std::io::Result<()> {
        for line in lines {
            self.send_frame(1, format!("{line}\n").as_bytes())?;
        }
        Ok(())
    }

    pub fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        assert!(payload.len() <= 125);
        self.stream.set_nonblocking(false)?;
        let mut frame = vec![0x80 | opcode, 0x80 | u8::try_from(payload.len()).unwrap(), 1, 2, 3, 4];
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ [1u8, 2, 3, 4][i % 4]));
        self.stream.write_all(&frame)?;
        self.stream.set_nonblocking(true)
    }

    /// Reads what arrived and appends complete text frames to `text`.
    pub fn read(&mut self) {
        use std::io::Read;
        let mut buffer = [0u8; 16384];
        while let Ok(n) = self.stream.read(&mut buffer) {
            if n == 0 {
                break;
            }
            self.raw.extend_from_slice(&buffer[..n]);
        }
        loop {
            if self.raw.len() < 2 {
                return;
            }
            let (mut len, mut at) = (usize::from(self.raw[1] & 0x7f), 2);
            if len == 126 {
                if self.raw.len() < 4 {
                    return;
                }
                len = usize::from(u16::from_be_bytes([self.raw[2], self.raw[3]]));
                at = 4;
            } else if len == 127 {
                if self.raw.len() < 10 {
                    return;
                }
                len = usize::try_from(u64::from_be_bytes(self.raw[2..10].try_into().unwrap())).unwrap();
                at = 10;
            }
            if self.raw.len() < at + len {
                return;
            }
            if self.raw[0] & 0x0f == 1 {
                self.text.push_str(&String::from_utf8_lossy(&self.raw[at..at + len]));
            }
            self.raw.drain(..at + len);
        }
    }
}

/// Boots board 0 of `root` with `emulation`, streams `program` over the WebSocket console, grants time until
/// the answers contain `done` and the board has been quiet for `quiet_us` after its last motion record, and stops
/// it.
pub fn run(
    emulation: BoardEmulation,
    root: &std::path::Path,
    program: &[&str],
    done: &str,
    salt: u64,
    quiet_us: u64,
) -> Run {
    run_observed(emulation, root, program, done, salt, quiet_us, Trial::Motion)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trial {
    Motion,
    ObserveRefusal,
    ReleaseInvertedKill,
}

/// A refusal is an observable terminal response only in a dedicated negative trial.
/// Other programs still have to produce motion.
pub fn run_observed(
    emulation: BoardEmulation,
    root: &std::path::Path,
    program: &[&str],
    done: &str,
    salt: u64,
    quiet_us: u64,
    trial: Trial,
) -> Run {
    let executable = match emulation {
        BoardEmulation::Exact => firmware(),
        BoardEmulation::Fast => fastboard(),
    };
    assert!(std::path::Path::new(&executable).exists(), "missing {executable}");
    let started = Instant::now();
    let mut fleet = start_one(&executable, root, emulation, salt);
    fleet.channels[0].keep = true;
    let deadline = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(200)) {
        assert!(Instant::now() < deadline, "{emulation:?} never answered HTTP; {}", fleet.describe());
        fleet.follow(200_000, 20);
    }
    for _ in 0..50 {
        let declared = declarations(&fleet.channels[0].log);
        if declared.lines().any(|l| l.starts_with("A ")) {
            break;
        }
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 50);
    }
    if trial == Trial::ReleaseInvertedKill {
        let ch = &mut fleet.channels[0];
        let pin = crate::live::pin_number(&declarations(&ch.log), "PJ8");
        let now = ch.seen.max_time_us;
        ch.override_input(pin, bench_wire::request::InputLevel::Low, now);
        while fleet.channels[0].seen.max_time_us < now + 600_000 {
            assert!(Instant::now() < deadline, "kill release not sampled");
            fleet.follow(20_000, 5);
        }
    }
    let boot = started.elapsed();
    let start = fleet.channels[0].log.len();
    let sim_start = fleet.channels[0].seen.max_time_us;
    let cpu_boot = cpu_time(fleet.processes.pid(0));
    let begin = Instant::now();
    // Every line at once, like a host streaming a file; then grant time as fast as the board takes it, reading
    // answers, until `done` is in them and no motion record arrived for `quiet_us` (three wall minutes at most).
    let mut console = Console::open(fleet.ws[0]);
    console.send(program);
    let motion = |f: &FleetRunner| {
        let k = &f.channels[0].seen.kinds;
        k[usize::from(record_kind::STEP)] + k[usize::from(record_kind::MOVE)]
    };
    let mut seen = motion(&fleet);
    let mut last = fleet.channels[0].seen.max_time_us;
    let mut complete = false;
    let end = Instant::now() + Duration::from_mins(3);
    while Instant::now() < end {
        fleet.follow(200_000, 2);
        console.read();
        let now = fleet.channels[0].seen.max_time_us;
        if motion(&fleet) != seen {
            seen = motion(&fleet);
            last = now;
        }
        let refused = trial != Trial::Motion
            && console
                .text
                .lines()
                .any(|line| matches!(line, "!!" | "error:Alarm lock" | "Error: Must be homed before moving"));
        if console.text.contains(done) && (seen > 0 || refused) && now.saturating_sub(last) > quiet_us {
            complete = true;
            break;
        }
    }
    let program_time = begin.elapsed();
    let cpu_program = cpu_time(fleet.processes.pid(0)).saturating_sub(cpu_boot);
    let sim_us = last.saturating_sub(sim_start);
    let answers = console.text;
    // A last full state after the program.
    fleet.channels[0].request_hello();
    fleet.follow(50_000, 50);
    let console = fleet.outputs[0].lines().join("\n");
    let log = std::mem::take(&mut fleet.channels[0].log);
    assert!(fleet.stop(), "clean stop of {emulation:?}");
    assert!(complete, "{emulation:?} timed out before completion: {answers}");
    Run { log, start, answers, boot, program: program_time, sim_us, console, cpu_boot, cpu_program }
}

/// Net steps per actuator slot from the motion records of `log` (steps and fast-board move pieces).
pub fn net_steps(log: &[Record]) -> [i64; 6] {
    let mut net = [0i64; 6];
    for r in log {
        if r.kind == record_kind::MOVE {
            let piece = moves::decode(r.index, &r.payload).expect("a valid move record");
            for (n, d) in net.iter_mut().zip(piece.deltas) {
                *n += i64::from(d);
            }
        }
    }
    net
}

/// Boot records before the program (`Hello`, declarations, last full state) and everything after it, without
/// `Pace`, as a zstd `.sbrec` (the `face_pocket_live.rs` fixture layout).
pub fn recording(log: &[Record], start: usize, machine: &str, note: &str) -> Vec<u8> {
    let mut kept: Vec<&Record> = log[..start]
        .iter()
        .filter(|r| r.kind == record_kind::HELLO || r.kind == record_kind::DECLARE)
        .collect();
    if let Some(state) = log[..start].iter().rev().find(|r| r.kind == record_kind::STATE) {
        kept.push(state);
    }
    kept.extend(log[start..].iter().filter(|r| r.kind != record_kind::PACE));
    let mut raw = Vec::new();
    for r in kept {
        let mut one = Vec::new();
        bench_wire::put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
        raw.extend_from_slice(&u32::try_from(one.len()).unwrap().to_le_bytes());
        raw.extend_from_slice(&one);
    }
    let meta = sbrec::Meta {
        bench_version: env!("CARGO_PKG_VERSION").into(),
        machine_id: machine.into(),
        note: note.into(),
        ..Default::default()
    };
    let converted = rawrec::convert(&raw, Vec::new(), &meta).expect("convert");
    sbrec::parse(&converted).expect("the converted recording parses");
    sbrec::compress(&converted, 19).expect("zstd")
}

/// Records of each kind in `log` (index = kind).
pub fn kinds(log: &[Record]) -> [u32; 32] {
    let mut c = [0; 32];
    for r in log {
        c[usize::from(r.kind) & 31] += 1;
    }
    c
}

/// Simulated time `(first motion start, last motion end)` of the records after `start`: step pulses at their
/// time, moves from their start to start + duration.
pub fn motion_span(log: &[Record], start: usize) -> (u64, u64) {
    let mut span = (u64::MAX, 0);
    for r in &log[start.min(log.len())..] {
        let end = match r.kind {
            record_kind::STEP => r.time_us,
            record_kind::MOVE => {
                let piece = moves::decode(r.index, &r.payload).expect("a valid move record");
                r.time_us + u64::from(piece.duration_us)
            }
            _ => continue,
        };
        span = (span.0.min(r.time_us), span.1.max(end));
    }
    span
}

/// Bytes the records of `log` take on the wire (header + payload).
pub fn wire_bytes(log: &[Record]) -> usize {
    log.iter()
        .map(|r| {
            let mut one = Vec::new();
            bench_wire::put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
            one.len()
        })
        .sum()
}

pub fn report(name: &str, emulation: BoardEmulation, run: &Run) {
    let k = kinds(&run.log);
    println!(
        "BENCH {name} {} boot_ms={} boot_cpu_ms={} program_ms={} program_cpu_ms={} sim_ms={} motion_ms={:.1} records={} wire_bytes={} step_records={} move_records={} state_records={}",
        emulation.as_str(),
        run.boot.as_millis(),
        run.cpu_boot.as_millis(),
        run.program.as_millis(),
        run.cpu_program.as_millis(),
        run.sim_us / 1000,
        {
            let (a, b) = motion_span(&run.log, run.start);
            b.saturating_sub(a) as f64 / 1000.0
        },
        run.log.len(),
        wire_bytes(&run.log),
        k[usize::from(record_kind::STEP)],
        k[usize::from(record_kind::MOVE)],
        k[usize::from(record_kind::STATE)],
    );
    // Where the simulated time went: from the program's first record to the first motion and to the last.
    let origin = run.log.get(run.start).map_or(0, |r| r.time_us);
    let (first, last) = motion_span(&run.log, run.start);
    println!(
        "BENCH {name} {} motion_start_ms={:.1} motion_end_ms={:.1}",
        emulation.as_str(),
        first.saturating_sub(origin) as f64 / 1000.0,
        last.saturating_sub(origin) as f64 / 1000.0
    );
}

/// The final per-axis totals `(axis, position, up, down)` of `log`.
pub fn totals(log: &[Record]) -> Vec<(u8, i64, u64, u64)> {
    let state = last_state(log).expect("a full state after the program");
    state.axes.iter().filter(|a| a.axis < 3).map(|a| (a.axis, a.position, a.up, a.down)).collect()
}

/// Lines of `answers` that carry a value worth comparing (positions, states), without timing-dependent text.
pub fn comparable(answers: &str) -> Vec<String> {
    answers
        .lines()
        .map(str::trim)
        .filter(|l| {
            l.starts_with("ok C:") || l.starts_with("[GC:") || l.starts_with('[') || l.starts_with("C:")
        })
        .map(str::to_owned)
        .collect()
}
