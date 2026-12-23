//! Phase 32. Small reversible motion over the network on each shipped Smoothie card.
mod fast_common;
mod live;

use bench_types::firmware::BoardEmulation::{self, Exact, Fast};
use bench_wire::record_kind::{DROPPED, MOVE, STEP};
use fast_common::{kinds, motion_span, run_observed, Trial};
use serde_json::json;
use std::path::PathBuf;

const PROGRAM: &[&str] = &["G21", "G91", "G1 X1 F300", "G1 X-1", "M400", "M114", "$G", "$#"];

struct Card(PathBuf);
impl Drop for Card {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove isolated matrix card");
    }
}

fn trial(
    id: &str,
    mode: BoardEmulation,
    files: &[(String, String)],
    salt: u64,
    program: &[&str],
    setup: Trial,
) -> (String, Vec<(u8, i64, u64, u64)>) {
    let card = Card(live::card_root(&format!("matrix-{id}-{salt}"), files));
    let r = run_observed(mode, &card.0, program, "[PRB:", salt, 1_000_000, setup);
    let counts = kinds(&r.log[r.start..]);
    let axes: Vec<_> = live::last_state(&r.log[r.start..])
        .expect("post-command state")
        .axes
        .iter()
        .map(|a| (a.axis, a.position, a.up, a.down))
        .collect();
    let count = |kind: u8| counts[usize::from(kind)];
    let report = json!({"type":"result","template":id,"mode":mode,"salt":salt,
        "requests":program,"answers":r.answers,"axes":axes,"boot_ms":r.boot.as_millis(),
        "program_us":r.program.as_micros(),"motion_us":motion_span(&r.log,r.start),
        "step":count(STEP),"moves":count(MOVE),"dropped":count(DROPPED)});
    println!("{report}");
    assert!(r.answers.contains("[PRB:") && !axes.is_empty());
    assert_eq!(count(DROPPED), 0);
    if r.answers
        .lines()
        .any(|line| matches!(line, "!!" | "error:Alarm lock" | "Error: Must be homed before moving"))
    {
        assert_eq!(count(STEP) + count(MOVE), 0);
        assert!(axes.iter().all(|a| a.2 == 0 && a.3 == 0));
        return (r.answers, axes);
    }
    assert_eq!(count(STEP) > 0, mode == Exact);
    assert_eq!(count(MOVE) > 0, mode == Fast);
    (r.answers, axes)
}

#[test]
#[ignore = "requires staged firmware and Fast executable"]
fn paired_templates() {
    let mut failures = Vec::new();
    let mut tested = 0;
    for (i, t) in bench_config::MACHINE_TEMPLATES.iter().enumerate() {
        let id = t.template_id;
        if t.machine_toml.lines().any(|l| l.starts_with("controller = \"makera_")) {
            println!("{}", json!({"type":"result","template":id,"status":"exact_only"}));
            continue;
        }
        let mut files = vec![("config.ini".to_owned(), t.config_ini.to_owned())];
        if let Some(sim) = t.simulation_ini {
            files.push(("simulation.ini".to_owned(), sim.to_owned()));
        }
        // Guard the native baseline too. A new shared refusal must never turn a motion test green.
        let refusal_expected = t.config_ini.contains("common.delta_homing = true")
            || t.config_ini.contains("[kill button]\nenable = true\npin = PJ8!");
        let salt = 32000 + 2 * u64::try_from(i).unwrap();
        let modes = if i % 2 == 0 { [Exact, Fast] } else { [Fast, Exact] };
        let [a, b] = modes
            .map(|m| std::panic::catch_unwind(|| trial(id, m, &files, salt + u64::from(m == Fast), PROGRAM, Trial::ObserveRefusal)));
        tested += 1;
        let status = match (a, b) {
            (Ok(x), Ok(y)) if x == y && x.1.iter().all(|a| a.2 == 0 && a.3 == 0) => "equal_refusal_only",
            (Ok(x), Ok(y)) if x == y => "equal_replies_and_axes",
            (Ok(_), Ok(_)) => "different",
            _ => "inconclusive",
        };
        println!("{}", json!({"type":"summary","template":id,"status":status}));
        let expected = if refusal_expected { "equal_refusal_only" } else { "equal_replies_and_axes" };
        if status != expected {
            failures.push(id);
        }
    }
    assert!(tested > 0);
    assert!(failures.is_empty(), "review paired cases {failures:?}");
}

