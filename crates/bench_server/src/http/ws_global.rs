//! The global WebSocket topics (spec 06 section 6.21): board status, board console lines and jobs. Each is
//! read every 250 ms and only changes are sent, which keeps them at 4 Hz or less.
use super::board_lifecycle::log_page;
use super::boards::view;
use super::jobs::JobsQuery;
use super::ws::Outbox;
use super::Shared;
use crate::board_watch::{changed, hashes, FileHashes};
use bench_boards::output::LogLine;
use bench_config::board_api::FirmwareLogPage;
use bench_config::smoothie::{hex, BoardFolder};
use bench_config::BoardDefinition;
use bench_types::api::{ServerMessage, Topic};
use bench_types::BoardId;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const PERIOD: Duration = Duration::from_millis(250);
const FILE_POLL_TICKS: u32 = 4;

/// `(file, hash, restart pending)` of the files that changed since the previous read.
fn file_changes(
    state: &Shared,
    definition: &BoardDefinition,
    files: &mut BTreeMap<String, FileHashes>,
) -> Vec<(String, Option<String>, bool)> {
    let board = &definition.board_id;
    let folder = BoardFolder::in_fleet(&state.config.data_dir.join("fleet"), board);
    let now = hashes(&folder);
    let Some(before) = files.insert(board.as_str().to_owned(), now) else { return Vec::new() };
    let booted = state.runtime.booted_hashes(board);
    changed(&before, &now)
        .into_iter()
        .map(|(file, hash)| {
            let started_with = booted.map(|b| if file == "config.ini" { b.config } else { b.simulation });
            let is_pending = started_with.is_some_and(|started| started != hash);
            (file.to_owned(), hash.map(|h| format!("sha256:{}", hex(&h))), is_pending)
        })
        .collect()
}

/// What the next `board_log` message carries.
struct LogDelta {
    page: FirmwareLogPage,
    dropped_before_seq: Option<u64>,
}

/// The kept lines after `last`, which is advanced. A restarted board counts its lines from the start again.
fn log_delta(log: Vec<LogLine>, last: &mut u64) -> Option<LogDelta> {
    if log.last().is_some_and(|line| line.seq < *last) {
        *last = 0;
    }
    let page = log_page(log, *last, usize::MAX);
    let newest = page.items.last()?.seq;
    let first = page.items.first().map_or(0, |line| line.seq);
    // Only a gap since the last message is a loss.
    let dropped_before_seq = (first > *last + 1).then_some(page.dropped_before_seq);
    *last = newest;
    Some(LogDelta { page, dropped_before_seq })
}

/// What one subscription has already been told.
struct Poller {
    topic: Topic,
    subscription_id: String,
    seq: u64,
    ticks: u32,
    last_line: u64,
    sent: BTreeMap<String, String>,
    files: BTreeMap<String, FileHashes>,
}

impl Poller {
    /// Reads the topic once. Blocks: reads files and waits for a board that is starting.
    fn poll(&mut self, state: &Shared) -> Vec<ServerMessage> {
        self.ticks = self.ticks.wrapping_add(1);
        match self.topic.clone() {
            Topic::Boards => self.boards(state),
            Topic::BoardLog { board_id } => self.board_log(state, board_id),
            Topic::Jobs => self.jobs(state),
            Topic::Processes => self.processes(state),
            Topic::Workshop { workshop_id } => self.workshop(state, &workshop_id),
            _ => Vec::new(),
        }
    }

    fn next(&mut self) -> (String, u64) {
        self.seq += 1;
        (self.subscription_id.clone(), self.seq)
    }

    fn boards(&mut self, state: &Shared) -> Vec<ServerMessage> {
        let mut messages = Vec::new();
        for definition in state.boards.list().unwrap_or_default() {
            let id = definition.board_id.as_str().to_owned();
            // The cards are read once a second (spec 08: 1 s poll).
            if self.ticks % FILE_POLL_TICKS == 1 {
                for (file, hash, restart_pending) in file_changes(state, &definition, &mut self.files) {
                    let (subscription_id, seq) = self.next();
                    let board_id = id.clone();
                    messages.push(ServerMessage::BoardFilesChanged {
                        subscription_id,
                        seq,
                        board_id,
                        file,
                        hash,
                        restart_pending,
                    });
                    let (subscription_id, seq) = self.next();
                    let machine_id = definition.machine_id.as_str().to_owned();
                    messages.push(ServerMessage::CompatibilityUpdated { subscription_id, seq, machine_id });
                }
            }
            let Ok(board) = serde_json::to_value(view(state, definition)) else { continue };
            let text = board.to_string();
            if self.sent.get(&id) != Some(&text) {
                self.sent.insert(id, text);
                let (subscription_id, seq) = self.next();
                messages.push(ServerMessage::BoardStatus { subscription_id, seq, board });
            }
        }
        messages
    }

