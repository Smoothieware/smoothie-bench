//! Input changes are retained by the simulator independently of snapshot publication and socket queues.
use super::session::SessionHandle;
use super::ws::Outbox;
use bench_types::api::{DrivenInput, ServerMessage};
use bench_wire::ipc::{InputUpdates, SimQuery};
use std::time::Duration;

struct Stream {
    subscription_id: String,
    outbox: Outbox,
    seq: u64,
}

impl Stream {
    async fn state(&mut self, inputs: Vec<DrivenInput>) -> bool {
        self.seq += 1;
        self.outbox
            .send_ordered(ServerMessage::InputState {
                subscription_id: self.subscription_id.clone(),
                seq: self.seq,
                inputs,
            })
            .await
    }

    async fn gap(&mut self, dropped: Option<u64>) -> bool {
        self.seq += 1;
        self.outbox
            .send_ordered(ServerMessage::InputGap {
                subscription_id: self.subscription_id.clone(),
                seq: self.seq,
                dropped,
            })
            .await
    }
}

pub(super) async fn forward(handle: SessionHandle, subscription_id: String, outbox: Outbox) {
    let mut snapshots = handle.snapshots.clone();
    snapshots.mark_changed();
    let mut stream = Stream { subscription_id, outbox, seq: 0 };
    let mut history = None;
    let mut revision = 0;
    while snapshots.changed().await.is_ok() {
        let Some(snapshot) = snapshots.borrow_and_update().clone() else { continue };
        let identity = (snapshot.generation, snapshot.input_history_epoch);
        if history != Some(identity) {
            if history.is_some() && !stream.gap(None).await {
                return;
            }
            if !stream.state(snapshot.driven_inputs.clone()).await {
                return;
            }
            history = Some(identity);
            revision = snapshot.input_revision;
            continue;
        }
        while revision < snapshot.input_revision {
            let response =
                super::machine::query_sim(&handle, SimQuery::InputUpdates { after_revision: revision }).await;
            let Some(update) =
                response.ok().and_then(|json| serde_json::from_str::<InputUpdates>(&json).ok())
            else {
                // A restart can briefly close the command channel before publishing the replacement.
                // Retry a transient query failure even if simulated time has stopped.
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_millis(100)) => snapshots.mark_changed(),
                    changed = snapshots.changed() => {
                        if changed.is_err() { return; }
                        snapshots.mark_changed();
                    }
                }
                break;
            };
            if (update.generation, update.epoch) != identity {
                // The next snapshot establishes the baseline for this history.
                break;
            }
            if update.dropped > 0 {
                stream.outbox.missed("inputs", update.dropped);
                if !stream.gap(Some(update.dropped)).await {
                    return;
                }
                revision += update.dropped;
            }
            if update.items.is_empty() {
                break;
            }
            for inputs in update.items {
                if !stream.state(inputs).await {
                    return;
                }
                revision += 1;
            }
        }
    }
}
