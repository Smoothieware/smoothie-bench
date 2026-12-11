//! Plan 03 step 3.4 with the real firmware: cards generated from the bundled mill and CoreXY definitions boot,
//! the firmware facts the spec read from source are executed (input override polarity with and without `!`,
//! shared `M3`/`M5` switches, `S` as duty percent on `hwpwm`, `PWM1_2` allocation, extruder actuator, thermal
//! channels from the generated `simulation.ini`) and the `kin_cartesian`/`kin_corexy` fixtures are printed.
//! Ignored by default (needs the real firmware); run with `--ignored --nocapture`.
mod live;

use bench_boards::{child::ChildState, harness::FleetRunner};
use bench_wire::request::InputLevel;
use bench_wire::{record_kind, Record};
use live::{
    boot, card_root, counts, definition, finish, generated_card, last_state, pin_number, run_until_quiet,
    save,
};
use std::time::{Duration, Instant};

/// Console answers to `lines`, sent while the test keeps granting time (the console needs simulated time).
fn console(b: &mut live::Booted, lines: &[&str]) -> String {
    b.fleet.ws_commands(0, lines)
}

/// Error lines of a boot console, without the NTP client's (the test host has no name resolution).
fn boot_errors(console: &str) -> Vec<&str> {
    console.lines().filter(|l| l.to_lowercase().contains("error") && !l.contains("ntpclient")).collect()
}

/// The `name:<0|1>` value M119 printed for `name` (such as `x_min`).
fn m119_value(answer: &str, name: &str) -> Option<u8> {
    // The firmware prints the endstop names capitalized (`X_min:0`); match without case.
    let at = answer.to_ascii_lowercase().find(&format!("{}:", name.to_ascii_lowercase()))? + name.len() + 1;
    answer[at..].chars().next()?.to_digit(10).map(|d| u8::try_from(d).unwrap_or(9))
}

fn assert_simulation_rejected(name: &str, files: &[(String, String)], diagnostic: &str) {
    let root = card_root(name, files);
    let mut fleet = FleetRunner::start(
        &live::firmware(),
        root.to_str().unwrap(),
        1,
        live::free_base(0x6d12),
        0,
        Duration::from_secs(10),
    )
    .expect("spawn board with obsolete configuration");
    let deadline = Instant::now() + Duration::from_mins(1);
    let exit = loop {
        let process = fleet.processes.poll(0).process;
        if process.state != ChildState::Running {
            break process;
        }
        assert!(Instant::now() < deadline, "firmware did not reject the obsolete configuration");
        fleet.follow(100_000, 20);
    };
    fleet.outputs[0].drain();
    let stdout = fleet.outputs[0].lines().join("\n");
    drop(fleet);
    let _ = std::fs::remove_dir_all(root);
    assert_eq!(exit.state, ChildState::Exited, "{stdout}");
    assert_eq!(exit.exit_code, 78, "{stdout}");
    assert!(stdout.contains(diagnostic), "{stdout}");
}