    fn board_log(&mut self, state: &Shared, board_id: String) -> Vec<ServerMessage> {
        let Some(board) = BoardId::parse(&board_id) else { return Vec::new() };
        let Some(delta) = log_delta(state.runtime.status(&board).log, &mut self.last_line) else {
            return Vec::new();
        };
        let (subscription_id, seq) = self.next();
        vec![ServerMessage::BoardLog {
            subscription_id,
            seq,
            board_id,
            lines: serde_json::to_value(delta.page.items).unwrap_or_default(),
            dropped_before_seq: delta.dropped_before_seq,
        }]
    }

    /// One message when the workshop's revision differs from the last one sent (and one on subscribing).
    fn workshop(&mut self, state: &Shared, workshop_id: &str) -> Vec<ServerMessage> {
        let Ok(workshop) = state.workshops.get(&bench_workshop::model::WorkshopId(workshop_id.to_owned()))
        else {
            return Vec::new();
        };
        let text = workshop.revision.to_string();
        if self.sent.get(workshop_id) == Some(&text) {
            return Vec::new();
        }
        self.sent.insert(workshop_id.to_owned(), text);
        let (subscription_id, seq) = self.next();
        vec![ServerMessage::WorkshopChanged {
            subscription_id,
            seq,
            workshop_id: workshop_id.to_owned(),
            revision: workshop.revision,
        }]
    }

    fn processes(&mut self, state: &Shared) -> Vec<ServerMessage> {
        let mut messages = Vec::new();
        for process in super::system::processes(state).unwrap_or_default() {
            let text = serde_json::to_string(&process).unwrap_or_default();
            if self.sent.get(&process.process_id) != Some(&text) {
                self.sent.insert(process.process_id.clone(), text);
                let (subscription_id, seq) = self.next();
                let process = Box::new(process);
                messages.push(ServerMessage::ProcessStatus { subscription_id, seq, process });
            }
        }
        messages
    }

    fn jobs(&mut self, state: &Shared) -> Vec<ServerMessage> {
        let mut messages = Vec::new();
        for job in state.jobs.list(&JobsQuery::default()) {
            let text = serde_json::to_string(&job).unwrap_or_default();
            if self.sent.get(&job.job_id) != Some(&text) {
                self.sent.insert(job.job_id.clone(), text);
                let (subscription_id, seq) = self.next();
                messages.push(ServerMessage::JobProgress { subscription_id, seq, job: Box::new(job) });
            }
        }
        messages
    }
}

/// Queues the messages of a global topic until the connection is gone.
pub(super) async fn forward(state: Shared, topic: Topic, subscription_id: String, outbox: Outbox) {
    let mut tick = tokio::time::interval(PERIOD);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut poller = Poller {
        topic,
        subscription_id,
        seq: 0,
        ticks: 0,
        last_line: 0,
        sent: BTreeMap::new(),
        files: BTreeMap::new(),
    };
    loop {
        tick.tick().await;
        let shared = Arc::clone(&state);
        let polled = tokio::task::spawn_blocking(move || {
            let messages = poller.poll(&shared);
            (poller, messages)
        });
        let Ok((back, messages)) = polled.await else { return };
        poller = back;
        if !messages.into_iter().all(|message| outbox.push(message)) || outbox.is_closed() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn lines(seqs: std::ops::RangeInclusive<u64>) -> Vec<LogLine> {
        seqs.map(|seq| LogLine {
            seq,
            at: SystemTime::UNIX_EPOCH,
            text: seq.to_string(),
            is_truncated: false,
        })
        .collect()
    }

    #[test]
    fn log_lines_are_sent_once_with_losses_and_restarts() {
        let mut last = 0;
        let first = log_delta(lines(1..=3), &mut last).expect("new lines");
        assert_eq!((first.page.items.len(), first.dropped_before_seq, last), (3, None, 3));
        assert!(log_delta(lines(1..=3), &mut last).is_none());
        // Lines 4 to 9 left the buffer before they were read.
        let gap = log_delta(lines(10..=11), &mut last).expect("new lines");
        assert_eq!((gap.dropped_before_seq, last), (Some(10), 11));
        let restarted = log_delta(lines(1..=2), &mut last).expect("new firmware");
        assert_eq!((restarted.page.items.len(), restarted.dropped_before_seq, last), (2, None, 2));
    }
}
