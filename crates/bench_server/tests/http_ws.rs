//! The WebSocket of the M2 API slice (plan 03 step 3.12) over real TCP on port 0: hello and welcome, a
//! `machine_state` subscription receiving published snapshots, the hello timeout, and slow-client eviction.
mod common;

use axum::http::{Method, StatusCode};
use bench_server::http::serve;
use bench_server::http::session::CommandSink;
use bench_types::api::{close_code, ClientMessage, ServerMessage, Topic};
use bench_types::resolution::{JobState, JobView};
use bench_types::snapshot::{CommandError, ControlCommand, Snapshot};
use bench_types::LogEvent;
use common::api::call;
use common::{fixture, snapshot, Fixture};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn start(fx: &Fixture) -> (SocketAddr, tokio::sync::oneshot::Sender<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let state = Arc::clone(&fx.state);
    tokio::spawn(async move {
        serve(listener, state, async move {
            let _ = stopped.await;
        })
        .await
        .unwrap();
    });
    (address, stop)
}

async fn connect(address: SocketAddr) -> Client {
    tokio_tungstenite::connect_async(format!("ws://{address}/api/v1/ws")).await.unwrap().0
}

async fn send(client: &mut Client, message: &ClientMessage) {
    client.send(Message::Text(serde_json::to_string(message).unwrap())).await.unwrap();
}

async fn next(client: &mut Client) -> ServerMessage {
    loop {
        let frame =
            tokio::time::timeout(Duration::from_secs(5), client.next()).await.unwrap().unwrap().unwrap();
        if let Message::Text(text) = frame {
            return serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        }
    }
}

async fn hello(client: &mut Client) {
    send(client, &ClientMessage::Hello { client: "test".into(), api_version: 1 }).await;
    assert!(matches!(next(client).await, ServerMessage::Welcome { api_version: 1, .. }));
}

fn subscribe(id: &str, session_id: &str) -> ClientMessage {
    ClientMessage::Subscribe {
        id: id.into(),
        topics: vec![Topic::MachineState { session_id: session_id.into(), hz: None }],
    }
}

#[tokio::test]
async fn subscription_receives_published_snapshots() {
    let fx = fixture("ws-snap", |_| {});
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    hello(&mut client).await;
    send(&mut client, &subscribe("missing", "nope")).await;
    match next(&mut client).await {
        ServerMessage::Error { id, error } => {
            assert_eq!((id.as_deref(), error.code.as_str()), (Some("missing"), "session_not_found"));
        }
        other => panic!("{other:?}"),
    }
    send(&mut client, &subscribe("a", "live_mill")).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { ref id, .. } if id == "a"));
    // The replay starts: the simulator publishes snapshots.
    fx.snapshots.send_replace(Some(Arc::new(snapshot(1, 0, 0))));
    match next(&mut client).await {
        ServerMessage::MachineState { seq, snapshot, .. } => assert_eq!((seq, snapshot.snapshot_id), (1, 1)),
        other => panic!("{other:?}"),
    }
    fx.snapshots.send_replace(Some(Arc::new(snapshot(2, 0, 0))));
    match next(&mut client).await {
        ServerMessage::MachineState { seq, snapshot, .. } => assert_eq!((seq, snapshot.snapshot_id), (2, 2)),
        other => panic!("{other:?}"),
    }
    send(&mut client, &ClientMessage::Ping { t: 1.5 }).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Pong { t } if (t - 1.5).abs() < 1e-12));
    client.close(None).await.unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        let gone = fx.logger.events().iter().any(
            |(_, e)| matches!(e, LogEvent::WsClientDisconnected { reason, .. } if reason == "client_closed"),
        );
        if gone {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let events = fx.logger.events();
    assert!(events.iter().any(
        |(_, e)| matches!(e, LogEvent::WsClientConnected { peer, .. } if peer.starts_with("127.0.0.1:"))
    ));
    assert!(events
        .iter()
        .any(|(_, e)| matches!(e, LogEvent::WsClientDisconnected { sent, .. } if *sent >= 5)));
}