#[test]
#[ignore = "needs the real firmware"]
fn removed_mechanical_model_and_input_release() {
    let def = definition("mill_3axis_300");
    let files = generated_card(&def, &|config| config);
    let mut obsolete_files = files.clone();
    obsolete_files.retain(|(name, _)| name != "simulation.ini");
    obsolete_files.push(("simulation.ini".into(), "[axis]\n".into()));
    assert_simulation_rejected(
        "removed-axis-model",
        &obsolete_files,
        "ERROR: simulation.ini section [axis] is not supported (mechanical model removed)",
    );

    let root = card_root("released-input", &files);
    let mut board = boot(&root, 0x6d13);
    let y_pin = pin_number(&board.declared, "PI1");
    let idle = console(&mut board, &["M119"]);
    let now = board.fleet.channels[0].seen.max_time_us;
    board.fleet.channels[0].override_input(y_pin, InputLevel::Low, now);
    let low = console(&mut board, &["M119"]);
    let now = board.fleet.channels[0].seen.max_time_us;
    board.fleet.channels[0].override_input(y_pin, InputLevel::High, now);
    let high = console(&mut board, &["M119"]);
    let now = board.fleet.channels[0].seen.max_time_us;
    board.fleet.channels[0].override_input(y_pin, InputLevel::Low, now);
    let low_before_release = console(&mut board, &["M119"]);
    let now = board.fleet.channels[0].seen.max_time_us;
    board.fleet.channels[0].override_input(y_pin, InputLevel::Release, now);
    let released = console(&mut board, &["M119"]);
    let _ = finish(board);
    assert_eq!(m119_value(&idle, "y_min"), Some(1), "{idle:?}");
    assert_eq!(m119_value(&low, "y_min"), Some(0), "{low:?}");
    assert_eq!(m119_value(&high, "y_min"), Some(1), "{high:?}");
    assert_eq!(m119_value(&low_before_release, "y_min"), Some(0), "{low_before_release:?}");
    assert_eq!(m119_value(&released, "y_min"), Some(1), "{released:?}");
    println!("M119 idle={idle:?} low={low:?} high={high:?} low_before_release={low_before_release:?} released={released:?}");
}

#[test]
#[ignore = "needs the real firmware"]
fn simulation_ini_accepts_comments_at_the_size_limit_and_rejects_one_more_byte() {
    let mut files = generated_card(&definition("corexy_printer_250"), &|config| config);
    let simulation = &mut files.iter_mut().find(|(name, _)| name == "simulation.ini").unwrap().1;
    *simulation = format!(
        "# synthetic test card\n{}\n; padding ",
        simulation.replace("[thermal]", "[thermal] ; inline comment")
    );
    simulation.push_str(&"x".repeat(65_536 - simulation.len()));
    let mut oversized = files.clone();
    oversized.iter_mut().find(|(name, _)| name == "simulation.ini").unwrap().1.push('x');
    assert_simulation_rejected(
        "thermal-oversized",
        &oversized,
        "ERROR: invalid or excessive simulation.ini syntax",
    );
    let board = boot(&card_root("thermal-at-size-limit", &files), 0x6d19);
    assert!(board.console.contains("synthetic thermal feedback enabled"), "{}", board.console);
    assert!(boot_errors(&board.console).is_empty(), "{}", board.console);
    let _ = finish(board);
}

#[test]
#[ignore = "needs the real firmware"]
fn startup_declaration_uses_saved_motor_calibration() {
    let mut files = generated_card(&definition("mill_3axis_300"), &|config| {
        config.replace("config-override = false", "config-override = true")
    });
    files.push(("config-override".into(), "M92 X160\n".into()));
    let root = card_root("saved-motor-calibration", &files);
    let mut board = boot(&root, 0x6d20);
    let x = board.declared.lines().find(|line| line.starts_with("A x alpha ")).unwrap();
    assert_eq!(x.split_whitespace().last(), Some("160"), "{x}\n{}", board.console);

    console(&mut board, &["G21", "G91", "G1 X2 F300", "M400"]);
    run_until_quiet(&mut board, 30_000_000, 3_000_000);
    let state = last_state(&finish(board)).expect("full state after calibrated move");
    let x = state.axes.iter().find(|axis| axis.axis == 0).unwrap();
    assert_eq!((x.up, x.down), (320, 0), "{state:?}");
}

/// The boot records before `start` (`Hello`, declarations and the last full state) followed by everything from
/// `start` on, without `Pace` records (they repeat on every grant): a self-contained stream of one move sequence.
fn from_boot(log: &[Record], start: usize) -> Vec<Record> {
    let mut out: Vec<Record> = log[..start]
        .iter()
        .filter(|r| r.kind == record_kind::HELLO || r.kind == record_kind::DECLARE)
        .cloned()
        .collect();
    if let Some(state) = log[..start].iter().rev().find(|r| r.kind == record_kind::STATE) {
        out.push(state.clone());
    }
    out.extend(log[start..].iter().filter(|r| r.kind != record_kind::PACE).cloned());
    out
}