#[test]
#[ignore = "ten fresh cards per mode, needs staged executables"]
fn repeated_mill() {
    let id = "mill_3axis_300";
    let files = live::generated_card(&live::definition(id), &|c| c);
    let mut reference = None;
    for i in 0..10 {
        let modes = if i % 2 == 0 { [Exact, Fast] } else { [Fast, Exact] };
        for m in modes {
            let result = trial(id, m, &files, 33000 + 2 * i + u64::from(m == Fast), PROGRAM, Trial::ObserveRefusal);
            assert!(result.1.iter().any(|a| a.2 > 0));
            assert_eq!(reference.get_or_insert_with(|| result.clone()), &result);
        }
    }
}

/// Draw a reproducible sequence of short diagonal reversals beyond the baseline programs.
#[test]
#[ignore = "holdout verification with staged boards"]
fn held_out_paths() {
    let id = "mill_3axis_300";
    let files = live::generated_card(&live::definition(id), &|c| c);
    for seed in [320421_u64, 321811, 328837, 329081] {
        let mut state = seed;
        let mut commands = vec!["G21".to_owned(), "G91".to_owned()];
        for _ in 0..12 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let x = 1 + (state >> 32) % 9;
            let y = 1 + (state >> 40) % 9;
            let feed = 300 + (state >> 48) % 600;
            commands.push(format!("G1 X0.{x} Y0.{y} F{feed}"));
            commands.push(format!("G1 X-0.{x} Y-0.{y}"));
        }
        commands.extend(["M400", "M114", "$G", "$#"].map(str::to_owned));
        let program: Vec<_> = commands.iter().map(String::as_str).collect();
        let native = trial(id, Exact, &files, seed, &program, Trial::ObserveRefusal);
        let fast = trial(id, Fast, &files, seed + 1, &program, Trial::ObserveRefusal);
        assert!(native.1.iter().filter(|a| a.2 > 0 && a.3 > 0).count() >= 2);
        assert_eq!(native, fast, "seed {seed}");
    }
}