#[tokio::test]
async fn recurring_warnings_with_the_same_message_have_distinct_ids() {
    let fx = fixture("ws-warning-occurrences", |_| {});
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    hello(&mut client).await;
    send(
        &mut client,
        &ClientMessage::Subscribe {
            id: "warnings".into(),
            topics: vec![Topic::Warnings { session_id: "live_mill".into() }],
        },
    )
    .await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { .. }));
    let first = snapshot(1, 1, 40).warnings.remove(0);
    let mut second = first.clone();
    second.warning_id = "new-occurrence".into();
    second.sim_time_us += 1000;
    fx.sink.warning_history.lock().unwrap().extend([first.clone(), second.clone()]);
    // Both occurred before publication and neither is active in the wake-up snapshot.
    let snapshot = Snapshot { warning_history_cursor: 2, ..snapshot(2, 0, 0) };
    fx.snapshots.send_replace(Some(Arc::new(snapshot)));
    assert!(matches!(next(&mut client).await, ServerMessage::Warning { seq: 1, warning, .. }
        if warning == first));
    assert!(matches!(next(&mut client).await, ServerMessage::Warning { seq: 2, warning, .. }
        if warning == second));
    drop(client);

    let mut reconnected = connect(address).await;
    hello(&mut reconnected).await;
    send(
        &mut reconnected,
        &ClientMessage::Subscribe {
            id: "warnings".into(),
            topics: vec![Topic::Warnings { session_id: "live_mill".into() }],
        },
    )
    .await;
    assert!(matches!(next(&mut reconnected).await, ServerMessage::Subscribed { .. }));
    assert!(matches!(next(&mut reconnected).await, ServerMessage::Warning { seq: 1, warning, .. }
        if warning == first));
    assert!(matches!(next(&mut reconnected).await, ServerMessage::Warning { seq: 2, warning, .. }
        if warning == second));
    let response =
        call(&fx, Method::GET, "/sessions/live_mill/warnings?generation=1&from_index=1", None, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&common::api::bytes(response).await).unwrap();
    assert_eq!(body["next_index"], 2);
    assert_eq!(body["items"], json!([second]));
}

#[tokio::test]
async fn hello_timeout_closes_with_4000() {
    let fx = fixture("ws-hello", |c| c.ws_hello_timeout = Duration::from_millis(200));
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    let frame = tokio::time::timeout(Duration::from_secs(5), client.next()).await.unwrap().unwrap().unwrap();
    match frame {
        Message::Close(Some(close)) => assert_eq!(u16::from(close.code), close_code::HELLO_TIMEOUT),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn slow_client_is_evicted() {
    let fx = fixture("ws-slow", |c| {
        c.ws_queue = 4;
        c.ws_slow_timeout = Duration::from_millis(300);
    });
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    hello(&mut client).await;
    send(&mut client, &subscribe("a", "live_mill")).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { .. }));
    // The client stops reading; large snapshots fill the socket buffers, then the queue.
    let end = Instant::now() + Duration::from_secs(20);
    let mut id = 0;
    let evicted = loop {
        let evicted = fx.logger.events().iter().any(
            |(_, e)| matches!(e, LogEvent::WsClientDisconnected { reason, .. } if reason == "slow_consumer"),
        );
        if evicted || Instant::now() > end {
            break evicted;
        }
        id += 1;
        fx.snapshots.send_replace(Some(Arc::new(snapshot(id, 100, 1000))));
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    assert!(evicted, "no eviction after {id} snapshots");
    // The connection is gone: reading drains what was buffered, then ends.
    let drained = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(frame)) = client.next().await {
            if matches!(frame, Message::Close(_)) {
                break;
            }
        }
    })
    .await;
    assert!(drained.is_ok(), "the server closed the connection");
}

#[tokio::test]
async fn shutdown_closes_websockets() {
    let fx = fixture("ws-stop", |_| {});
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let served = tokio::spawn(serve(listener, Arc::clone(&fx.state), async move {
        let _ = stopped.await;
    }));
    let mut client = connect(address).await;
    hello(&mut client).await;
    let mut ungreeted = connect(address).await;
    stop.send(()).unwrap();
    for socket in [&mut client, &mut ungreeted] {
        let frame = tokio::time::timeout(Duration::from_secs(2), socket.next()).await.unwrap();
        let Some(Ok(Message::Close(Some(close)))) = frame else { panic!("{frame:?}") };
        assert_eq!(u16::from(close.code), 1001);
        assert_eq!(close.reason, "server_shutdown");
    }
    tokio::time::timeout(Duration::from_secs(2), served).await.unwrap().unwrap().unwrap();
    assert!(TcpStream::connect(address).await.is_err());
}