fn duty_values(log: &[Record], from: usize) -> Vec<(u8, u16)> {
    log[from..]
        .iter()
        .filter(|r| r.kind == record_kind::DUTY && r.payload.len() >= 2)
        .map(|r| (r.index, u16::from_le_bytes([r.payload[0], r.payload[1]])))
        .collect()
}

fn pin_levels(log: &[Record], from: usize, pin: u8) -> Vec<u8> {
    log[from..]
        .iter()
        .filter(|r| r.kind == record_kind::PIN && r.index == pin)
        .map(|r| r.payload.first().copied().unwrap_or(9))
        .collect()
}

#[test]
#[ignore = "needs the real firmware"]
fn generated_mill_card_facts_and_kin_cartesian() {
    let def = definition("mill_3axis_300");
    // X's endstop gets `!` so one boot checks the override polarity with and without inversion.
    let files = generated_card(&def, &|c: String| c.replacen("pin = PD0\n", "pin = PD0!\n", 1));
    let config = &files[0].1;
    println!("CONFIG mill\n{config}");
    assert!(config.contains("pin = PD0!"), "the X endstop line was found and inverted");
    let root = card_root("gen-mill", &files);
    let mut b = boot(&root, 0x6d11);
    println!("DECLARED mill\n{}", b.declared);
    println!("BOOT CONSOLE mill\n{}", b.console);
    for axis in ["A x alpha", "A y beta", "A z gamma"] {
        assert!(b.declared.contains(axis), "{axis} declared: {}", b.declared);
    }
    assert!(boot_errors(&b.console).is_empty(), "boot console has no error: {}", b.console);

    // Override polarity: the bench writes the electrical level; `get()` returns level ^ inverted.
    let (x_pin, y_pin) = (pin_number(&b.declared, "PD0"), pin_number(&b.declared, "PI1"));
    let now = b.fleet.channels[0].seen.max_time_us;
    b.fleet.channels[0].override_input(x_pin, InputLevel::High, now);
    b.fleet.channels[0].override_input(y_pin, InputLevel::High, now);
    let high = console(&mut b, &["M119"]);
    let now = b.fleet.channels[0].seen.max_time_us;
    b.fleet.channels[0].override_input(x_pin, InputLevel::Low, now);
    b.fleet.channels[0].override_input(y_pin, InputLevel::Low, now);
    let low = console(&mut b, &["M119"]);
    println!("FACT polarity high={high:?} low={low:?}");
    assert_eq!(m119_value(&high, "x_min"), Some(0), "PD0! electrically high reads released: {high:?}");
    assert_eq!(m119_value(&high, "y_min"), Some(1), "PI1 electrically high reads triggered: {high:?}");
    assert_eq!(m119_value(&low, "x_min"), Some(1), "PD0! electrically low reads triggered: {low:?}");
    assert_eq!(m119_value(&low, "y_min"), Some(0), "PI1 electrically low reads released: {low:?}");

    // Spindle: enable (PI4!, digital) and speed (PWM1_2, hwpwm) both answer M3 and M5; S is a duty percent.
    let enable = pin_number(&b.declared, "PI4");
    let before = b.fleet.channels[0].log.len();
    let on = console(&mut b, &["M3 S50"]);
    b.fleet.follow(500_000, 50);
    let after_on = b.fleet.channels[0].log.len();
    let off = console(&mut b, &["M5"]);
    b.fleet.follow(500_000, 50);
    let log = &b.fleet.channels[0].log;
    let duty_on = duty_values(log, before);
    let duty_off = duty_values(log, after_on);
    let levels_on = pin_levels(log, before, enable);
    let levels_off = pin_levels(log, after_on, enable);
    let w_lines: Vec<String> = live::declarations(&log[before..])
        .lines()
        .filter(|l| l.starts_with("W "))
        .map(str::to_owned)
        .collect();
    println!("FACT spindle on={on:?} off={off:?} duty_on={duty_on:?} duty_off={duty_off:?} enable_on={levels_on:?} enable_off={levels_off:?} pwm_declared={w_lines:?}");
    assert!(
        duty_on.iter().any(|(_, d)| (f64::from(*d) / 65535.0 - 0.5).abs() < 0.02),
        "M3 S50 drives the hwpwm switch to 50 % duty: {duty_on:?}; console {on:?}"
    );
    assert!(!levels_on.is_empty(), "M3 also switched the enable pin PI4: {levels_on:?}");
    assert!(duty_off.iter().any(|(_, d)| *d == 0), "M5 sets the duty to 0: {duty_off:?}");
    assert!(!levels_off.is_empty(), "M5 also switched the enable pin back: {levels_off:?}");
    assert!(!w_lines.is_empty(), "PWM1_2 was allocated and declared on first use");

    // kin_cartesian: a 2 mm square from the generated card (400 steps/mm: 800 steps per leg).
    let start = b.fleet.channels[0].log.len();
    let answers =
        console(&mut b, &["G21", "G90", "G1 X2 F300", "G1 Y2 F300", "G1 X0 F300", "G1 Y0 F300", "M400"]);
    run_until_quiet(&mut b, 60_000_000, 3_000_000);
    println!("SQUARE CONSOLE mill {answers:?}");
    let log = finish(b);
    let square = from_boot(&log, start);
    let state = last_state(&square).expect("a full state after the square");
    for axis in state.axes.iter().filter(|a| a.axis < 2) {
        assert_eq!((axis.up, axis.down), (800, 800), "axis {} 2 mm out and back: {state:?}", axis.axis);
    }
    assert_eq!(counts(&square)[usize::from(record_kind::DROPPED)], 0);
    save("kin_cartesian", &square);
}

