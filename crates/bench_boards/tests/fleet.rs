//! AB-16 fleet scenarios with the real firmware. Ignored by default: run with `-- --ignored --test-threads=1`.
//! Files served over HTTP live in `<sd>/www/` (the firmware's web root).
//! The firmware comes from `BENCH_FIRMWARE` or `out/firmware/smoothie-bench-firmware`.
#![allow(unsafe_code)]
use bench_boards::harness::{port_owner, BoardHealth, FleetRunner};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn firmware() -> String {
    std::env::var("BENCH_FIRMWARE").unwrap_or_else(|_| {
        format!("{}/../../out/firmware/smoothie-bench-firmware", env!("CARGO_MANIFEST_DIR"))
    })
}

fn free_base(count: usize) -> u16 {
    let mut seed = u64::from(std::process::id()) ^ Instant::now().elapsed().as_nanos() as u64 ^ 0x9e37_79b9;
    loop {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let base = 20_000 + ((seed >> 33) % 30_000) as u16;
        if (0..2 * count as u16).all(|i| port_owner(base + i).is_none()) {
            return base;
        }
    }
}

fn root(name: &str, count: usize, config: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("sb-fleet-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    for k in 0..count {
        let sd = root.join(format!("board{k}")).join("sd");
        std::fs::create_dir_all(&sd).unwrap();
        std::fs::set_permissions(root.join(format!("board{k}")), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        std::fs::set_permissions(&sd, std::fs::Permissions::from_mode(0o700)).unwrap();
        if config.is_empty() {
            bench_config::first_boot::first_boot(&sd, bench_config::first_boot::Template::Minimal).unwrap();
        } else {
            std::fs::write(sd.join("config.ini"), config).unwrap();
        }
        std::fs::create_dir_all(sd.join("www")).unwrap();
        std::fs::write(sd.join("www").join("index.html"), format!("board {k}")).unwrap();
    }
    root
}

fn start(name: &str, count: usize) -> (FleetRunner, PathBuf) {
    let root = root(name, count, "");
    let runner = FleetRunner::start(
        &firmware(),
        root.to_str().unwrap(),
        count,
        free_base(count),
        3,
        Duration::from_mins(10),
    )
    .unwrap_or_else(|e| panic!("start failed: {e}"));
    (runner, root)
}

fn wait(fleet: &mut FleetRunner, seconds: u64) {
    assert!(
        fleet.wait_http_all(Duration::from_secs(seconds)),
        "not every board answered:\n{}",
        fleet.describe()
    );
}

fn finish(mut runner: FleetRunner, root: &PathBuf) {
    runner.stop();
    drop(runner);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
#[ignore = "needs the real firmware"]
fn s01_fleet_start() {
    let (mut fleet, root) = start("s01", 10);
    wait(&mut fleet, 90);
    for k in 0..10 {
        let (status, body) = fleet.http_get(k, "/").unwrap();
        assert_eq!(status, 200, "board{k}");
        assert_eq!(String::from_utf8_lossy(&body), format!("board {k}"));
    }
    let answer = fleet.ws_commands(0, &["version"]);
    assert!(
        answer.to_lowercase().contains("version") || answer.to_lowercase().contains("smoothie"),
        "version answer: {answer:?}"
    );
    finish(fleet, &root);
}

#[test]
#[ignore = "needs the real firmware"]
fn s02_pairing() {
    let (mut fleet, root) = start("s02", 3);
    wait(&mut fleet, 60);
    std::fs::write(fleet.sd_dir(1).join("www").join("unique-file.txt"), "only on board 1").unwrap();
    let (status, body) = fleet.http_get(1, "/unique-file.txt").unwrap();
    assert_eq!((status, body.as_slice()), (200, b"only on board 1".as_slice()));
    for j in [0, 2] {
        assert_eq!(fleet.http_get(j, "/unique-file.txt").unwrap().0, 404, "board{j}");
    }
    finish(fleet, &root);
}

#[test]
#[ignore = "needs the real firmware"]
fn s03_restart_keeps_ports_and_sd() {
    let (mut fleet, root) = start("s03", 5);
    wait(&mut fleet, 60);
    let pids: Vec<i32> = (0..5).map(|k| fleet.pid(k)).collect();
    let ports = (fleet.http[3], fleet.ws[3]);
    fleet.restart(3).unwrap();
    let deadline = Instant::now() + Duration::from_mins(1);
    while Instant::now() < deadline && fleet.http_get(3, "/").is_none_or(|r| r.0 != 200) {
        fleet.pump(5_000_000, 20);
    }
    assert_eq!((fleet.http[3], fleet.ws[3]), ports);
    assert_eq!(fleet.http_get(3, "/").unwrap().1, b"board 3");
    for _ in 0..20 {
        fleet.pump(100_000, 20);
    }
    assert_eq!(fleet.channels[3].seen.hello.as_ref().map(|h| h.generation), Some(2));
    assert_ne!(fleet.pid(3), pids[3]);
    for k in [0, 1, 2, 4] {
        assert_eq!(fleet.pid(k), pids[k], "board{k} must be untouched");
        assert_eq!(fleet.logs[k].restarts, 0);
    }
    finish(fleet, &root);
}

#[test]
#[ignore = "needs the real firmware"]
fn s04_crash_restart() {
    let (mut fleet, root) = start("s04", 6);
    wait(&mut fleet, 60);
    let old = fleet.pid(5);
    fleet.signal(5, libc::SIGKILL);
    let start = Instant::now();
    let mut restarted = false;
    while start.elapsed() < Duration::from_secs(1) && !restarted {
        std::thread::sleep(Duration::from_millis(20));
        restarted = fleet.watch()[5] == BoardHealth::Restarted;
    }
    assert!(restarted, "board5 not restarted within 1 s");
    assert_eq!((fleet.logs[5].restarts, fleet.logs[5].last_exit.as_str()), (1, "signal 9"));
    assert_ne!(fleet.pid(5), old);
    finish(fleet, &root);
}

#[test]
fn s05_crash_loop() {
    let dir = std::env::temp_dir().join(format!("sb-fleet-s05-bin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("bench-fake-board-exit");
    std::fs::copy(env!("CARGO_BIN_EXE_bench-fake-board"), &exe).unwrap();
    let data = root("s05", 1, "");
    let mut fleet = FleetRunner::start(
        exe.to_str().unwrap(),
        data.to_str().unwrap(),
        1,
        free_base(1),
        3,
        Duration::from_mins(10),
    )
    .unwrap();
    let mut outcomes = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        let health = fleet.watch().remove(0);
        if health != BoardHealth::Running {
            outcomes.push(health.clone());
        }
        if matches!(health, BoardHealth::Failed(_)) {
            break;
        }
    }
    assert_eq!(outcomes.len(), 4, "{outcomes:?}");
    assert_eq!(outcomes[3], BoardHealth::Failed("board.crash_loop"));
    assert_eq!(fleet.logs[0].restarts, 3);
    finish(fleet, &data);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn s06_port_conflict() {
    let base = free_base(2);
    let held = std::net::TcpListener::bind(("127.0.0.1", base)).unwrap();
    let data = root("s06", 1, "");
    let error = FleetRunner::start(
        "/nonexistent/firmware",
        data.to_str().unwrap(),
        1,
        base,
        3,
        Duration::from_mins(1),
    )
    .err()
    .expect("must refuse");
    assert!(
        error.contains("board.port_in_use") && error.contains(&format!("pid {}", std::process::id())),
        "{error}"
    );
    drop(held);
    let _ = std::fs::remove_dir_all(&data);
}

/// Helper role for s07: runs a one-board fleet and waits to be killed.
#[test]
#[ignore = "helper role of s07"]
fn s07_helper() {
    let Ok(pid_file) = std::env::var("BENCH_FLEET_PIDFILE") else { return };
    let (fleet, _root) = start("s07h", 1);
    std::fs::write(pid_file, fleet.pid(0).to_string()).unwrap();
    std::thread::sleep(Duration::from_mins(5));
}

#[test]
#[ignore = "needs the real firmware"]
fn s07_custody() {
    let pid_file = std::env::temp_dir().join(format!("sb-fleet-s07-pid-{}", std::process::id()));
    let _ = std::fs::remove_file(&pid_file);
    let mut helper = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "s07_helper", "--ignored", "--nocapture"])
        .env("BENCH_FLEET_PIDFILE", &pid_file)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !pid_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(100));
    let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    // SAFETY: probe only.
    assert_eq!(unsafe { libc::kill(pid, 0) }, 0);
    helper.kill().unwrap();
    helper.wait().unwrap();
    let start = Instant::now();
    // SAFETY: probe only.
    while unsafe { libc::kill(pid, 0) } == 0 && start.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists(), "firmware survived the supervisor");
    let _ = std::fs::remove_file(&pid_file);
}