#[derive(Default)]
struct PendingCommand {
    answer: Mutex<Option<oneshot::Sender<Result<(), CommandError>>>>,
    started: tokio::sync::Notify,
}

impl CommandSink for PendingCommand {
    fn send(&self, command: ControlCommand) -> oneshot::Receiver<Result<(), CommandError>> {
        assert_eq!(command, ControlCommand::Pause);
        let (answer, response) = oneshot::channel();
        *self.answer.lock().unwrap() = Some(answer);
        self.started.notify_one();
        response
    }
}

#[tokio::test]
async fn shutdown_fails_a_pending_simulator_request() {
    let fx = fixture("http-stop-command", |_| {});
    let pending = Arc::new(PendingCommand::default());
    let mut session = fx.state.sessions.get("live_mill").unwrap();
    session.commands = pending.clone();
    fx.state.sessions.insert(session);
    let (address, shutdown) = start(&fx).await;
    let mut socket = TcpStream::connect(address).await.unwrap();
    let body = r#"{"is_paused":true}"#;
    let request = format!(
        "POST /api/v1/sessions/live_mill/playback HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len(),
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), pending.started.notified()).await.unwrap();
    shutdown.send(()).unwrap();
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(2), socket.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(response.starts_with("HTTP/1.1 503 "), "{response}");
    assert!(response.contains("\"code\":\"simulator_unavailable\""), "{response}");
    assert!(pending.answer.lock().unwrap().as_ref().unwrap().is_closed());
}

#[tokio::test]
async fn shutdown_cancels_a_download_when_the_client_stops_reading() {
    let fx = fixture("http-stop-stream", |_| {});
    let path = fx.state.recordings.folder().unwrap().join("large.sbrec");
    std::fs::File::create(path).unwrap().set_len(128 << 20).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let served = tokio::spawn(serve(listener, Arc::clone(&fx.state), async move {
        let _ = stopped.await;
    }));
    let mut socket = TcpStream::connect(address).await.unwrap();
    socket
        .write_all(b"GET /api/v1/recordings/large/download HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut headers = [0; 15];
    tokio::time::timeout(Duration::from_secs(2), socket.read_exact(&mut headers)).await.unwrap().unwrap();
    assert_eq!(&headers, b"HTTP/1.1 200 OK");
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(3), served).await.unwrap().unwrap().unwrap();
    assert!(TcpStream::connect(address).await.is_err());
}

#[tokio::test]
async fn global_topics_report_boards_and_changed_jobs() {
    let fx = fixture("ws-global", |_| {});
    let machine =
        json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "Mill", "id": "mill" });
    call(&fx, Method::POST, "/machines/from_template", Some(machine), None).await;
    let board = json!({ "machine_id": "mill", "name": "Bench board" });
    let created = call(&fx, Method::POST, "/boards", Some(board), None).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    hello(&mut client).await;
    send(&mut client, &ClientMessage::Subscribe { id: "g".into(), topics: vec![Topic::Boards] }).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { .. }));
    match next(&mut client).await {
        ServerMessage::BoardStatus { seq, board, .. } => {
            assert_eq!(seq, 1);
            assert_eq!(board["definition"]["name"], "Bench board");
        }
        other => panic!("{other:?}"),
    }
    // A file written into the card is reported, with the report that it invalidates.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    std::fs::write(fx.data_dir.join("fleet/board0/sd/config.ini"), "[system]\n").unwrap();
    match next(&mut client).await {
        ServerMessage::BoardFilesChanged { board_id, file, hash, restart_pending, .. } => {
            assert_eq!((board_id.as_str(), file.as_str(), restart_pending), ("board0", "config.ini", false));
            assert!(hash.is_some_and(|h| h.starts_with("sha256:")));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(next(&mut client).await,
        ServerMessage::CompatibilityUpdated { machine_id, .. } if machine_id == "mill"));
    // Nothing changed: the next frame is the answer to the ping, not a repeat.
    tokio::time::sleep(Duration::from_millis(600)).await;
    send(&mut client, &ClientMessage::Ping { t: 2.0 }).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Pong { .. }));
}