#[test]
#[ignore = "needs the real firmware"]
fn generated_corexy_card_facts_and_kin_corexy() {
    let def = definition("corexy_printer_250");
    let files = generated_card(&def, &|c: String| c);
    println!("CONFIG corexy\n{}", files[0].1);
    for (name, text) in files.iter().skip(1) {
        println!("FILE {name} ({} bytes)\n{text}", text.len());
    }
    assert!(
        files.iter().any(|(n, _)| n == "simulation.ini"),
        "the printer has heaters: simulation.ini written"
    );
    let root = card_root("gen-corexy", &files);
    let mut b = boot(&root, 0xc0e7);
    println!("DECLARED corexy\n{}", b.declared);
    println!("BOOT CONSOLE corexy\n{}", b.console);
    for axis in ["A x alpha", "A y beta", "A z gamma", " delta "] {
        assert!(b.declared.contains(axis), "{axis} declared: {}", b.declared);
    }
    assert!(b.declared.lines().any(|l| l.starts_with("C ")), "thermal channels declared: {}", b.declared);
    assert!(boot_errors(&b.console).is_empty(), "boot console has no error: {}", b.console);

    // kin_corexy: a 5 mm square; X moves step alpha and beta the same way, Y moves them opposite.
    let start = b.fleet.channels[0].log.len();
    let answers =
        console(&mut b, &["G21", "G90", "G1 X5 F600", "G1 Y5 F600", "G1 X0 F600", "G1 Y0 F600", "M400"]);
    run_until_quiet(&mut b, 60_000_000, 3_000_000);
    println!("SQUARE CONSOLE corexy {answers:?}");
    let log = finish(b);
    let square = from_boot(&log, start);
    let state = last_state(&square).expect("a full state after the square");
    // 4 legs of 5 mm at 80 steps/mm: each leg moves alpha and beta 400 steps; each motor 800 up and 800 down.
    for axis in state.axes.iter().filter(|a| a.axis < 2) {
        assert_eq!((axis.up, axis.down), (800, 800), "motor {}: {state:?}", axis.axis);
        assert_eq!(axis.position, 0, "back at origin: {axis:?}");
    }
    assert_eq!(counts(&square)[usize::from(record_kind::DROPPED)], 0);
    save("kin_corexy", &square);
}