#[test]
#[ignore = "needs the real firmware"]
fn s09_loopback_only() {
    let (mut fleet, root) = start("s09", 4);
    wait(&mut fleet, 60);
    let ours: Vec<String> = fleet.http.iter().chain(&fleet.ws).map(|p| format!("{p:04X}")).collect();
    let table = std::fs::read_to_string("/proc/net/tcp").unwrap();
    let mut seen = 0;
    for line in table.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        let (addr, port) = cols[1].split_once(':').unwrap();
        if cols[3] == "0A" && ours.iter().any(|p| p == port) {
            assert_eq!(addr, "0100007F", "listener on port {port} is not loopback only");
            seen += 1;
        }
    }
    assert_eq!(seen, 8, "every fleet listener must be seen");
    finish(fleet, &root);
}

#[test]
#[ignore = "needs the real firmware"]
fn s10_pacing_freeze() {
    let (mut fleet, root) = start("s10", 1);
    wait(&mut fleet, 60);
    for _ in 0..10 {
        fleet.follow(1_000_000, 100);
    }
    assert!(fleet.channels[0].seen.max_time_us > 0, "time must advance while granted");
    // Stop granting: the board runs into its limit (at most the lead away) and then stays frozen, still answering HTTP.
    for _ in 0..40 {
        fleet.pump(0, 100);
    }
    let frozen_at = fleet.channels[0].seen.max_time_us;
    assert!(frozen_at <= fleet.granted_us(), "time ran past the grant");
    for _ in 0..20 {
        fleet.pump(0, 100);
        assert_eq!(fleet.http_get(0, "/").unwrap().0, 200);
    }
    assert_eq!(fleet.channels[0].seen.max_time_us, frozen_at, "time advanced without a grant");
    for _ in 0..30 {
        fleet.follow(2_000_000, 100);
    }
    assert!(fleet.channels[0].seen.max_time_us > frozen_at, "time did not resume after a new grant");
    finish(fleet, &root);
}