/// Compare a stop during the same positive X move, after at least 1 mm of
/// committed travel. Report actual grant and acknowledgement times separately.
#[test]
#[ignore = "requires staged boards and real-time kill input"]
fn held_stop_in_motion() {
    use bench_wire::{record_kind::INPUT, request::InputLevel};
    use std::time::{Duration, Instant};

    let id = "mill_3axis_300";
    let files = live::generated_card(&live::definition(id), &|c| {
        format!("{c}\n[kill button]\nenable = true\npin = PJ12^\nunkill_enable = false\n")
    });
    let mut failures = Vec::new();
    for trial in 0..20 {
        let mode = [Exact, Fast, Fast, Exact][trial % 4];
        let card = Card(live::card_root(&format!("kill-{mode:?}"), &files));
        let exe = if mode == Exact { live::firmware() } else { fast_common::fastboard() };
        let mut fleet = fast_common::start_one(&exe, &card.0, mode, 32880 + trial as u64);
        fleet.channels[0].keep = true;
        let deadline = Instant::now() + Duration::from_secs(120);
        while !fleet.wait_http_all(Duration::from_millis(200)) {
            assert!(Instant::now() < deadline, "boot timeout");
            fleet.follow(200_000, 20);
        }
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 50);
        let pin = live::pin_number(&live::declarations(&fleet.channels[0].log), "PJ12");
        let mut console = fast_common::Console::open(fleet.ws[0]);
        let start = fleet.channels[0].log.len();
        let program = ["G21", "G91", "G1 X20 F300", "M400", "M114"];
        console.send(&program);
        let mut trigger = None;
        let mut cursor = start;
        let mut steps = 0i64;
        while Instant::now() < deadline {
            fleet.follow(5_000, 2);
            console.read();
            let ch = &fleet.channels[0];
            let fresh = &ch.log[cursor..];
            steps += fast_common::net_steps(fresh)[0];
            for record in fresh.iter().filter(|r| r.kind == STEP && r.index == 0) {
                steps += if record.payload[0] == 0 { -1 } else { 1 };
            }
            cursor = ch.log.len();
            let now = ch.seen.max_time_us;
            if let Some((at, _)) = trigger {
                if now > at + 1_000_000 {
                    break;
                }
            } else if steps >= 400 {
                trigger = Some((now, steps));
                ch.override_input(pin, InputLevel::Low, now);
            }
        }
        let before_retry = fleet.channels[0].log.len();
        console.send(&["G1 X1", "M114"]);
        let retry_at = fleet.channels[0].seen.max_time_us;
        while fleet.channels[0].seen.max_time_us < retry_at + 500_000 && Instant::now() < deadline {
            fleet.follow(20_000, 2);
            console.read();
        }
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 50);
        console.read();
        let alarm = fleet.outputs[0].lines().join("\n").contains("Kill button pressed");
        let retry = kinds(&fleet.channels[0].log[before_retry..]);
        let log = &fleet.channels[0].log[start..];
        let applied: Vec<_> = log
            .iter()
            .filter(|r| r.kind == INPUT && r.index == pin)
            .map(|r| (r.time_us, r.payload.to_vec()))
            .collect();
        let span = motion_span(log, 0);
        let counts = kinds(log);
        let final_x = live::last_state(log)
            .and_then(|s| s.axes.iter().find(|a| a.axis == 0).map(|a| a.position));
        let now = fleet.channels[0].seen.max_time_us;
        assert!(fleet.stop());
        println!("{}", json!({"type":"result","case":"held_stop","trial":trial,"mode":mode,"program":program,
            "trigger_us_steps":trigger,"applied":applied,"motion_us":span,"x_steps":final_x,
            "retry_us":retry_at,"retry":["G1 X1","M114"],"process_alarm":alarm,
            "through_us":now,"replies":console.text,"dropped":counts[usize::from(DROPPED)]}));
        if !trigger.is_some_and(|(t, n)| now > t + 1_000_000 && n < 8000)
            || !applied.iter().any(|(_, payload)| payload == &[0, 1])
            || !final_x.is_some_and(|n| (400..8000).contains(&n))
            || counts[usize::from(DROPPED)] != 0
            || retry[usize::from(STEP)] + retry[usize::from(MOVE)] != 0
            || now < retry_at + 500_000
            || !console.text.lines().any(|l| matches!(l, "!!" | "error:Alarm lock"))
            // The native broadcast goes to the serial console. Both network
            // clients must see the refusal above. Fast also logs the broadcast.
            || (mode == Fast && !alarm)
        {
            failures.push(mode);
        }
    }
    assert!(failures.is_empty(), "unverified stop: {failures:?}");
}

