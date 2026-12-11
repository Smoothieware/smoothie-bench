//! Shared helpers of the real-firmware tests that boot a card generated from a bundled machine definition
//! (plan 03 step 3.4): card layout, boot, console, record bookkeeping and the `FIXTURE`/`SUMMARY` output that
//! `capture.rs` also prints. Not a test target itself (`tests/live/mod.rs`).
#![allow(dead_code)]
use bench_boards::harness::{port_owner, FleetRunner};
use bench_config::machine_template;
use bench_config::smoothie::generate::{generate_config, generate_simulation_ini};
use bench_config::MachineDefinition;
use bench_types::BoardId;
use bench_wire::state::{decode_state, FullState};
use bench_wire::{put_record, record_kind, Record};
use std::fmt::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The staged firmware binary (`BENCH_FIRMWARE` overrides).
pub fn firmware() -> String {
    std::env::var("BENCH_FIRMWARE").unwrap_or_else(|_| {
        format!("{}/../../out/firmware/smoothie-bench-firmware", env!("CARGO_MANIFEST_DIR"))
    })
}

/// A free pair of ports from a seeded walk over 20000..50000.
pub fn free_base(salt: u64) -> u16 {
    let mut seed = u64::from(std::process::id()) ^ salt;
    loop {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let base = 20_000 + u16::try_from((seed >> 33) % 30_000).unwrap_or(0);
        if (0..2).all(|i| port_owner(base + i).is_none()) {
            return base;
        }
    }
}

/// A bundled machine definition.
pub fn definition(template: &str) -> MachineDefinition {
    machine_template(template).unwrap_or_else(|| panic!("template {template}")).definition().unwrap()
}

/// The card files the bench writes for board 0 of `def`: `config.ini` (passed through `edit`) and, when the
/// machine has heaters, `simulation.ini`.
pub fn generated_card(def: &MachineDefinition, edit: &dyn Fn(String) -> String) -> Vec<(String, String)> {
    let board = BoardId::from_index(0);
    let config = generate_config(def, &board).unwrap_or_else(|e| panic!("generate: {e:?}"));
    let mut files = vec![("config.ini".to_owned(), edit(config))];
    if let Some(sim) = generate_simulation_ini(def, &board) {
        files.push(("simulation.ini".to_owned(), sim));
    }
    files
}

/// Writes a one-board fleet root (owner-only folders, `sd/www`) holding `files`; returns the root.
pub fn card_root(name: &str, files: &[(String, String)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("sb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sd = root.join("board0").join("sd");
    std::fs::create_dir_all(sd.join("www")).unwrap();
    for dir in [&root, &root.join("board0"), &sd] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    for (path, content) in files {
        std::fs::write(sd.join(path), content).unwrap();
    }
    root
}

/// One booted board driven by the test itself (it grants time and reads the record channel).
pub struct Booted {
    pub fleet: FleetRunner,
    pub root: PathBuf,
    pub declared: String,
    pub console: String,
}

/// Boots board 0 from `root` and waits for HTTP and for its axis declarations; every record is kept.
pub fn boot(root: &Path, salt: u64) -> Booted {
    let mut fleet = FleetRunner::start(
        &firmware(),
        root.to_str().unwrap(),
        1,
        free_base(salt),
        3,
        Duration::from_mins(10),
    )
    .unwrap_or_else(|e| panic!("start: {e}"));
    fleet.channels[0].keep = true;
    let deadline = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(500)) {
        let mut console = String::new();
        for line in fleet.outputs[0].lines() {
            console.push_str(&line);
            console.push('\n');
        }
        assert!(
            Instant::now() < deadline,
            "board never answered HTTP; {}; console {console}",
            fleet.describe()
        );
        fleet.follow(200_000, 20);
    }
    let mut declared = declarations(&fleet.channels[0].log);
    for _ in 0..50 {
        if declared.contains("\nA ") || declared.starts_with("A ") {
            break;
        }
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 100);
        declared = declarations(&fleet.channels[0].log);
    }
    let console = fleet.outputs[0].lines().join("\n");
    Booted { fleet, root: root.to_path_buf(), declared, console }
}

