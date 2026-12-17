//! Part of `live_cli`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

pub(super) fn observe_force_and_release(api: u16) -> std::thread::JoinHandle<()> {
    use bench_types::api::{ClientMessage, InputSource, ServerMessage, Topic};
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let (ready, subscribed) = std::sync::mpsc::sync_channel(1);
    let observer = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            tokio::time::timeout(Duration::from_secs(30), async {
                let (mut socket, _) =
                    tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{api}/api/v1/ws"))
                        .await
                        .unwrap();
                let hello = ClientMessage::Hello { client: "live-input-test".into(), api_version: 1 };
                socket.send(Message::Text(serde_json::to_string(&hello).unwrap())).await.unwrap();
                let subscribe = ClientMessage::Subscribe {
                    id: "inputs".into(),
                    topics: vec![Topic::Inputs { session_id: "live_mill_3axis_300".into() }],
                };
                let mut last_seq = 0;
                let mut forced_seen = false;
                while let Some(frame) = socket.next().await {
                    let Message::Text(text) = frame.unwrap() else { continue };
                    match serde_json::from_str::<ServerMessage>(&text).unwrap() {
                        ServerMessage::Welcome { .. } => {
                            socket
                                .send(Message::Text(serde_json::to_string(&subscribe).unwrap()))
                                .await
                                .unwrap();
                        }
                        ServerMessage::InputState { seq, inputs, .. } => {
                            assert_eq!(seq, last_seq + 1);
                            last_seq = seq;
                            let pin = inputs.iter().find(|row| row.pin == "PI1").expect("PI1 is modelled");
                            if seq == 1 {
                                assert_eq!(pin.source, InputSource::Model);
                                ready.send(()).unwrap();
                            } else if pin.source == InputSource::User {
                                assert_eq!(pin.level, Some(0));
                                forced_seen = true;
                            } else if pin.source == InputSource::Firmware {
                                assert!(forced_seen, "release followed the forced-low transition");
                                assert_eq!(pin.level, None);
                                println!(
                                    "Input subscription delivered forced low and firmware idle in order"
                                );
                                return;
                            }
                        }
                        ServerMessage::InputGap { .. } | ServerMessage::Error { .. } => {
                            panic!("unexpected input stream frame: {text}");
                        }
                        _ => {}
                    }
                }
                panic!("input subscription closed before the release");
            })
            .await
            .expect("input subscription timed out");
        });
    });
    subscribed.recv_timeout(Duration::from_secs(10)).expect("initial WebSocket input state");
    observer
}

