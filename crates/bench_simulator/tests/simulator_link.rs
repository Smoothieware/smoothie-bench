//! Simulator supervision (plan 13 AB-14): handshake, record-channel handoff, pace grants, SIGKILL recovery
//! without losing the board, crash loop, orderly shutdown. A socket pair stands in for the firmware.
#![allow(unsafe_code)]
use bench_server::simulators::{BoardLink, SimState, SimulatorSupervisor};
use bench_wire::bytes::put64;
use bench_wire::{parse_records, put_record, record_kind, ROUTE_BENCH};
use std::os::fd::RawFd;
use std::time::{Duration, Instant};

fn binary() -> String {
    env!("CARGO_BIN_EXE_smoothie-bench-sim").to_string()
}

/// `(main_end, firmware_end)` of a record channel.
fn record_pair() -> (RawFd, RawFd) {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array for two descriptors.
    assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
    (fds[0], fds[1])
}

fn send_pace(fd: RawFd, limit_us: u64) {
    let mut payload = Vec::new();
    put64(&mut payload, limit_us);
    payload.push(0);
    let mut batch = Vec::new();
    put_record(&mut batch, record_kind::PACE, 0, ROUTE_BENCH, limit_us, &payload);
    // SAFETY: valid buffer.
    assert!(unsafe { libc::send(fd, batch.as_ptr().cast(), batch.len(), 0) } > 0);
}

/// Waits up to `wait` for a bench-to-firmware PACE grant; returns its limit.
fn wait_grant(fd: RawFd, wait: Duration) -> Option<u64> {
    let end = Instant::now() + wait;
    let mut buf = vec![0u8; 4096];
    while Instant::now() < end {
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        if unsafe { libc::poll(&raw mut pfd, 1, 100) } <= 0 {
            continue;
        }
        // SAFETY: valid buffer.
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n <= 0 {
            return None;
        }
        for record in parse_records(&buf[..n as usize]).unwrap_or_default() {
            if record.kind == record_kind::PACE && record.payload.len() >= 8 {
                return Some(u64::from_le_bytes(record.payload[..8].try_into().unwrap()));
            }
        }
    }
    None
}

fn start(max_restarts: usize) -> (SimulatorSupervisor, RawFd) {
    start_in(max_restarts, "")
}

fn start_in(max_restarts: usize, data_dir: &str) -> (SimulatorSupervisor, RawFd) {
    let (main_end, firmware_end) = record_pair();
    let boards = vec![BoardLink {
        board_id: "board0".into(),
        generation: 1,
        fd: main_end,
        boot_errors: Vec::new(),
        recording_context: None,
    }];
    let sim =
        SimulatorSupervisor::start(&binary(), "m1", data_dir, boards, max_restarts, Duration::from_mins(1))
            .unwrap();
    (sim, firmware_end)
}

#[test]
fn shutdown_does_not_report_success_for_an_unwritable_journal() {
    // procfs cannot create a journals directory, regardless of the test user's privileges.
    let (mut sim, _firmware) = start_in(3, "/proc/self");
    assert!(!sim.shutdown(2000));
    assert_eq!(sim.state, SimState::Stopped);
}

#[test]
fn handoff_grants_and_orderly_shutdown() {
    let (mut sim, firmware) = start(3);
    assert!(matches!(sim.state, SimState::Ready(pid) if Some(pid) == sim.pid()));
    send_pace(firmware, 500_000);
    assert_eq!(wait_grant(firmware, Duration::from_secs(5)), Some(600_000));
    let end = Instant::now() + Duration::from_secs(5);
    while sim.board_times.first().is_none_or(|e| e.paced_limit_us != 600_000) && Instant::now() < end {
        sim.check();
        std::thread::sleep(Duration::from_millis(50));
    }
    let entry = &sim.board_times[0];
    assert_eq!((entry.board_id.as_str(), entry.board_generation), ("board0", 1));
    assert_eq!(entry.paced_limit_us, 600_000);
    let input = entry.input.as_ref().expect("reports real ingest counters");
    assert!(input.bytes > 0);
    assert!(input.events > 0);
    assert!(input.records > 0);
    assert!(entry.sampled_at_us > 0);
    assert!(sim.shutdown(2000), "simulator must answer Shutdown with Exiting");
    assert_eq!(sim.state, SimState::Stopped);
}

#[test]
fn killed_simulator_is_restarted_and_keeps_the_board() {
    let (mut sim, firmware) = start(3);
    send_pace(firmware, 100_000);
    assert_eq!(wait_grant(firmware, Duration::from_secs(5)), Some(200_000));
    let old = sim.pid().unwrap();
    // SAFETY: killing our own child.
    unsafe { libc::kill(old as i32, libc::SIGKILL) };
    let end = Instant::now() + Duration::from_secs(10);
    while sim.starts < 2 && Instant::now() < end {
        sim.check();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(sim.starts, 2);
    assert!(matches!(sim.state, SimState::Ready(pid) if pid != old));
    send_pace(firmware, 900_000);
    assert_eq!(wait_grant(firmware, Duration::from_secs(5)), Some(1_000_000));
    assert!(sim.shutdown(2000));
}

#[test]
fn crash_loop_marks_the_simulator_unavailable() {
    let (mut sim, _firmware) = start(1);
    for _ in 0..3 {
        if let Some(pid) = sim.pid() {
            // SAFETY: killing our own child.
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        let end = Instant::now() + Duration::from_secs(5);
        let before = sim.starts;
        while sim.starts == before && !matches!(sim.state, SimState::Unavailable(_)) && Instant::now() < end {
            sim.check();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert_eq!(sim.state, SimState::Unavailable("board.simulator_crash_loop"));
}
