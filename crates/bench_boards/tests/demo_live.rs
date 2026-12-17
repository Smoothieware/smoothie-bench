//! The read-only `/demo` volume with the real firmware: listing, on-demand generation, sharing between boards,
//! read-only enforcement and no leak into the SD folder. Ignored by default (needs the real firmware).
//! The firmware comes from `BENCH_FIRMWARE`, else `/data/smoothie-bench-demo/smoothie-bench-firmware`, else `out/firmware`.
#![allow(unsafe_code)]
use bench_boards::harness::{port_owner, FleetRunner};
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

fn firmware() -> String {
    std::env::var("BENCH_FIRMWARE").unwrap_or_else(|_| {
        let scratch = "/data/smoothie-bench-demo/smoothie-bench-firmware";
        if std::path::Path::new(scratch).exists() {
            scratch.into()
        } else {
            format!("{}/../../out/firmware/smoothie-bench-firmware", env!("CARGO_MANIFEST_DIR"))
        }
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

#[test]
#[ignore = "needs the real firmware"]
fn demo_volume_lists_generates_and_is_read_only() {
    let root = std::env::temp_dir().join(format!("sb-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    for k in 0..2 {
        let sd = root.join(format!("board{k}")).join("sd");
        std::fs::create_dir_all(&sd).unwrap();
        std::fs::set_permissions(root.join(format!("board{k}")), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&sd, std::fs::Permissions::from_mode(0o700)).unwrap();
        bench_config::first_boot::first_boot(&sd, bench_config::first_boot::Template::Minimal).unwrap();
    }
    let mut fleet =
        FleetRunner::start(&firmware(), root.to_str().unwrap(), 2, free_base(2), 3, Duration::from_mins(10))
            .unwrap_or_else(|e| panic!("start failed: {e}"));
    assert!(fleet.wait_http_all(Duration::from_mins(1)), "boards did not answer:\n{}", fleet.describe());

    let file = "/demo/gcode/3/center/contour/aluminum-6061-block-100-x-100-x-20.nc";
    let top = fleet.ws_commands(0, &["ls /demo/gcode"]);
    println!("{top}");
    assert!(top.contains("10"), "listing lacks 10:\n{top}");
    let diameters = std::fs::read_dir(root.join("demo/gcode")).expect("diameters listed").count();
    assert_eq!(diameters, 4);
    // Longer listings overflow the test's console reader, so deeper levels are checked in the shared cache folder.
    println!("{}", fleet.ws_commands(0, &["ls /demo/gcode/3/center"]));
    println!("{}", fleet.ws_commands(0, &["ls /demo/gcode/3/center/contour"]));
    let operations = std::fs::read_dir(root.join("demo/gcode/3/center")).expect("operations listed").count();
    assert!(operations >= 12, "{operations} operations");
    let stocks = std::fs::read_dir(root.join("demo/gcode/3/center/contour")).expect("stocks listed").count();
    assert!(stocks >= 60, "{stocks} stocks");

    let cat = fleet.ws_commands(0, &[&format!("cat {file}")]);
    println!("{cat}");
    assert!(cat.contains("smoothie-bench demo G-code"), "cat:\n{cat}");

    let cached = root.join("demo/gcode/3/center/contour/aluminum-6061-block-100-x-100-x-20.nc");
    let (size, stamp) = {
        let m = std::fs::metadata(&cached).expect("file is in the shared cache");
        (m.len(), m.modified().unwrap())
    };
    assert!(size > 200);
    let text = std::fs::read_to_string(&cached).unwrap();
    assert!(text.contains("G21") && text.contains("G90") && text.trim_end().ends_with("G0 X0 Y0"), "{}", &text[..text.len().min(400)]);
    // The second board reads the same file; it is a cache hit.
    let cat1 = fleet.ws_commands(1, &[&format!("cat {file}")]);
    assert!(cat1.contains("smoothie-bench demo G-code"), "board 1:\n{cat1}");
    assert_eq!(std::fs::metadata(&cached).unwrap().modified().unwrap(), stamp);

    // A demo file plays like any file on the card: the firmware accepts it and starts the job.
    let played = fleet.ws_commands(0, &[&format!("play {file}")]);
    println!("play: {played}");
    assert!(!played.contains("Could not open") && !played.to_lowercase().contains("error"), "play failed:\n{played}");
    std::thread::sleep(Duration::from_secs(2));
    let progress = fleet.ws_commands(0, &["progress"]);
    println!("progress: {progress}");
    // Read only, and nothing leaks into the SD folder.
    let writes = fleet.ws_commands(0, &["mkdir /demo/x", "rm /demo/gcode/3/center/contour/aluminum-6061-block-100-x-100-x-20.nc", "ls /demo/gcode/3/center/contour/nothing"]);
    println!("{writes}");
    assert!(cached.exists());
    assert!(!root.join("board0/sd/demo").exists() && !root.join("board1/sd/demo").exists());
    assert!(!root.join("demo/x").exists());
    fleet.stop();
    drop(fleet);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "needs the real firmware"]
fn board_smoke_boards_have_the_demo_volume() {
    let root = std::env::temp_dir().join(format!("sb-demo-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    let sd = root.join("board0").join("sd");
    std::fs::create_dir_all(&sd).unwrap();
    std::fs::set_permissions(root.join("board0"), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(&sd, std::fs::Permissions::from_mode(0o700)).unwrap();
    bench_config::first_boot::first_boot(&sd, bench_config::first_boot::Template::Minimal).unwrap();
    let base = free_base(1);
    let report =
        bench_boards::smoke::smoke_one_board(&firmware(), root.to_str().unwrap(), base, base + 1, Duration::from_mins(1))
            .unwrap_or_else(|e| panic!("smoke failed: {e}"));
    println!("{report:?}");
    assert!(report.status_line.is_some(), "no HTTP answer: {report:?}");
    assert!(report.demo.contains("10") && report.demo.contains("Dir(s)"), "no /demo listing: {:?}", report.demo);
    let _ = std::fs::remove_dir_all(&root);
}
