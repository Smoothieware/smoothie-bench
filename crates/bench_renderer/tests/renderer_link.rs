//! Renderer supervision (plan 13 AB-14/AB-15): handshake, build-id refusal, kill and restart, crash loop, shutdown.
#![allow(unsafe_code)]
use bench_server::supervise::{RendererState, RendererSupervisor};
use std::time::{Duration, Instant};

fn renderer() -> String {
    env!("CARGO_BIN_EXE_smoothie-bench-render").to_string()
}

fn have_renderer() -> bool {
    std::path::Path::new(&renderer()).exists()
}

#[test]
fn camera_renderer_hello_handshake_and_orderly_shutdown() {
    assert!(have_renderer(), "build the renderer first: {}", renderer());
    let mut sup = RendererSupervisor::start(&renderer(), &[], 3, Duration::from_mins(1), 5000).unwrap();
    assert!(matches!(sup.state, RendererState::Ready(pid) if Some(pid) == sup.pid()));
    assert!(sup.shutdown(2000), "renderer must answer Shutdown with Exiting");
    assert_eq!(sup.state, RendererState::Stopped);
}

#[test]
fn camera_renderer_build_id_mismatch_is_refused() {
    assert!(have_renderer());
    let sup = RendererSupervisor::start(
        &renderer(),
        &[("BENCH_TEST_BUILD_ID", "smoothie-bench 9.9.9")],
        3,
        Duration::from_mins(1),
        5000,
    )
    .unwrap();
    assert_eq!(sup.state, RendererState::BuildMismatch);
    assert!(sup.pid().is_none());
}

#[test]
fn camera_renderer_killed_worker_restarts_then_exhausts_budget() {
    assert!(have_renderer());
    let mut sup = RendererSupervisor::start(&renderer(), &[], 5, Duration::from_mins(1), 5000).unwrap();
    for expected_starts in 2..=6 {
        let pid = sup.pid().unwrap();
        // SAFETY: signalling our own child.
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        let deadline = Instant::now() + Duration::from_secs(8);
        while *sup.check(5000) != RendererState::Starting {
            assert!(Instant::now() < deadline, "restart was not scheduled");
            std::thread::sleep(Duration::from_millis(10));
        }
        let scheduled = Instant::now();
        while !matches!(sup.check(5000), RendererState::Ready(_)) {
            assert!(Instant::now() < deadline, "restart {expected_starts} timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
        let backoff = 500 << (expected_starts - 2).min(2);
        assert!(scheduled.elapsed() >= Duration::from_millis(backoff - 20));
        assert_eq!(sup.starts, expected_starts);
        assert_ne!(sup.pid().unwrap(), pid);
    }
    let pid = sup.pid().unwrap();
    // SAFETY: signalling our own child.
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    // Tearing a GPU process down can take a while; the verdict is due as soon as its exit shows.
    let deadline = Instant::now() + Duration::from_secs(8);
    while matches!(sup.check(5000), RendererState::Ready(_)) {
        assert!(Instant::now() < deadline, "the last kill was not noticed");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(*sup.check(5000), RendererState::Unavailable("server.render_unavailable"));
    assert_eq!(sup.starts, 6, "no start after the crash loop verdict");
}
