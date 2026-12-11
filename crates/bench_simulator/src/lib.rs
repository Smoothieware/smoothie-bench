#![allow(unsafe_code)]
//! Simulator process logic: one process per machine. The control-channel mode (`control`) runs the simulator
//! loop of plan 03 step 3.11 (`run`): ingest, machine model, grants and snapshots. `run(fd)` below is the
//! minimal passthrough of plan 13 AB-14 for a single record channel (`--record-fd`).
use bench_wire::body::PaceReport;
use bench_wire::request::{hello_request, pace_grant};
use bench_wire::{parse_records, record_kind};
use std::os::fd::RawFd;

pub mod boards;
mod change_entries;
pub mod control;
pub mod definition;
pub mod flow_control;
mod ingest_wakeup;
pub mod pace;
mod playback_clock;
mod precision_host;
pub mod process_setup;
mod query;
pub mod recording_host;
pub mod recovery;
pub mod replay_inputs;
pub mod replay_source;
pub mod resolution_host;
pub mod run;
pub mod session_journal;
pub mod session_state;
pub mod sink;
pub mod snapshot;
mod state_json;
pub mod store_pub;
mod timeline;
mod timeline_counts;
pub mod workpiece_config;
pub mod workpiece_host;
mod workpiece_replay;

/// Counters printed as one JSON line when the channel closes.
#[derive(Default)]
pub struct Totals {
    /// HELLO records seen.
    pub hello: u32,
    /// PACE reports seen.
    pub pace: u32,
    /// Grants sent.
    pub grants: u32,
    /// Records seen.
    pub records: u64,
    /// DROPPED records seen.
    pub dropped: u64,
    /// Last grant limit sent (simulated microseconds).
    pub last_limit_us: u64,
    /// Largest PACE record time seen (simulated microseconds).
    pub max_time_us: u64,
}

/// Serves the record channel `fd` until it closes and returns what was seen.
#[must_use]
pub fn run(fd: RawFd) -> Totals {
    run_with(fd, None)
}

/// Like [`run`]; with `limit_ms` it returns after that much wall time (used by tests, where the parent keeps its
/// copy of the firmware end open so no end-of-file arrives).
#[must_use]
pub fn run_with(fd: RawFd, limit_ms: Option<u64>) -> Totals {
    let mut totals = Totals::default();
    let mut hello = Vec::new();
    hello_request(&mut hello, 0);
    // SAFETY: fd is the record channel inherited from the parent.
    unsafe { libc::send(fd, hello.as_ptr().cast(), hello.len(), libc::MSG_NOSIGNAL) };
    let mut buf = vec![0u8; 65536];
    let deadline = limit_ms.map(|ms| std::time::Instant::now() + std::time::Duration::from_millis(ms));
    loop {
        if let Some(end) = deadline {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return totals;
            }
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            if unsafe { libc::poll(&raw mut pfd, 1, i32::try_from(left.as_millis()).unwrap_or(i32::MAX)) }
                == 0
            {
                return totals;
            }
        }
        // SAFETY: the buffer is valid for its length.
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n <= 0 {
            return totals;
        }
        totals.handle(fd, &buf[..n as usize]);
    }
}

impl Totals {
    /// Counts one packet of records and answers every `PACE` report with a grant 100 ms past its limit.
    pub fn handle(&mut self, fd: RawFd, packet: &[u8]) {
        for record in parse_records(packet).unwrap_or_default() {
            self.records += 1;
            if record.kind == record_kind::HELLO {
                self.hello += 1;
            }
            if record.kind == record_kind::DROPPED {
                self.dropped += 1;
            }
            if record.kind != record_kind::PACE {
                continue;
            }
            self.pace += 1;
            if let Some(report) = PaceReport::parse(&record.payload) {
                let mut grant = Vec::new();
                self.last_limit_us = report.limit_us + 100_000;
                self.grants += 1;
                pace_grant(&mut grant, self.last_limit_us);
                // SAFETY: valid buffer.
                unsafe { libc::send(fd, grant.as_ptr().cast(), grant.len(), libc::MSG_NOSIGNAL) };
            }
            self.max_time_us = self.max_time_us.max(record.time_us);
        }
    }

    /// One JSON line with every counter.
    #[must_use]
    pub fn summary_line(&self) -> String {
        format!(
            "{{\"type\":\"summary\",\"hello\":{},\"pace\":{},\"grants\":{},\"records\":{},\"dropped\":{},\"last_limit_us\":{}}}",
            self.hello, self.pace, self.grants, self.records, self.dropped, self.last_limit_us
        )
    }
}