/// Every `Declare` text of `log`, joined.
pub fn declarations(log: &[Record]) -> String {
    log.iter()
        .filter(|r| r.kind == record_kind::DECLARE)
        .map(|r| String::from_utf8_lossy(&r.payload).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The pin index the firmware declared for `name` (`N <index> <name> <dir>` lines).
pub fn pin_number(declared: &str, name: &str) -> u8 {
    declared
        .lines()
        .find_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 3 && f[0] == "N" && f[2] == name).then(|| f[1].parse::<u8>().unwrap())
        })
        .unwrap_or_else(|| panic!("pin {name} not declared in {declared:?}"))
}

/// Grants time until the board has been quiet for `quiet_us` (simulated) after its last step, or `max_sim_us`
/// passed since the call, or three wall minutes.
pub fn run_until_quiet(b: &mut Booted, max_sim_us: u64, quiet_us: u64) {
    run_until_quiet_within(b, max_sim_us, quiet_us, Duration::from_mins(3));
}

/// [`run_until_quiet`] with a wall-clock budget other than three minutes.
pub fn run_until_quiet_within(b: &mut Booted, max_sim_us: u64, quiet_us: u64, wall: Duration) {
    let started = b.fleet.channels[0].seen.max_time_us;
    let mut last_step = started;
    let mut steps_seen = 0;
    let end = Instant::now() + wall;
    while Instant::now() < end {
        b.fleet.follow(200_000, 20);
        let now = b.fleet.channels[0].seen.max_time_us;
        let steps = b.fleet.channels[0].seen.kinds[usize::from(record_kind::STEP)];
        if steps != steps_seen {
            steps_seen = steps;
            last_step = now;
        }
        if now.saturating_sub(started) > max_sim_us || (steps_seen > 0 && now - last_step > quiet_us) {
            break;
        }
    }
}

/// Stops the board and removes its root; returns the whole record log (indices stay valid).
pub fn finish(mut b: Booted) -> Vec<Record> {
    let log = std::mem::take(&mut b.fleet.channels[0].log);
    assert!(b.fleet.stop(), "clean stop");
    drop(b.fleet);
    let _ = std::fs::remove_dir_all(&b.root);
    log
}

/// The last full state of `log`.
pub fn last_state(log: &[Record]) -> Option<FullState> {
    log.iter()
        .rev()
        .find(|r| r.kind == record_kind::STATE)
        .and_then(|r| r.payload.get(2..).and_then(|body| decode_state(body, 2)))
}

/// Records per kind (low four bits of the kind).
pub fn counts(log: &[Record]) -> [u32; 16] {
    let mut c = [0; 16];
    for r in log {
        c[usize::from(r.kind) & 15] += 1;
    }
    c
}

/// Prints `log` as `FIXTURE <name> <hex>` (u32 little-endian length + record bytes per record) and a summary
/// line `SUMMARY <name> <json>`; the fixture must stay under 200 KB.
pub fn save(name: &str, log: &[Record]) {
    let mut raw = Vec::new();
    let mut steps = [0u64; 8];
    for r in log {
        let mut one = Vec::new();
        put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
        raw.extend_from_slice(&u32::try_from(one.len()).unwrap().to_le_bytes());
        raw.extend_from_slice(&one);
        if r.kind == record_kind::STEP {
            steps[usize::from(r.index) & 7] += 1;
        }
    }
    assert!(raw.len() < 200 * 1024, "{name}: {} bytes exceeds the 200 KB fixture limit", raw.len());
    let hex = raw.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    println!("FIXTURE {name} {hex}");
    let state = last_state(log).map(|s| format!("{:?}", s.axes)).unwrap_or_default();
    println!(
        "SUMMARY {name} {{\"records\": {:?}, \"steps_per_axis\": {steps:?}, \"final_axes\": \"{}\"}}",
        counts(log),
        state.replace('"', "'")
    );
}
