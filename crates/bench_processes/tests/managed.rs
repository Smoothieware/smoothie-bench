//! AB-15 crash-policy tests using small shell children.
use bench_processes::managed::{Health, ManagedProcess};
use std::time::Duration;

fn sh(script: &str) -> Vec<String> {
    vec!["-c".into(), script.into()]
}

fn wait_for_exit(p: &mut ManagedProcess) -> Health {
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(20));
        let h = p.check();
        if h != Health::Running {
            return h;
        }
    }
    Health::Running
}

#[test]
fn healthy_child_stays_running_and_stops() {
    let mut p = ManagedProcess::start("/bin/sh", &sh("sleep 30"), 3, Duration::from_mins(10)).unwrap();
    assert_eq!(p.check(), Health::Running);
    p.stop();
    assert_eq!(p.check(), Health::CrashLoop("board.simulator_crash_loop"));
}

#[test]
fn three_restarts_then_crash_loop() {
    let mut p = ManagedProcess::start("/bin/sh", &sh("exit 1"), 3, Duration::from_mins(10)).unwrap();
    for _ in 0..3 {
        assert_eq!(wait_for_exit(&mut p), Health::Restarted);
    }
    assert_eq!(wait_for_exit(&mut p), Health::CrashLoop("board.simulator_crash_loop"));
}

#[test]
fn window_slides() {
    let mut p = ManagedProcess::start("/bin/sh", &sh("exit 1"), 1, Duration::from_millis(150)).unwrap();
    assert_eq!(wait_for_exit(&mut p), Health::Restarted);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(wait_for_exit(&mut p), Health::Restarted, "the old crash left the window");
    p.stop();
}

#[test]
fn missing_binary_is_an_error() {
    assert!(ManagedProcess::start("/nonexistent/bench-nothing", &[], 3, Duration::from_secs(1)).is_err());
}
