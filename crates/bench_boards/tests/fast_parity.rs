//! Fast board versus the real firmware, command by command (plan 31): boots one exact and one fast board from the
//! same generated card, sends every command the firmware registers (G and M codes with typical arguments, shell
//! commands) one at a time, waits for the board to go quiet, and compares the replies.
//!
//! Each template is one test. Replies are normalised only for text that legitimately differs between two runs
//! (free memory, clock, build string); every other difference fails the test and is printed side by side.
//! `PARITY_OUT=<folder>` writes the full report of each template there.
//!
//! Ignored by default: it needs the staged firmware (`BENCH_FIRMWARE`) and the fast board binary
//! (`BENCH_FASTBOARD`). Run with `--ignored --nocapture --test-threads=1`.
mod live;

mod fast_common;

use bench_boards::harness::FleetRunner;
use bench_types::firmware::BoardEmulation;
use fast_common::{fastboard, start_one, Console};
use live::{card_root, declarations, definition, firmware, generated_card};
use std::time::{Duration, Instant};

/// Commands every machine answers; `{` lines are sent as-is.
const COMMON: &[&str] = &[
    "version",
    "help",
    "modules",
    "echo hello world",
    "date",
    "config-get sd motion control.default_feed_rate",
    "config-get sd nonexistent.key",
    "get pos",
    "get wcs",
    "get state",
    "get status",
    "get fk 1 2 3",
    "get ik 10 20 5",
    "$G",
    "$#",
    "$I",
    "$S",
    "$X",
    "?",
    "switch",
    "thermistors",
    "rpm",
    "net",
    "fire",
    "gpio",
    "ls",
    "ls -s",
    "md5sum config.ini",
    "break",
    "reset -h",
    "flash",
    "dfu",
    "qspi",
    "msc",
    "update",
    "config-get \"motion control\"",
    "config-get system",
    "mem",
    "M115",
    "M114",
    "M114.1",
    "M114.2",
    "M114.3",
    "M114.4",
    "M114.5",
    "M119",
    "M120",
    "M121",
    "M17",
    "M18",
    "M84",
    "M92",
    "M92 X200",
    "M92",
    "M203",
    "M203 X100",
    "M204",
    "M204 S500",
    "M205",
    "M205 X0.02",
    "M206",
    "M206 X1",
    "M220",
    "M220 S150",
    "M221",
    "M221 S90",
    "M400",
    "M425",
    "M425 Z0.1",
    "M425 S1",
    "M425",
    "M500",
    "M503",
    "M557",
    "M561",
    "M565",
    "M665",
    "M666",
    "M670",
    "M906",
    "M907",
    "M909",
    "M911",
    "M922",
    "M370",
    "M374",
    "M375",
    "M600",
    "M601",
    "M82",
    "M83",
    "M200 D1.75",
    "M207",
    "M208",
    "M301",
    "M305",
    "M306",
    "M303",
    "M404",
    "M405",
    "M406",
    "M407",
    "M143",
    "M2",
    "M30",
    "M48",
    "G17",
    "G18",
    "G19",
    "G20",
    "G21",
    "G90",
    "G91",
    "G90",
    "G92 X1",
    "G92.1",
    "G10 L2 P1 X1",
    "G10 L20 P2 X0",
    "G54",
    "G55",
    "G59.3",
    "G54",
    "G43 Z1",
    "G49",
    "G80",
    "G98",
    "G99",
    "G4 P10",
    "G29",
    "G31",
    "G32",
    "G33",
    "G28.3 X0",
    "G28.7",
    "G30",
    "G38.2 Z-1 F100",
    "M6 T1",
    "M3 S100",
    "M5",
    "M104 S0",
    "M105",
    "M106",
    "M107",
    "M140 S0",
    "G28.2",
    "M114",
    "G0 X5 Y5",
    "G1 X10 F600",
    "G2 X20 Y10 I5 J0",
    "M400",
    "M114",
    "G53 G0 X1",
    "M114",
    "G81 X5 Y5 Z-1 R1",
    "M114",
    "M999",
    "test",
    "nonsense_command",
];