#[test]
#[ignore = "staged boards and loopback HTTP and WebSocket ports"]
fn host_upload_and_reconnect() {
    use fast_common::Console;
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    let files = live::generated_card(&live::definition("mill_3axis_300"), &|c| c);
    let mut runs = Vec::new();
    for mode in [Exact, Fast] {
        let card = Card(live::card_root(&format!("host-{mode:?}"), &files));
        let sd = card.0.join("board0/sd");
        std::fs::write(sd.join("www/parity.txt"), "parity").unwrap();
        let exe = if mode == Exact { live::firmware() } else { fast_common::fastboard() };
        let mut fleet = fast_common::start_one(&exe, &card.0, mode, 35100 + u64::from(mode == Fast));
        let deadline = Instant::now() + Duration::from_secs(120);
        while !fleet.wait_http_all(Duration::from_millis(200)) {
            assert!(Instant::now() < deadline, "boot timeout");
            fleet.follow(200_000, 20);
        }
        let mut http = std::net::TcpStream::connect(("127.0.0.1", fleet.http[0])).unwrap();
        http.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        http.write_all(b"GET /parity.txt HTTP/1.1\r\nHost: smoothie\r\nConnection: close\r\n\r\n").unwrap();
        let mut response = Vec::new();
        let mut buffer = [0; 1024];
        while !response.ends_with(b"\r\n\r\nparity") && response.len() < 8192 {
            let n = http.read(&mut buffer).unwrap();
            if n == 0 {
                break;
            }
            response.extend_from_slice(&buffer[..n]);
        }
        let port = fleet.ws[0];
        let mut upload = Console::open_path(port, "/upload");
        upload.send_frame(1, b"/sd/parity.gcode").unwrap();
        upload.send_frame(1, b"9").unwrap();
        upload.send_frame(2, b"G21\n").unwrap();
        upload.send_frame(2, b"M114\n").unwrap();
        while upload.text.is_empty() && Instant::now() < deadline {
            fleet.follow(50_000, 5);
            upload.read();
        }
        let mut interrupted = Console::open(port);
        interrupted.send_frame(1, b"M92 X123").unwrap();
        fleet.follow(50_000, 50);
        drop(interrupted);
        let mut console = Console::open(port);
        console.send_frame(1, b"M9").unwrap();
        console.send_frame(1, b"2\n").unwrap();
        // Echo broadcasts to serial consoles. A shell refusal is returned to the sender.
        console.send(&["M114", "M114", "M114", "echo parity_complete", "parity_end_host"]);
        while !console.text.contains("parity_end_host") && Instant::now() < deadline {
            fleet.follow(50_000, 5);
            console.read();
        }
        fleet.follow(100_000, 100);
        console.read();
        assert!(fleet.stop());
        let file = std::fs::read(sd.join("parity.gcode")).unwrap();
        let row = json!({"type":"result","case":"host","mode":mode,"http":response,
            "upload":upload.text,"file":file,"reconnected":console.text});
        println!("{row}");
        runs.push((response, upload.text, file, console.text));
    }
    for (http, upload, file, text) in &runs {
        assert!(http.starts_with(b"HTTP/1.1 200") && http.ends_with(b"\r\n\r\nparity"));
        assert_eq!(upload, "ok upload success");
        assert_eq!(file, b"G21\nM114\n");
        assert!(text.contains("X:400.") && text.contains("error:Unsupported command - parity_end_host"));
        assert!(!text.contains("parity_complete"), "serial echo leaked onto WebSocket");
        assert_eq!(text.matches("C: X:").count(), 3);
    }
    assert_eq!(runs[0], runs[1]);
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn console_line_editor() {
    use std::time::{Duration, Instant};

    let files = live::generated_card(&live::definition("mill_3axis_300"), &|c| c);
    let mut runs = Vec::new();
    for mode in [Exact, Fast] {
        let card = Card(live::card_root(&format!("editor-{mode:?}"), &files));
        let exe = if mode == Exact { live::firmware() } else { fast_common::fastboard() };
        let mut fleet = fast_common::start_one(&exe, &card.0, mode, 35200 + u64::from(mode == Fast));
        let deadline = Instant::now() + Duration::from_secs(120);
        while !fleet.wait_http_all(Duration::from_millis(200)) {
            assert!(Instant::now() < deadline, "boot timeout");
            fleet.follow(200_000, 20);
        }
        let mut console = fast_common::Console::open(fleet.ws[0]);
        let mut replies = Vec::new();
        for (request, suffix) in [
            ("le\n", "cmd> "),
            ("M14\x1b[D1\n", "cmd> "),
            ("\x1b[A\n", "cmd> "),
            ("M1114\x1b[H\x1b[C\x1b[3~\x1b[F\n", "cmd> "),
            ("M115\x084\n", "cmd> "),
            ("\x04", "Exiting line edit mode\n"),
            ("M114\n", "\n"),
        ] {
            let start = console.text.len();
            console.send_frame(1, request.as_bytes()).unwrap();
            let limit = Instant::now() + Duration::from_secs(5);
            while !console.text[start..].ends_with(suffix) && Instant::now() < limit {
                fleet.follow(50_000, 5);
                console.read();
            }
            let reply = &console.text[start..];
            println!("{}", json!({"type":"result","mode":mode,"request":request,"reply":reply}));
            replies.push(reply.to_owned());
            if !reply.ends_with(suffix) {
                break;
            }
        }
        assert!(fleet.stop());
        runs.push(replies);
    }
    assert_eq!(runs[0].len(), 7);
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[0].concat().matches("C: X:").count(), 5);
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn console_file_editor() {
    use std::time::{Duration, Instant};

    let mut files = live::generated_card(&live::definition("mill_3axis_300"), &|c| c);
    files.push(("source.txt".into(), "alpha\nbeta\n".into()));
    let mut runs = Vec::new();
    for mode in [Exact, Fast] {
        let card = Card(live::card_root(&format!("ecce-{mode:?}"), &files));
        let exe = if mode == Exact { live::firmware() } else { fast_common::fastboard() };
        let mut fleet = fast_common::start_one(&exe, &card.0, mode, 35400 + u64::from(mode == Fast));
        let deadline = Instant::now() + Duration::from_secs(120);
        while !fleet.wait_http_all(Duration::from_millis(200)) {
            assert!(Instant::now() < deadline, "boot timeout");
            fleet.follow(200_000, 20);
        }
        let mut console = fast_common::Console::open(fleet.ws[0]);
        let mut replies = Vec::new();
        for (request, suffix) in [
            ("ed /sd/source.txt /sd/saved.txt\n", ">"),
            ("i/start /\n", ">"),
            ("m\n", ">"),
            ("f/beta/s/gamma/\n", ">"),
            ("%c\n", "edit was successful\n"),
            ("ed /sd/source.txt /sd/abort.txt\n", ">"),
            ("\x03", "edit failed\n"),
            ("M114\n", "\n"),
        ] {
            let start = console.text.len();
            console.send_frame(1, request.as_bytes()).unwrap();
            let limit = Instant::now() + Duration::from_secs(5);
            while !console.text[start..].ends_with(suffix) && Instant::now() < limit {
                fleet.follow(50_000, 5);
                console.read();
            }
            let reply = &console.text[start..];
            println!("{}", json!({"type":"result","mode":mode,"request":request,"reply":reply}));
            replies.push(reply.to_owned());
            if !reply.ends_with(suffix) {
                break;
            }
        }
        assert!(fleet.stop());
        let sd = card.0.join("board0/sd");
        let saved = std::fs::read(sd.join("saved.txt")).ok();
        assert_eq!(std::fs::read(sd.join("source.txt")).unwrap(), b"alpha\nbeta\n");
        assert!(!sd.join("abort.txt").exists());
        println!("{}", json!({"type":"result","mode":mode,"saved":saved}));
        runs.push((replies, saved));
    }
    assert_eq!(runs[0].0.len(), 8);
    assert_eq!(runs[0].1.as_deref(), Some(&b"start alpha\ngamma\n\n"[..]));
    assert!(runs[0].0.last().unwrap().contains("C: X:"));
    assert_eq!(runs[0], runs[1]);
}

fn ymodem_packet(sequence: u8, data: &[u8]) -> Vec<u8> {
    let mut packet = vec![1, sequence, !sequence];
    packet.extend_from_slice(data);
    packet.resize(131, 0);
    let mut crc = 0u16;
    for byte in &packet[3..] {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    packet.extend_from_slice(&crc.to_be_bytes());
    packet
}

#[test]
#[ignore = "requires a firmware build that accepts unsigned YMODEM packet numbers"]
fn console_ymodem() {
    check_ymodem(false);
}

#[test]
#[ignore = "needs the pinned firmware and the fast board binary"]
fn console_ymodem_recovery() {
    check_ymodem(true);
}

fn check_ymodem(rejection: bool) {
    use std::time::{Duration, Instant};

    let files = live::generated_card(&live::definition("mill_3axis_300"), &|c| c);
    let mut runs = Vec::new();
    for mode in [Exact, Fast] {
        let card = Card(live::card_root(&format!("ymodem-{mode:?}"), &files));
        let exe = if mode == Exact { live::firmware() } else { fast_common::fastboard() };
        let mut fleet = fast_common::start_one(&exe, &card.0, mode, 35300 + u64::from(mode == Fast));
        let deadline = Instant::now() + Duration::from_secs(120);
        while !fleet.wait_http_all(Duration::from_millis(200)) {
            assert!(Instant::now() < deadline, "boot timeout");
            fleet.follow(200_000, 20);
        }
        let mut console = fast_common::Console::open(fleet.ws[0]);
        // A YMODEM host is interactive. A delayed second TCP write must not
        // consume an entire simulated receiver timeout on an unpaced board.
        console.stream.set_nodelay(true).unwrap();
        let mut replies = Vec::new();
        let mut steps = vec![
            (b"ry quiet\n".to_vec(), "C"),
            (vec![24, 24], "\x06"),
            (b"ry quiet\n".to_vec(), "C"),
        ];
        let header = ymodem_packet(0, b"/sd/parity.bin\0\x35");
        if rejection {
            steps.extend([(header, "\x15"), (vec![24, 24], "\x06")]);
        } else {
            steps.extend([
                (header, "\x06C"),
                (ymodem_packet(1, b"G21\n\0"), "\x06"),
                (ymodem_packet(1, b"G21\n\0"), "\x06"),
                (vec![4], "\x06C"),
                (ymodem_packet(0, b""), "\x06"),
            ]);
        }
        steps.push((b"M114\n".to_vec(), "\n"));
        for (request, suffix) in steps {
            let start = console.text.len();
            for chunk in request.chunks(100) {
                console.send_frame(2, chunk).unwrap();
            }
            let limit = Instant::now() + Duration::from_secs(12);
            while !console.text[start..].ends_with(suffix) && Instant::now() < limit {
                fleet.follow(20_000, 5);
                console.read();
                std::thread::sleep(Duration::from_millis(1));
                if console.text[start..].contains("error:") {
                    break;
                }
            }
            let reply = &console.text[start..];
            println!("{}", json!({"type":"result","mode":mode,"step":replies.len(),"reply":reply}));
            replies.push(reply.to_owned());
            if !reply.ends_with(suffix) {
                break;
            }
        }
        assert!(fleet.stop());
        let file = std::fs::read(card.0.join("board0/sd/parity.bin")).ok();
        runs.push((replies, file));
    }
    if rejection {
        assert_eq!(runs[0].0.len(), 6);
        assert!(runs[0].1.is_none());
    } else {
        assert_eq!(runs[0].0.len(), 9);
        assert_eq!(runs[0].1.as_deref(), Some(&b"G21\n\0"[..]));
    }
    assert!(runs[0].0.last().unwrap().contains("C: X:"));
    assert_eq!(runs[0], runs[1]);
}

/// A level already present when a move starts cannot be detected by an edge callback.
#[test]
#[ignore = "staged boards, network console and simulated limit input"]
fn held_hard_limit_and_recovery() {
    use bench_wire::request::InputLevel;
    use std::time::{Duration, Instant};

    let files = live::generated_card(&live::definition("mill_3axis_300"), &|c| {
        let start = c.find("[endstops]").expect("mill switches");
        let end = start + c[start..].find("\n[").expect("next section");
        format!("{}[endstops]\ncommon.debounce_ms = 20\nmaxz.enable = true\nmaxz.pin = PH15!\n\
                 maxz.axis = Z\nmaxz.homing_direction = home_to_max\nmaxz.limit_enable = true\n{}",
                &c[..start], &c[end..])
    });
    let mut outcomes = Vec::new();
    for mode in [Exact, Fast] {
        let card = Card(live::card_root(&format!("held-hard-limit-{mode:?}"), &files));
        let exe = if mode == Exact { live::firmware() } else { fast_common::fastboard() };
        let mut fleet = fast_common::start_one(&exe, &card.0, mode, 39365 + u64::from(mode == Fast));
        fleet.channels[0].keep = true;
        let deadline = Instant::now() + Duration::from_secs(120);
        while !fleet.wait_http_all(Duration::from_millis(200)) {
            assert!(Instant::now() < deadline, "boot timeout");
            fleet.follow(200_000, 20);
        }
        fleet.channels[0].request_hello();
        fleet.follow(100_000, 50);
        let pin = live::pin_number(&live::declarations(&fleet.channels[0].log), "PH15");
        let mut console = fast_common::Console::open(fleet.ws[0]);
        let mut stages = Vec::new();
        for (input, commands, duration) in [
            (Some(InputLevel::Low), vec!["G21", "G91"], 500_000),
            (None, vec!["G1 Z10 F600", "M400", "M114"], 2_000_000),
            (None, vec!["G1 Z1", "M400", "M114"], 600_000),
            (Some(InputLevel::High), vec!["M114"], 500_000),
            (None, vec!["M999", "G91", "G1 Z1 F600", "M400", "M114"], 1_500_000),
        ] {
            let ch = &mut fleet.channels[0];
            let start = ch.log.len();
            let now = ch.seen.max_time_us;
            if let Some(level) = input {
                ch.override_input(pin, level, now);
            }
            console.send(&commands);
            while fleet.channels[0].seen.max_time_us < now + duration {
                assert!(Instant::now() < deadline, "{mode:?} stalled: {}", console.text);
                fleet.follow(10_000, 3);
                console.read();
            }
            let records = &fleet.channels[0].log[start..];
            let steps = records.iter().filter(|r| r.kind == STEP && r.index == 2).count() as i64;
            stages.push(steps + fast_common::net_steps(records)[2].abs());
        }
        let dropped = kinds(&fleet.channels[0].log)[usize::from(DROPPED)];
        assert!(fleet.stop());
        println!("{}", json!({"type":"result","case":"held_hard_limit","mode":mode,
                              "z_steps":stages,"replies":console.text,"dropped":dropped}));
        outcomes.push((stages, dropped, console.text));
    }
    for (steps, dropped, text) in outcomes {
        assert_eq!(dropped, 0);
        assert_eq!(steps[0], 0);
        assert!((1..=120).contains(&steps[1]), "20 ms debounce at 10 mm/s: {steps:?}");
        assert_eq!(&steps[2..], &[0, 0, 400]);
        assert!(text.contains("!!") || text.contains("error:Alarm lock"), "{text}");
    }
}

/// Positive controls for the same unchanged cards that refuse the cold-start move.
/// G28.3 sets a known reference on the delta boards. It does not test physical homing.
#[test]
#[ignore = "staged boards, network console and a simulated kill release"]
fn paired_recovery_motion() {
    let mut failures = Vec::new();
    let mut count = 0;
    for (i, t) in bench_config::MACHINE_TEMPLATES.iter().enumerate() {
        let (setup, prepare) = if t.config_ini.contains("common.delta_homing = true") {
            (Trial::ObserveRefusal, "G28.3 X0 Y0 Z0")
        } else if t.config_ini.contains("[kill button]\nenable = true\npin = PJ8!") {
            (Trial::ReleaseInvertedKill, "M999")
        } else {
            continue;
        };
        let mut files = vec![("config.ini".to_owned(), t.config_ini.to_owned())];
        if let Some(sim) = t.simulation_ini {
            files.push(("simulation.ini".to_owned(), sim.to_owned()));
        }
        let mut program = vec![prepare];
        program.extend_from_slice(PROGRAM);
        let id = t.template_id;
        let salt = 39100 + 2 * u64::try_from(i).unwrap();
        let [a, b] = [Exact, Fast].map(|mode| {
            std::panic::catch_unwind(|| trial(id, mode, &files, salt + u64::from(mode == Fast), &program, setup))
        });
        let matched = match (a, b) {
            (Ok(x), Ok(y)) => x == y && x.1.iter().any(|a| a.2 > 0 && a.3 > 0),
            _ => false,
        };
        println!("{}", json!({"type":"summary","template":id,"recovery":prepare,"matched":matched}));
        count += 1;
        if !matched {
            failures.push(id);
        }
    }
    assert_eq!(count, 8);
    assert!(failures.is_empty(), "recovery motion differences {failures:?}");
}
