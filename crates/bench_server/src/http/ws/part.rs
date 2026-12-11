//! Part of `ws`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// Snapshot updates wake the subscriber. The simulator journal carries occurrences through coalescing.
pub(super) async fn forward_warnings(handle: SessionHandle, subscription_id: String, outbox: Outbox) {
    use bench_types::warning::WarningJournal;

    let mut snapshots = handle.snapshots.clone();
    snapshots.mark_changed();
    let mut generation = None;
    let mut from_index = 0;
    let mut seq = 0;
    while snapshots.changed().await.is_ok() {
        let Some(snapshot) = snapshots.borrow_and_update().clone() else { continue };
        if snapshot.warning_history_cursor == 0
            || (generation == Some(snapshot.generation) && from_index >= snapshot.warning_history_cursor)
        {
            continue;
        }
        loop {
            let query = SimQuery::WarningHistory { generation, from_index };
            let result = super::super::machine::query_sim(&handle, query).await;
            let Some(page) = result.ok().and_then(|json| serde_json::from_str::<WarningJournal>(&json).ok())
            else {
                break;
            };
            generation = Some(page.generation);
            from_index = page.next_index;
            seq += page.dropped;
            if page.dropped > 0 {
                outbox.missed("warnings", page.dropped);
            }
            for warning in page.items {
                seq += 1;
                let message =
                    ServerMessage::Warning { subscription_id: subscription_id.clone(), seq, warning };
                if !outbox.send_ordered(message).await {
                    return;
                }
            }
            if from_index >= page.end_index {
                break;
            }
        }
    }
}

pub(super) async fn connection(mut socket: WebSocket, state: Shared, peer: String) {
    let id = state.next_connection();
    let _open = state.counters.socket();
    state.logger.log(LogEvent::WsClientConnected { connection_id: id.clone(), peer: peer.clone() });
    let mut sent = 0u64;
    let mut closing = state.closing.subscribe();
    let greeting = tokio::select! {
        biased;
        _ = closing.wait_for(|closing| *closing) => Err((1001, "server_shutdown")),
        result = hello(&mut socket, state.config.ws_hello_timeout) => result,
    };
    let reason = if let Err((code, reason)) = greeting {
        if code != 1000 {
            close(&mut socket, code, reason).await;
        }
        reason.to_owned()
    } else {
        match serve(&mut socket, &state, &id, &mut sent).await {
            End::Client => "client_closed".to_owned(),
            End::Slow => {
                close(&mut socket, close_code::SLOW_CONSUMER, "slow_consumer").await;
                "slow_consumer".to_owned()
            }
            End::Shutdown => {
                close(&mut socket, 1001, "server_shutdown").await;
                "server_shutdown".to_owned()
            }
            End::Protocol(reason) => reason.to_owned(),
        }
    };
    state.logger.log(LogEvent::WsClientDisconnected { connection_id: id, peer, reason, sent });
}

pub(super) async fn serve(socket: &mut WebSocket, state: &Shared, id: &str, sent: &mut u64) -> End {
    let (tx, mut rx) = mpsc::channel(state.config.ws_queue.max(1));
    let pressure = Arc::new(Pressure::default());
    let mut conn = Connection {
        state: Arc::clone(state),
        id: id.to_owned(),
        outbox: Outbox { tx, pressure: Arc::clone(&pressure), counters: Arc::clone(&state.counters) },
        subscriptions: BTreeMap::new(),
        next_subscription: 0,
    };
    let welcome = ServerMessage::Welcome {
        connection_id: id.to_owned(),
        api_version: API_VERSION,
        server_time: server_time(),
    };
    let mut closing = state.closing.subscribe();
    tokio::select! {
        biased;
        _ = closing.wait_for(|closing| *closing) => return End::Shutdown,
        result = socket.send(text(&welcome)) => {
            if result.is_err() { return End::Client; }
        }
    }
    *sent += 1;
    let mut tick = tokio::time::interval(PRESSURE_TICK);
    let slow = state.config.ws_slow_timeout;
    loop {
        tokio::select! {
            biased;
            _ = async { closing.wait_for(|c| *c).await.is_ok() } => return End::Shutdown,
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    if let Err((code, reason)) = conn.on_text(&text) {
                        close(socket, code, reason).await;
                        return End::Protocol(reason);
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return End::Client,
                Some(Ok(_)) => {}
            },
            _ = tick.tick() => {
                if pressure.stuck_for() >= slow {
                    return End::Slow;
                }
            }
            Some(message) = rx.recv() => {
                let result = tokio::select! {
                    biased;
                    _ = closing.wait_for(|closing| *closing) => return End::Shutdown,
                    result = tokio::time::timeout(slow, socket.send(text(&message))) => result,
                };
                match result {
                    Err(_) => return End::Slow,
                    Ok(Err(_)) => return End::Client,
                    Ok(Ok(())) => *sent += 1,
                }
            }
        }
    }
}