/// One exchange: sends `line`, then the unknown command `parity_end_<n>` as a marker, grants time and reads until
/// the marker's error line arrived; returns what came before it (a slow reply can never slip into the next one).
fn exchange(fleet: &mut FleetRunner, console: &mut Console, line: &str, n: usize) -> String {
    let marker = format!("parity_end_{n}");
    let before = console.text.len();
    // Instant queries are answered when the command thread goes idle (`handle_query`), so a line sent in the same
    // write would overtake the answer: send them alone and let the board idle before the marker.
    let query = line == "?" || line.starts_with("$I") || line.starts_with("$S");
    let sent = if query {
        console.try_send(&[line]).and_then(|()| {
            let idle = Instant::now() + Duration::from_millis(500);
            while Instant::now() < idle {
                fleet.follow(100_000, 20);
                console.read();
            }
            console.try_send(&[&marker])
        })
    } else {
        console.try_send(&[line, &marker])
    };
    if let Err(e) = sent {
        return format!("<console closed: {}>\n{}", e.kind(), post_mortem(fleet));
    }
    let deadline = Instant::now() + Duration::from_secs(120);
    while Instant::now() < deadline {
        fleet.follow(100_000, 20);
        console.read();
        let text = &console.text[before..];
        if let Some(at) = text.find(&marker) {
            let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
            let reply = text[..start].to_string();
            let end = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
            console.text.truncate(before + end);
            return reply;
        }
    }
    format!("{}<no marker>\n{}", &console.text[before..], post_mortem(fleet))
}

/// Process status and the last lines the board printed on its terminal, for a board that stopped answering.
fn post_mortem(fleet: &mut FleetRunner) -> String {
    fleet.outputs[0].drain();
    let lines = fleet.outputs[0].lines();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    format!("<post-mortem>\n{}{tail}\n</post-mortem>\n", fleet.describe())
}

/// Boots `emulation` on `root`, sends every line and returns each reply.
fn sweep(emulation: BoardEmulation, root: &std::path::Path, lines: &[&str], salt: u64) -> Vec<String> {
    let executable = match emulation {
        BoardEmulation::Exact => firmware(),
        BoardEmulation::Fast => fastboard(),
    };
    assert!(std::path::Path::new(&executable).exists(), "missing {executable}");
    let mut fleet = start_one(&executable, root, emulation, salt);
    let deadline = Instant::now() + Duration::from_secs(90);
    while !fleet.wait_http_all(Duration::from_millis(200)) {
        assert!(Instant::now() < deadline, "{emulation:?} never answered HTTP");
        fleet.follow(200_000, 20);
    }
    for _ in 0..50 {
        if declarations(&fleet.channels[0].log).lines().any(|l| l.starts_with("A ")) {
            break;
        }
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 50);
    }
    let mut console = Console::open(fleet.ws[0]);
    exchange(&mut fleet, &mut console, "", 0);
    let replies =
        lines.iter().enumerate().map(|(n, l)| exchange(&mut fleet, &mut console, l, n + 1)).collect();
    fleet.stop();
    replies
}

/// Text that differs between two runs of the same board: free memory, the clock, the build.
fn normalise(line: &str, reply: &str) -> String {
    let volatile = |l: &str| {
        (line == "mem" && !l.trim().is_empty())
            || (line == "date")
            || l.starts_with("Build version")
            || l.contains("FIRMWARE_VERSION_URL")
            || l.starts_with("Build date")
    };
    reply.lines().filter(|l| !volatile(l)).map(str::trim_end).collect::<Vec<_>>().join("\n")
}

fn parity(template: &str, extra: &[&str], salt: u64) {
    parity_with(template, COMMON, extra, salt);
}