#[test]
fn s11_module_rejection() {
    let data = root("s11", 2, "[lathe]\nenable = true\nencoder_ppr = 0\n");
    let error =
        FleetRunner::start(&firmware(), data.to_str().unwrap(), 2, free_base(2), 3, Duration::from_mins(1))
            .err()
            .expect("must refuse");
    assert!(
        error.contains("board.unsupported_module") && error.contains("lathe") && error.contains("line 2"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
#[ignore = "needs the real firmware"]
fn s08_image_sd() {
    use bench_boards::sd_image::{SdImageOptions, SdImages};
    use std::os::fd::AsRawFd;
    let data = std::env::temp_dir().join(format!("sb-fleet-s08-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let board = data.join("board0");
    for dir in [&data, &board] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    // Initial card content: a bootable config and a web page, packed into the image the board will use.
    let seed = data.join("seed");
    std::fs::create_dir_all(seed.join("www")).unwrap();
    bench_config::first_boot::first_boot(&seed, bench_config::first_boot::Template::Minimal).unwrap();
    std::fs::write(seed.join("www").join("index.html"), "from image").unwrap();
    let image = board.join("card.img");
    bench_fat32::format_image(image.to_str().unwrap(), 64 * 1024 * 1024).unwrap();
    let seed_dir = std::fs::File::open(&seed).unwrap();
    bench_fat32::write_tree(image.to_str().unwrap(), seed_dir.as_raw_fd()).unwrap();
    std::fs::create_dir_all(board.join("sd")).unwrap();
    std::fs::set_permissions(board.join("sd"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut events = Vec::new();
    let mut images = SdImages::prepare(
        data.to_str().unwrap(),
        &[0],
        &SdImageOptions { name: "card.img".into(), size_bytes: 64 * 1024 * 1024 },
        &mut events,
    )
    .unwrap_or_else(|e| panic!("prepare: {e}"));
    assert!(events.iter().any(|e| e.action == "loaded" && e.error == 0), "{events:?}");
    let mut fleet =
        FleetRunner::start(&firmware(), data.to_str().unwrap(), 1, free_base(1), 3, Duration::from_mins(10))
            .unwrap_or_else(|e| panic!("start: {e}"));
    wait(&mut fleet, 60);
    assert_eq!(fleet.http_get(0, "/").unwrap().1, b"from image");
    // The firmware writes to its card: M500 saves the configuration override.
    let answer = fleet.ws_commands(0, &["M500"]);
    assert!(
        fleet.sd_dir(0).join("config-override").exists(),
        "firmware wrote nothing; console said {answer:?}"
    );
    let mut synced = Vec::new();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        synced = images.sync_changed();
        if synced.iter().any(|e| e.action == "synced" && e.error == 0) {
            break;
        }
    }
    assert!(synced.iter().any(|e| e.action == "synced" && e.error == 0), "no write-back: {synced:?}");
    assert!(fleet.stop(), "clean stop");
    drop(fleet);
    let last = images.sync_final();
    assert!(last.iter().all(|e| e.error == 0), "{last:?}");
    assert_eq!(std::fs::read_to_string(board.join("sd.image-state")).unwrap().trim(), "synced");
    // Extract the image into an empty folder and compare with the working copy.
    let out = data.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let out_dir = std::fs::File::open(&out).unwrap();
    bench_fat32::extract_image(image.to_str().unwrap(), out_dir.as_raw_fd()).unwrap();
    for name in ["config.ini", "config-override", "www/index.html"] {
        assert_eq!(
            std::fs::read(out.join(name)).unwrap_or_else(|e| panic!("{name} missing from the image: {e}")),
            std::fs::read(board.join("sd").join(name)).unwrap(),
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
#[ignore = "needs the real firmware"]
fn s12_console_capture_and_diagnostics() {
    let (mut fleet, root) = start("s12", 1);
    wait(&mut fleet, 60);
    for _ in 0..10 {
        fleet.pump(100_000, 20);
    }
    let lines = fleet.outputs[0].lines();
    assert!(!lines.is_empty(), "the firmware printed nothing on stdout or stderr");
    println!("CONSOLE {} lines, first: {:?}", lines.len(), lines.iter().take(5).collect::<Vec<_>>());
    println!(
        "WARNINGS {:?}",
        fleet.outputs[0].warnings().iter().map(|w| (&w.code, &w.message)).collect::<Vec<_>>()
    );
    for warning in fleet.outputs[0].warnings() {
        assert!(warning.code.starts_with("board."), "{warning:?}");
    }
    // The ring never exceeds 200 lines even after a restart.
    fleet.restart(0).unwrap();
    for _ in 0..40 {
        fleet.pump(100_000, 20);
    }
    assert!(fleet.outputs[0].lines().len() <= 200);
    finish(fleet, &root);
}
