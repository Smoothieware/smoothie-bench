use super::{
    free_ports, get_json, http_answers, request, request_shutdown, signal_child_of, start, wait_for,
    wait_for_shutdown,
};
use futures_util::{SinkExt, StreamExt};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

#[test]
#[ignore = "needs the pinned firmware and the simulator executable"]
fn sigterm_closes_clients_and_finishes_a_live_recording() {
    let data = std::env::temp_dir().join(format!("sb-shutdown-cli-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let machine = "hybrid_mill_extruder";
    fs::write(
        data.join("machines").join(format!("{machine}.toml")),
        include_str!("../../../bench_config/templates/hybrid_mill_extruder/machine.toml"),
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x7efe), free_ports(2, 0x7ef1));
    let mut server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            machine.into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
        ],
    );
    let session = format!("/api/v1/sessions/live_{machine}");
    let firmware_path = "/api/v1/processes/fw_board0";
    let simulator_path = format!("/api/v1/processes/sim_{machine}");
    wait_for("the real board's firmware stream", Duration::from_secs(30), || {
        get_json(api, &format!("{session}/stream"))
            .and_then(|stream| stream["items"][0]["records_total"].as_u64())
            .is_some_and(|records| records > 50)
    });
    let pids = [firmware_path, simulator_path.as_str()]
        .map(|path| get_json(api, path).unwrap()["pid"].as_u64().unwrap());
    let recording = format!("{session}/recording");
    let gate = request(api, "/api/v1/server/shutdown", Some("{}")).unwrap();
    assert!(gate.starts_with("HTTP/1.1 404 "), "{gate}");
    assert!(request(api, &recording, Some(r#"{"action":"start","name":"shutdown"}"#))
        .unwrap()
        .starts_with("HTTP/1.1 204 "));
    wait_for("raw firmware records in the recording", Duration::from_secs(5), || {
        get_json(api, &recording)
            .and_then(|status| status["status"]["records"].as_u64())
            .is_some_and(|records| records > 10)
    });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let url = format!("ws://127.0.0.1:{api}/api/v1/ws");
        let (mut client, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        let (mut ungreeted, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        client
            .send(Message::Text(r#"{"type":"hello","client":"shutdown","api_version":1}"#.into()))
            .await
            .unwrap();
        assert!(matches!(client.next().await, Some(Ok(Message::Text(_)))));
        request_shutdown(&server.0);
        for socket in [&mut client, &mut ungreeted] {
            let frame = tokio::time::timeout(Duration::from_secs(2), socket.next()).await.unwrap();
            let Some(Ok(Message::Close(Some(close)))) = frame else { panic!("{frame:?}") };
            assert_eq!(u16::from(close.code), 1001);
        }
    });
    let started = Instant::now();
    assert!(wait_for_shutdown(&mut server.0));
    assert!(started.elapsed() < Duration::from_secs(12));
    assert!(pids.into_iter().all(|pid| !Path::new(&format!("/proc/{pid}")).exists()));
    let file = fs::File::open(data.join("recordings/shutdown.sbrec")).unwrap();
    let recording = bench_wire::sbrec::read(file).unwrap();
    assert!(recording.index.is_some() && !recording.truncated && !recording.lossy);
    assert!(recording.entries.iter().any(|entry| entry.kind == bench_wire::sbrec::entry::FROM_FIRMWARE));
    assert!(recording.entries.iter().any(|entry| entry.kind == bench_wire::sbrec::entry::GENERATION_END));
    let marker: toml::Value =
        fs::read_to_string(data.join("fleet/board0/state/clean-stop")).unwrap().parse().unwrap();
    assert_eq!(marker["generation"].as_integer(), Some(1));
    assert_eq!(marker["exit_code"].as_integer(), Some(0));
    let journal = data.join(format!("journals/{machine}"));
    let checkpoint: serde_json::Value =
        serde_json::from_slice(&fs::read(journal.join("checkpoint-final.sbck")).unwrap()).unwrap();
    assert_eq!(checkpoint["snapshot"]["machine_id"], machine);
    assert_eq!(checkpoint["journal_next_offset"], fs::metadata(journal.join("session.sbsj")).unwrap().len());
    fs::remove_dir_all(data).unwrap();
}

#[test]
#[ignore = "needs the pinned firmware, simulator and renderer executables"]
fn http_deadlines_and_repeated_signals_stop_the_owned_fleet() {
    let data = std::env::temp_dir().join(format!("sb-shutdown-http-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let machine = "hybrid_mill_extruder";
    fs::write(
        data.join("machines").join(format!("{machine}.toml")),
        include_str!("../../../bench_config/templates/hybrid_mill_extruder/machine.toml"),
    )
    .unwrap();
    let config = data.join("settings.toml");
    fs::write(
        &config,
        "[api]\nallow_shutdown_endpoint = true\n[shutdown]\nboard_ms = 125\nsimulator_ms = 250\n",
    )
    .unwrap();
    let (api, base) = (free_ports(1, 0x7eee), free_ports(2, 0x7ee1));
    let args = [
        "--config".into(),
        config.display().to_string(),
        "--simulate".into(),
        machine.into(),
        "--board".into(),
        "--board-port-base".into(),
        base.to_string(),
    ];
    let mut server = start(&data, api, &args);
    let paths = [
        "/api/v1/processes/fw_board0".into(),
        format!("/api/v1/processes/sim_{machine}"),
        "/api/v1/processes/renderer".into(),
    ];
    let read_pids =
        || paths.each_ref().map(|path| get_json(api, path).and_then(|state| state["pid"].as_u64()));
    wait_for("all three owned children", Duration::from_secs(30), || read_pids().iter().all(Option::is_some));
    let pids = read_pids().map(Option::unwrap);
    let settings = get_json(api, "/api/v1/settings").unwrap();
    assert_eq!(settings["api"]["allow_shutdown_endpoint"], true);
    assert_eq!(settings["shutdown"]["board_ms"], 125);
    assert_eq!(settings["shutdown"]["simulator_ms"], 250);

    let mut duplicate = start(&data, free_ports(1, 0x7eaa), &[]);
    wait_for("the duplicate server to release its claim", Duration::from_secs(5), || {
        duplicate.0.try_wait().unwrap().is_some()
    });
    assert!(!duplicate.0.try_wait().unwrap().unwrap().success());
    for pid in &pids[..2] {
        signal_child_of(&server.0, *pid, libc::SIGSTOP);
    }
    let started = Instant::now();
    let accepted = request(api, "/api/v1/server/shutdown", Some("{}")).unwrap();
    assert!(accepted.starts_with("HTTP/1.1 202 "), "{accepted}");
    // Two control exchanges can take two seconds each. The two configured process waits together take 375 ms.
    assert!(wait_for_shutdown(&mut server.0));
    assert!(started.elapsed() < Duration::from_millis(5700), "{:?}", started.elapsed());
    let gone = |pid| !Path::new(&format!("/proc/{pid}")).exists();
    assert!(pids.into_iter().all(gone));
    assert!(!data.join("fleet/board0/state/clean-stop").exists());
    assert!(!data.join(format!("journals/{machine}/checkpoint-final.sbck")).exists());

    let mut server = start(&data, api, &args);
    wait_for("the recovered firmware and simulator", Duration::from_secs(30), || {
        read_pids().iter().all(Option::is_some)
    });
    let pids = read_pids().map(Option::unwrap);
    for pid in pids {
        signal_child_of(&server.0, pid, libc::SIGSTOP);
    }
    request_shutdown(&server.0);
    wait_for("the shutdown to close its API listener", Duration::from_secs(2), || !http_answers(api));
    assert!(server.0.try_wait().unwrap().is_none());
    let escalated = Instant::now();
    // SAFETY: this is the running server started and owned by this test.
    #[allow(unsafe_code)]
    let signalled = unsafe { libc::kill(i32::try_from(server.0.id()).unwrap(), libc::SIGINT) };
    assert_eq!(signalled, 0);
    wait_for("the escalated server exit", Duration::from_secs(2), || server.0.try_wait().unwrap().is_some());
    assert_eq!(server.0.try_wait().unwrap().unwrap().code(), Some(130));
    assert!(escalated.elapsed() < Duration::from_secs(2));
    assert!(pids.into_iter().all(gone));

    let mut recovered = start(&data, api, &args);
    wait_for("the resumed API", Duration::from_secs(30), || read_pids().iter().all(Option::is_some));
    let pids = read_pids().map(Option::unwrap);
    recovered.0.kill().unwrap();
    assert!(!recovered.0.wait().unwrap().success());
    let journal = data.join(format!("journals/{machine}"));
    wait_for("the simulator's control EOF checkpoint", Duration::from_secs(3), || {
        journal.join("checkpoint-final.sbck").is_file()
    });
    wait_for("children of the crashed main to finish", Duration::from_secs(3), || {
        pids.into_iter().all(|pid| {
            fs::read_to_string(format!("/proc/{pid}/status")).map_or(true, |status| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix("State:"))
                    .is_some_and(|s| s.trim().starts_with('Z'))
            })
        })
    });
    let mut recovered = start(&data, api, &args);
    wait_for("the API after abrupt main exit", Duration::from_secs(30), || {
        read_pids().iter().all(Option::is_some)
    });
    request_shutdown(&recovered.0);
    assert!(wait_for_shutdown(&mut recovered.0));
    fs::remove_dir_all(data).unwrap();
}

#[test]
#[ignore = "needs the simulator executable"]
fn save_workpiece_on_exit_writes_the_part_when_the_server_stops() {
    let data = std::env::temp_dir().join(format!("sb-save-on-exit-{}", std::process::id()));
    fs::create_dir_all(data.join("machines")).unwrap();
    let machine = "hybrid_mill_extruder";
    fs::write(
        data.join("machines").join(format!("{machine}.toml")),
        include_str!("../../../bench_config/templates/hybrid_mill_extruder/machine.toml"),
    )
    .unwrap();
    let stock = data.join("stock.json");
    fs::write(
        &stock,
        r#"{"id":"saved_block","name":"Saved block","shape":{"kind":"box","size_mm":[10.0,10.0,5.0]},"origin_in_machine_mm":[0.0,0.0,0.0],"material":"aluminium_6061","pitch_mm":0.5,"resolution_mode":"optimized"}"#,
    )
    .unwrap();
    let saved = data.join("out").join("saved.sbwp");
    fs::create_dir_all(saved.parent().unwrap()).unwrap();
    let api = free_ports(1, 0x7efa);
    let mut server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            machine.into(),
            "--stock".into(),
            stock.to_string_lossy().into_owned(),
            "--save-workpiece-on-exit".into(),
            saved.to_string_lossy().into_owned(),
        ],
    );
    let session = format!("/api/v1/sessions/live_{machine}");
    wait_for("the stock", Duration::from_secs(30), || {
        get_json(api, &format!("{session}/workpieces/saved_block")).is_some()
    });
    request_shutdown(&server.0);
    assert!(wait_for_shutdown(&mut server.0));
    let bytes = fs::read(&saved).expect("the workpiece was saved on exit");
    assert!(bytes.len() > 16, "{} bytes", bytes.len());
    fs::remove_dir_all(&data).unwrap();
}