#[tokio::test]
async fn job_changes_are_pushed_and_unknown_boards_are_refused() {
    let fx = fixture("ws-jobs", |_| {});
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    hello(&mut client).await;
    let topics = vec![Topic::BoardLog { board_id: "board9".into() }];
    send(&mut client, &ClientMessage::Subscribe { id: "l".into(), topics }).await;
    match next(&mut client).await {
        ServerMessage::Error { id, error } => {
            assert_eq!((id.as_deref(), error.code.as_str()), (Some("l"), "board_not_found"));
        }
        other => panic!("{other:?}"),
    }
    send(&mut client, &ClientMessage::Subscribe { id: "j".into(), topics: vec![Topic::Jobs] }).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { .. }));
    let mut job = JobView {
        job_id: "a".into(),
        kind: "sd_image_create".into(),
        session_id: String::new(),
        board_id: None,
        state: JobState::Running,
        progress: 0.25,
        message: String::new(),
    };
    for (seq, progress) in [(1, 0.25), (2, 0.75)] {
        job.progress = progress;
        fx.state.jobs.put(job.clone());
        match next(&mut client).await {
            ServerMessage::JobProgress { seq: got, job: sent, .. } => {
                assert_eq!((got, *sent), (seq, job.clone()));
            }
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn inputs_preserve_pulses_mark_gaps_and_restart_with_a_current_baseline() {
    use bench_types::api::{DrivenInput, InputSource};
    use bench_wire::ipc::InputUpdates;

    let fx = fixture("ws-inputs", |config| config.ws_queue = 1);
    let pin = |level| DrivenInput {
        board_id: "board0".into(),
        pin: "PA0".into(),
        role: "probe".into(),
        level: Some(level),
        source: InputSource::Model,
        since_sim_time_us: 95,
    };
    let publish = |id, generation, input_revision, level| {
        let snapshot = bench_types::snapshot::Snapshot {
            generation,
            input_history_epoch: 1,
            input_revision,
            driven_inputs: vec![pin(level)],
            ..snapshot(id, 0, 0)
        };
        fx.snapshots.send_replace(Some(Arc::new(snapshot)));
    };
    let subscribe = ClientMessage::Subscribe {
        id: "inputs".into(),
        topics: vec![Topic::Inputs { session_id: "live_mill".into() }],
    };

    publish(1, 1, 0, 0);
    let (address, _stop) = start(&fx).await;
    let mut client = connect(address).await;
    hello(&mut client).await;
    send(&mut client, &subscribe).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { .. }));
    assert!(matches!(next(&mut client).await, ServerMessage::InputState { seq: 1, inputs, .. }
        if inputs == [pin(0)]));

    fx.sink.input_updates.lock().unwrap().insert(
        0,
        InputUpdates { generation: 1, epoch: 1, dropped: 0, items: vec![vec![pin(1)], vec![pin(0)]] },
    );
    publish(2, 1, 2, 0);
    for (seq, level) in [(2, 1), (3, 0)] {
        assert!(matches!(next(&mut client).await, ServerMessage::InputState { seq: seen, inputs, .. }
            if seen == seq && inputs == [pin(level)]));
    }

    fx.sink
        .input_updates
        .lock()
        .unwrap()
        .insert(2, InputUpdates { generation: 1, epoch: 1, dropped: 4, items: vec![vec![pin(1)]] });
    publish(3, 1, 7, 1);
    assert!(matches!(next(&mut client).await, ServerMessage::InputGap { seq: 4, dropped: Some(4), .. }));
    assert!(matches!(next(&mut client).await, ServerMessage::InputState { seq: 5, inputs, .. }
        if inputs == [pin(1)]));

    publish(1, 2, 0, 0);
    assert!(matches!(next(&mut client).await, ServerMessage::InputGap { seq: 6, dropped: None, .. }));
    assert!(matches!(next(&mut client).await, ServerMessage::InputState { seq: 7, inputs, .. }
        if inputs == [pin(0)]));

    client.close(None).await.unwrap();
    let mut client = connect(address).await;
    hello(&mut client).await;
    send(&mut client, &subscribe).await;
    assert!(matches!(next(&mut client).await, ServerMessage::Subscribed { .. }));
    assert!(matches!(next(&mut client).await, ServerMessage::InputState { seq: 1, inputs, .. }
        if inputs == [pin(0)]));
    let metrics = call(&fx, Method::GET, "/metrics", None, None).await;
    let metrics: serde_json::Value = serde_json::from_slice(&common::api::bytes(metrics).await).unwrap();
    assert_eq!(metrics["bench_ws_dropped_messages_total{topic=\"inputs\"}"], 4.0);
}
