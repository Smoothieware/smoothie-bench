//! AB-09 tests with `bench-fake-board`: descriptor plan, custody, stop and kill paths.
#![allow(unsafe_code)]
use bench_boards::child::{ChildProcess, ChildState};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

const FAKE: &str = env!("CARGO_BIN_EXE_bench-fake-board");

fn new_child() -> ChildProcess {
    ChildProcess::default()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sb-sup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn only_granted_descriptors_cross_exec() {
    let dir = scratch("fds");
    let out = dir.join("fds.txt");
    let a = std::fs::File::open("/dev/null").unwrap();
    let b = std::fs::File::open("/dev/null").unwrap();
    let hidden_file = std::fs::File::open("/dev/null").unwrap();
    // SAFETY: duplicating an open descriptor to a high number so it cannot collide with the child's own descriptors.
    let hidden = unsafe { libc::fcntl(hidden_file.as_raw_fd(), libc::F_DUPFD, 500) };
    assert!(hidden >= 500);
    let granted = [a.as_raw_fd(), b.as_raw_fd()];
    let mut child = new_child();
    assert_eq!(child.start(FAKE, &["fds".into(), out.to_str().unwrap().into()], &granted, None), 0);
    let (status, _) = child.wait_for(5000);
    assert_eq!(status.state, ChildState::Exited);
    let seen: Vec<i32> =
        std::fs::read_to_string(&out).unwrap().split(' ').map(|s| s.parse().unwrap()).collect();
    for fd in granted {
        assert!(seen.contains(&fd), "granted {fd} missing in {seen:?}");
    }
    assert!(!seen.contains(&hidden), "ungranted descriptor leaked: {seen:?}");
    // 0,1,2 plus the two grants plus the directory descriptor used to list /proc/self/fd.
    assert!(seen.len() <= 6, "unexpected descriptors: {seen:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn start_argument_errors() {
    let mut child = new_child();
    assert_eq!(child.start("relative/path", &[], &[], None), libc::EINVAL);
    assert_eq!(child.start(FAKE, &[], &[1], None), libc::EINVAL, "descriptors below 3 refused");
    assert_eq!(child.start(FAKE, &[], &[99_999], None), libc::EBADF);
}

#[test]
fn terminate_then_force_kill() {
    let mut polite = new_child();
    assert_eq!(polite.start(FAKE, &["sleep".into()], &[], None), 0);
    assert_eq!(polite.terminate(), 0);
    let (status, _) = polite.wait_for(3000);
    assert_ne!(status.state, ChildState::Running);

    let mut stubborn = new_child();
    assert_eq!(stubborn.start(FAKE, &["ignore-term".into()], &[], None), 0);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(stubborn.terminate(), 0);
    let (status, _) = stubborn.wait_for(500);
    assert_eq!(status.state, ChildState::Running, "SIGTERM is ignored");
    assert_eq!(stubborn.force_kill(), 0);
    let (status, _) = stubborn.wait_for(3000);
    assert_ne!(status.state, ChildState::Running);
}

#[test]
fn exit_code_is_reported() {
    let mut child = new_child();
    assert_eq!(child.start(FAKE, &["exit".into(), "7".into()], &[], None), 0);
    let status = child.wait();
    assert_eq!(status.state, ChildState::Exited);
    assert_eq!(status.exit_code, 7);
}

/// Helper role: runs in a re-executed copy of this test binary, starts a fake board and waits to be killed.
#[test]
fn custody_helper() {
    let Ok(pid_file) = std::env::var("BENCH_CUSTODY_PIDFILE") else { return };
    let mut child = new_child();
    assert_eq!(child.start(FAKE, &["sleep".into()], &[], None), 0);
    std::fs::write(&pid_file, child.pid().to_string()).unwrap();
    std::thread::sleep(Duration::from_mins(2));
}

#[test]
fn killing_the_supervisor_kills_the_board() {
    let dir = scratch("custody");
    let pid_file = dir.join("pid");
    let mut helper = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "custody_helper", "--nocapture"])
        .env("BENCH_CUSTODY_PIDFILE", &pid_file)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !pid_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(100));
    let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    // SAFETY: signal 0 only probes for existence.
    assert_eq!(unsafe { libc::kill(pid, 0) }, 0, "board is running");
    helper.kill().unwrap();
    helper.wait().unwrap();
    let start = Instant::now();
    // SAFETY: probe only.
    while unsafe { libc::kill(pid, 0) } == 0 && start.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: probe only; a zombie reparented to init is reaped quickly, so ESRCH is expected.
    let gone = unsafe { libc::kill(pid, 0) } != 0;
    assert!(gone, "board survived its supervisor");
    let _ = std::fs::remove_dir_all(&dir);
}