#[test]
#[ignore = "needs the real firmware"]
pub(super) fn cli_board_flag_homes_and_autostart_restarts_the_board() {
    let data = std::env::temp_dir().join(format!("sb-live-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("machines")).unwrap();
    std::fs::write(
        data.join("machines/mill_3axis_300.toml"),
        include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0xa11), free_ports(2, 0xb0a));
    let path = "/api/v1/sessions/live_mill_3axis_300/state";

    let mut server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            "mill_3axis_300".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    wait_for("the board's HTTP port", Duration::from_secs(90), || http_answers(base));
    wait_for("the session state", Duration::from_secs(30), || get_json(api, path).is_some());
    assert!(data.join("fleet/board0/sd/config.ini").is_file(), "generated config.ini on the empty card");
    let console = ws_console(base + 1, &["$H"], Duration::from_secs(5));
    wait_for("homing in the API state", Duration::from_mins(4), || {
        get_json(api, path).is_some_and(|s| homed(&s) == [true, true, true])
    });
    let state = get_json(api, path).expect("state");
    println!("CLI homed state counters={} console={console:?}", state["counters"]);
    assert!(state["counters"]["overrides"].as_u64().unwrap_or(0) > 0, "endstop overrides written");
    assert_live_clock_cap(api, path, Instant::now(), board_clocks(api, path));

    let renderer_path = "/api/v1/processes/renderer";
    wait_for("the supervised renderer", Duration::from_secs(15), || {
        get_json(api, renderer_path)
            .is_some_and(|process| process["state"] == "running" && process["pid"].is_u64())
    });

    let playback_path = "/api/v1/sessions/live_mill_3axis_300/playback";
    let paused = request_json(api, playback_path, Some(r#"{"is_paused":true}"#)).expect("pause accepted");
    assert_eq!(paused["is_paused"], true);
    wait_for("the simulator to publish the pause", Duration::from_secs(10), || {
        get_json(api, path).is_some_and(|state| state["session"]["is_paused"] == true)
    });
    let (_, paused_grant) = board_clocks(api, path);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(board_clocks(api, path).1, paused_grant, "grants advanced while paused");
    let live_event_step = request(api, playback_path, Some(r#"{"step":{"events":1}}"#)).unwrap();
    assert!(live_event_step.starts_with("HTTP/1.1 409 "), "{live_event_step}");
    let step_us = 137_000;
    let step_request = format!(r#"{{"step":{{"sim_time_us":{step_us}}}}}"#);
    let stepped = request_json(api, playback_path, Some(&step_request)).expect("live step accepted");
    assert_eq!(stepped["is_paused"], true);
    let target = paused_grant + step_us;
    wait_for("the firmware to reach the exact step limit", Duration::from_secs(10), || {
        let (clock, grant) = board_clocks(api, path);
        assert!(grant <= target, "granted beyond the live step limit");
        clock >= target && grant == target
    });
    std::thread::sleep(Duration::from_millis(500));
    let before_resume = board_clocks(api, path);
    assert_eq!(before_resume.1, target, "grants continued after the live step");
    assert_eq!(get_json(api, path).unwrap()["session"]["is_paused"], true);
    println!("Live playback step: firmware grant advanced from {paused_grant} to {target} microseconds");
    let resumed_at = Instant::now();
    let resumed = request_json(api, playback_path, Some(r#"{"is_paused":false}"#)).expect("resume accepted");
    assert_eq!(resumed["is_paused"], false);
    assert_live_clock_cap(api, path, resumed_at, before_resume);
    let simulator_path = "/api/v1/processes/sim_mill_3axis_300";
    let firmware_path = "/api/v1/processes/fw_board0";
    let simulator = get_json(api, simulator_path).expect("simulator process");
    let firmware = get_json(api, firmware_path).expect("firmware process");
    assert_eq!(firmware["state"], "running");
    assert!(firmware["pid"].is_u64());
    for restart in 1..=6 {
        let renderer = get_json(api, renderer_path).expect("renderer process");
        signal_child_of(&server.0, renderer["pid"].as_u64().unwrap(), libc::SIGKILL);
        wait_for("the renderer crash policy", Duration::from_secs(15), || {
            get_json(api, renderer_path).is_some_and(|process| {
                if restart <= 5 {
                    process["state"] == "running"
                        && process["pid"].is_u64()
                        && process["pid"] != renderer["pid"]
                        && process["restarts"] == restart
                } else {
                    process["state"] == "failed" && process["pid"].is_null() && process["restarts"] == 5
                }
            })
        });
    }
    let response = request(api, &format!("{renderer_path}/restart"), Some("")).expect("restart reply");
    assert!(response.starts_with("HTTP/1.1 202 "), "{response}");
    wait_for("operator renderer restart", Duration::from_secs(15), || {
        get_json(api, renderer_path).is_some_and(|process| {
            process["state"] == "running" && process["pid"].is_u64() && process["restarts"] == 6
        })
    });
    assert_eq!(get_json(api, simulator_path).unwrap()["pid"], simulator["pid"]);
    assert_eq!(get_json(api, firmware_path).unwrap()["pid"], firmware["pid"]);
    assert!(http_answers(base));

    // Homing can leave the planner at a fractional step. Establish an exact
    // firmware coordinate so the expected move counts are unambiguous.
    let origin = ws_console(base + 1, &["G90", "G92 X0"], Duration::from_secs(5));
    assert!(!origin.to_lowercase().contains("error"), "{origin:?}");
    let initial = x_actuator_totals(&get_json(api, path).expect("state before recovery motion"))
        .expect("X actuator counters");
    let console = ws_console(base + 1, &["G1 X10 F60", "G1 X0 F60"], Duration::from_secs(5));
    assert!(!console.to_lowercase().contains("error"), "{console:?}");
    let mut at_crash = None;
    wait_for("an incomplete outbound move", Duration::from_secs(15), || {
        at_crash = get_json(api, path)
            .as_ref()
            .and_then(x_actuator_totals)
            .filter(|&(_, forward, backward)| forward > initial.1 && backward == initial.2);
        at_crash.is_some()
    });
    let at_crash = at_crash.expect("motion at crash");
    let move_steps = 4_000; // 10 mm at 400 steps/mm in the bundled mill definition.
    assert!(at_crash.1 < initial.1 + move_steps, "outbound move ended before the crash");
    println!("CLI motion at crash initial={initial:?} at_crash={at_crash:?} console={console:?}");
    signal_child_of(&server.0, simulator["pid"].as_u64().expect("simulator pid"), libc::SIGKILL);
    wait_for("the replacement simulator", Duration::from_mins(1), || {
        get_json(api, simulator_path).is_some_and(|process| {
            process["state"] == "running"
                && process["pid"].is_u64()
                && process["pid"] != simulator["pid"]
                && process["restarts"].as_u64() > simulator["restarts"].as_u64()
        })
    });
    let replacement = get_json(api, simulator_path).expect("replacement simulator");
    let mut first_time = None;
    wait_for("simulation time to advance after recovery", Duration::from_mins(1), || {
        let Some(time) = get_json(api, path).and_then(|state| state["sim_time_us"].as_u64()) else {
            return false;
        };
        time > *first_time.get_or_insert(time)
    });
    let recovered_firmware = get_json(api, firmware_path).expect("firmware after simulator restart");
    assert_eq!(recovered_firmware["state"], "running");
    assert_eq!(recovered_firmware["pid"], firmware["pid"]);
    assert_eq!(recovered_firmware["restarts"], firmware["restarts"]);
    assert!(http_answers(base));
    let expected = (initial.0, initial.1 + move_steps, initial.2 + move_steps);
    let mut completed_at = None;
    let deadline = Instant::now() + Duration::from_secs(75);
    let recovered = loop {
        if let Some(state) = get_json(api, path) {
            let totals = x_actuator_totals(&state);
            let check = &state["machine"]["last_check"];
            if let Some(totals) = totals {
                assert!(
                    totals.1 <= expected.1 && totals.2 <= expected.2,
                    "unexpected extra steps: {totals:?}"
                );
                if totals == expected {
                    let completed =
                        *completed_at.get_or_insert(state["sim_time_us"].as_u64().expect("simulation time"));
                    if check["sim_time_us"].as_u64().is_some_and(|time| time >= completed)
                        && check["totals_match"] == true
                        && check["outcome"] == "matched"
                    {
                        break state;
                    }
                }
            }
            assert!(
                Instant::now() < deadline,
                "recovery motion expected {expected:?}, observed {totals:?}; completed at {completed_at:?}; checkpoint {check}"
            );
        }
        assert!(Instant::now() < deadline, "session state unavailable after simulator recovery");
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(recovered["counters"]["dropped"], 0, "record loss after recovery");
    println!(
        "CLI recovered simulator={} firmware={} initial_steps={initial:?} at_crash={at_crash:?} final_steps={expected:?}",
        replacement["pid"], firmware["pid"]
    );
    let renderer = get_json(api, renderer_path).expect("renderer process");
    assert_shutdown_order(
        &mut server.0,
        api,
        renderer["pid"].as_u64().unwrap(),
        replacement["pid"].as_u64().unwrap(),
        firmware["pid"].as_u64().unwrap(),
    );
    wait_for("the firmware to release its ports", Duration::from_secs(20), || !http_answers(base));

    // Leave a newer working copy, as an interrupted image-backed run would.
    let board = data.join("fleet/board0");
    let definition_path = board.join("board.toml");
    let mut definition: BoardDefinition =
        toml::from_str(&fs::read_to_string(&definition_path).unwrap()).unwrap();
    definition.sd = SdBacking::Image { size_mib: 64 };
    card_images::create(&board, 64).unwrap();
    fs::write(definition_path, toml::to_string_pretty(&definition).unwrap()).unwrap();
    fs::write(board.join("sd/recovery.txt"), b"newer than the image").unwrap();
    card_images::mark_changed(&board).unwrap();

    // Autostart uses the stored definition and recovers the card before starting firmware.
    let mut again = start(&data, api, &[]);
    wait_for("the autostarted board's HTTP port", Duration::from_secs(90), || http_answers(base));
    wait_for("the autostarted session", Duration::from_secs(30), || get_json(api, path).is_some());
    let state = get_json(api, path).expect("state");
    println!("CLI autostart session={}", state["session"]);
    assert_eq!(state["machine_id"], "mill_3axis_300");
    assert_eq!(fs::read(board.join("sd/recovery.txt")).unwrap(), b"newer than the image");
    let image = card_images::image_path(&board);
    let original_inode = fs::metadata(&image).unwrap().ino();
    let saved = ws_console(base + 1, &["M500"], Duration::from_secs(5));
    let override_path = board.join("sd/config-override");
    assert!(override_path.is_file(), "firmware did not save its configuration: {saved:?}");
    let saved_bytes = fs::read(&override_path).unwrap();
    let image_snapshot = data.join("image-snapshot");
    fs::create_dir_all(image_snapshot.join("sd")).unwrap();
    wait_for("periodic SD image write-back", Duration::from_secs(10), || {
        fs::metadata(&image).unwrap().ino() != original_inode
    });
    fs::copy(&image, card_images::image_path(&image_snapshot)).unwrap();
    card_images::extract(&image_snapshot, false).unwrap();
    assert_eq!(fs::read(image_snapshot.join("sd/config-override")).unwrap(), saved_bytes);
    request_shutdown(&again.0);
    assert!(wait_for_shutdown(&mut again.0), "second smoothie-bench stopped on SIGTERM");
    wait_for("the firmware to release its ports again", Duration::from_secs(20), || !http_answers(base));
    assert!(!card_images::is_open(&board), "shutdown left the card marked open");
    card_images::extract(&board, false).unwrap();
    assert_eq!(fs::read(&override_path).unwrap(), saved_bytes);
    assert_eq!(fs::read(board.join("sd/recovery.txt")).unwrap(), b"newer than the image");
    let _ = std::fs::remove_dir_all(&data);
}

/// The read-only `/demo` volume on a board whose card is a FAT32 image: the firmware sees the working folder, so
/// `/demo` answers there too, and the demo files never reach the image.
#[test]
#[ignore = "needs the real firmware"]
pub(super) fn cli_demo_volume_on_an_image_backed_board() {
    let data = std::env::temp_dir().join(format!("sb-live-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("machines")).unwrap();
    std::fs::write(
        data.join("machines/mill_3axis_300.toml"),
        include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0xa12), free_ports(2, 0xb0b));
    let flags = ["--simulate".into(), "mill_3axis_300".into(), "--board".into(), "--board-port-base".into(), base.to_string()];
    let mut first = start(&data, api, &flags);
    wait_for("the board's HTTP port", Duration::from_secs(90), || http_answers(base));
    request_shutdown(&first.0);
    assert!(wait_for_shutdown(&mut first.0), "first smoothie-bench stopped on SIGTERM");
    wait_for("the firmware to release its ports", Duration::from_secs(20), || !http_answers(base));

    let board = data.join("fleet/board0");
    let definition_path = board.join("board.toml");
    let mut definition: BoardDefinition =
        toml::from_str(&fs::read_to_string(&definition_path).unwrap()).unwrap();
    definition.sd = SdBacking::Image { size_mib: 64 };
    card_images::create(&board, 64).unwrap();
    fs::write(definition_path, toml::to_string_pretty(&definition).unwrap()).unwrap();
    card_images::mark_changed(&board).unwrap();

    let mut again = start(&data, api, &[]);
    wait_for("the image-backed board's HTTP port", Duration::from_secs(90), || http_answers(base));
    let demo_file = "/demo/gcode/3/center/contour/aluminum-6061-block-100-x-100-x-20.nc";
    let shown = ws_console(base + 1, &["ls /demo/gcode", &format!("cat {demo_file}")], Duration::from_secs(10));
    println!("CLI demo volume on the image-backed board: {shown:?}");
    assert!(shown.contains("smoothie-bench demo G-code"), "demo file unreadable: {shown:?}");
    assert!(data.join("fleet/demo/gcode/3/center/contour/aluminum-6061-block-100-x-100-x-20.nc").is_file());
    assert!(!board.join("sd/demo").exists(), "demo leaked into the working folder");
    let image = card_images::image_path(&board);
    let original_inode = fs::metadata(&image).unwrap().ino();
    let _ = ws_console(base + 1, &["M500"], Duration::from_secs(5));
    wait_for("periodic SD image write-back", Duration::from_secs(10), || {
        fs::metadata(&image).unwrap().ino() != original_inode
    });
    let snapshot = data.join("image-snapshot");
    fs::create_dir_all(snapshot.join("sd")).unwrap();
    fs::copy(&image, card_images::image_path(&snapshot)).unwrap();
    card_images::extract(&snapshot, false).unwrap();
    assert!(snapshot.join("sd/config.ini").is_file(), "the image holds the card");
    assert!(!snapshot.join("sd/demo").exists(), "demo leaked into the card image");
    request_shutdown(&again.0);
    assert!(wait_for_shutdown(&mut again.0), "second smoothie-bench stopped on SIGTERM");
    let _ = std::fs::remove_dir_all(&data);
}