fn parity_with(template: &str, base: &[&str], extra: &[&str], salt: u64) {
    // PARITY_ONLY="cmd1;cmd2" replaces the command list (to reproduce one difference quickly).
    let only = std::env::var("PARITY_ONLY").ok();
    let lines: Vec<&str> = match &only {
        Some(list) => list.split(';').collect(),
        None => base.iter().chain(extra).copied().collect(),
    };
    let files = generated_card(&definition(template), &|c: String| c);
    let exact_root = card_root(&format!("parity-exact-{template}"), &files);
    let fast_root = card_root(&format!("parity-fast-{template}"), &files);
    let exact = sweep(BoardEmulation::Exact, &exact_root, &lines, salt);
    let fast = sweep(BoardEmulation::Fast, &fast_root, &lines, salt ^ 0xfa57);
    let _ = std::fs::remove_dir_all(&exact_root);
    let _ = std::fs::remove_dir_all(&fast_root);
    let mut report = String::new();
    let mut differ = Vec::new();
    for ((line, e), f) in lines.iter().zip(&exact).zip(&fast) {
        let same = normalise(line, e) == normalise(line, f);
        if !same {
            differ.push(*line);
        }
        let mark = if same { "same" } else { "DIFF" };
        report.push_str(&format!("=== {mark} {line}\n--- exact\n{e}--- fast\n{f}\n"));
    }
    if let Ok(out) = std::env::var("PARITY_OUT") {
        let kind = if std::ptr::eq(base, COMMON) { String::new() } else { "-args".to_owned() };
        let path = std::path::Path::new(&out).join(format!("{template}{kind}.txt"));
        std::fs::write(&path, &report).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
    println!(
        "PARITY {template} ({} base lines): {} of {} commands differ: {differ:?}",
        base.len(),
        differ.len(),
        lines.len()
    );
    for block in report.split("=== ").filter(|b| b.starts_with("DIFF")) {
        println!("=== {block}");
    }
    assert!(differ.is_empty(), "{template}: {} commands answer differently: {differ:?}", differ.len());
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_mill() {
    parity("mill_3axis_300", &["G28", "M114", "G30", "G38.2 Z-200 F100", "M114"], 0x9a1);
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_printer() {
    parity(
        "corexy_printer_250",
        &["M104 S30", "M105", "M140 S30", "M105", "M106 S128", "M107", "G28", "M114"],
        0x9a2,
    );
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_delta() {
    parity(
        "delta_printer_r120",
        &[
            "G28",
            "M114",
            "get pos",
            "M665",
            "M665 L251",
            "M665",
            "get fk 200 200 200",
            "M665 L250 R120",
            "M665 A1 D0.5",
            "M665 A0 D0",
            "M665 S50",
            "M665 U2 S100",
            "M665 U2",
            "M666",
            "get fk 0 0 0",
            "get ik 1000 0 0",
            "get ik 0 0 0",
            "G32",
            "G29",
            "M114",
        ],
        0x9a3,
    );
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_laser() {
    parity("laser_co2_600", &["fire 10", "fire off", "M3 S0.5", "G1 X10 F1000", "M5", "M400", "M114"], 0x9a4);
}

/// Shell commands and M-codes with their argument cases (usage errors, ranges, side effects that later lines read).
const ARGS: &[&str] = &[
    "o",
    "o 100",
    "o 100 call",
    "o 100 list",
    "o 100 sub",
    "G91",
    "G0 X1",
    "G90",
    "o 100 endsub",
    "o 100 list",
    "o 100 call",
    "M400",
    "M114",
    "o 100 save",
    "cat 100.sub",
    "o 100 bogus",
    "o 7 sub",
    "o 8 sub",
    "o 7 endsub",
    "gpio",
    "gpio PZ1",
    "gpio PA16",
    "gpio PA1x",
    "gpio PA1",
    "gpio PA1 in",
    "gpio PA1!",
    "gpio PA_2 out",
    "gpio PA2 out on 10",
    "gpio PA3 o 0 5",
    "gpio PA3 sideways",
    "setregs",
    "setregs 9 1,2,3,4,5",
    "setregs 0",
    "setregs 0 1,2,3",
    "setregs 0 00204,981C0,A0000,C000E,E0060",
    "test",
    "test jog",
    "test jog x 1 4 600",
    "M400",
    "M114",
    "test square 2 2 1200",
    "M114",
    "test circle 1 2 600",
    "M114",
    "test raw",
    "test raw q 10 1000",
    "test raw a 10 1000",
    "test raw x 80 800",
    "M114",
    "test raw y -40 400",
    "M114",
    "test acc z 0.5 5",
    "M114",
    "test pulse",
    "test pulse x 1",
    "M114",
    "M425",
    "M425 X0.2 Y0.1",
    "M425 P1",
    "M425",
    "G0 X10",
    "G0 X5",
    "M400",
    "M114",
    "M425 P0",
    "M909",
    "M909 X8",
    "M909.1 Y4",
    "M911",
    "M911 P0",
    "M911.1 P0",
    "M911.2 P0",
    "M911.3 P0",
    "M911.3 P9",
    "net",
    "net -n",
    "ntp",
    "wget",
    "wget 10.0.2.2:1/nothing",
    "M600",
    "M114",
    "M601",
    "M114",
    "suspend",
    "resume",
    "M30",
];

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_mill_args() {
    parity_with("mill_3axis_300", ARGS, &[], 0x9a5);
}
