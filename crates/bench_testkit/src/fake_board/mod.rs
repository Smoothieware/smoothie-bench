//! Record-level fake firmware (plan 02 step 2.6): plays a [`BoardScript`] on its own thread, writing records to
//! the firmware end of a record channel, frozen at time 0 until the bench grants time.
#![allow(unsafe_code)]
pub mod script;

use bench_wire::bytes::{put16, put32, put64};
use bench_wire::state::{encode_state, AxisTotals, ChannelState, FullState, PwmState};
use bench_wire::{parse_records, put_record, record_kind as k};
pub use script::{BoardScript, FaultKind, ScriptStep};
use std::collections::VecDeque;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// What the board counted, readable while it runs.
#[derive(Debug, Default)]
pub struct FakeStats {
    /// Packets sent.
    pub packets: AtomicU64,
    /// Packets dropped because the socket was full or a fault said so.
    pub dropped_packets: AtomicU64,
    /// Steps emitted, positive then negative.
    pub steps_up: AtomicU64,
    /// Negative steps emitted.
    pub steps_down: AtomicU64,
    /// Highest grant received.
    pub grant_us: AtomicU64,
    /// Simulated time reached.
    pub time_us: AtomicU64,
    /// The script finished.
    pub finished: AtomicBool,
}

/// Handle to a running fake board.
pub struct FakeBoard {
    stats: Arc<FakeStats>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeBoard {
    /// Starts the board on `fd` (the firmware end of a SOCK_SEQPACKET pair; owned by the board afterwards).
    #[must_use]
    pub fn start(script: BoardScript, fd: RawFd) -> Self {
        let stats = Arc::new(FakeStats::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (s, f) = (Arc::clone(&stats), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("fake-board".into())
            .spawn(move || Runner::new(script, fd, s, f).run())
            .ok();
        Self { stats, stop, thread }
    }

    /// Live statistics.
    #[must_use]
    pub fn stats(&self) -> &FakeStats {
        &self.stats
    }

    /// Waits until the script finished or `timeout` passed.
    #[must_use]
    pub fn wait_finished(&self, timeout: Duration) -> bool {
        let end = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < end {
            if self.stats.finished.load(Ordering::SeqCst) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    /// Stops the thread.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for FakeBoard {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone, Copy)]
enum Timed {
    Step(u8, bool),
    Pin(u8, bool),
    Duty(u8, u16, u32),
    Temp(u8, i32, bool),
    Tool(i16),
}

struct Runner {
    script: BoardScript,
    fd: RawFd,
    stats: Arc<FakeStats>,
    stop: Arc<AtomicBool>,
    ceiling: u64,
    queue: VecDeque<(u64, Timed)>,
    next_step: usize,
    clock: u64,
    until: Option<(u8, bool, f64, u8, bool, u64, u64)>,
    until_steps: u64,
    position: [i64; 6],
    up: [u64; 6],
    down: [u64; 6],
    pins: [u8; 22],
    pwm: [(u16, u32, bool); 8],
    temps: Vec<ChannelState>,
    forced: Vec<(u8, bool)>,
    drop_next: bool,
    last_keyframe: u64,
    last_time: u64,
    sent_hello: bool,
    /// Capture ring (encoded records) and records dropped since the last drain.
    ring: VecDeque<Vec<u8>>,
    ring_dropped: u32,
    first_grant: Option<std::time::Instant>,
    /// Simulated time of the last background record (`emit_rate_records_per_us`).
    last_fill: u64,
    /// Last ceiling reported with a `PACE` record (`pace_reports`); the first report is at 0, before any grant.
    reported: Option<u64>,
}

impl Runner {
    fn new(script: BoardScript, fd: RawFd, stats: Arc<FakeStats>, stop: Arc<AtomicBool>) -> Self {
        Self {
            script,
            fd,
            stats,
            stop,
            ceiling: 0,
            queue: VecDeque::new(),
            next_step: 0,
            clock: 0,
            until: None,
            until_steps: 0,
            position: [0; 6],
            up: [0; 6],
            down: [0; 6],
            pins: [0; 22],
            pwm: [(0, 0, false); 8],
            temps: Vec::new(),
            forced: Vec::new(),
            drop_next: false,
            last_keyframe: 0,
            last_time: 0,
            sent_hello: false,
            ring: VecDeque::new(),
            ring_dropped: 0,
            first_grant: None,
            last_fill: 0,
            reported: None,
        }
    }

    fn send(&mut self, batch: &[u8]) {
        if batch.is_empty() {
            return;
        }
        if std::mem::take(&mut self.drop_next) {
            self.stats.dropped_packets.fetch_add(1, Ordering::SeqCst);
            return;
        }
        // SAFETY: valid buffer; a full socket drops the packet, as the real adapter does.
        let n = unsafe {
            libc::send(self.fd, batch.as_ptr().cast(), batch.len(), libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL)
        };
        if n < 0 {
            self.stats.dropped_packets.fetch_add(1, Ordering::SeqCst);
        } else {
            self.stats.packets.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn read_controls(&mut self) {
        // Stack buffer: this runs every 500 us loop turn, a heap allocation each time is wasted.
        let mut buf = [0u8; 4096];
        for _ in 0..16 {
            // SAFETY: valid buffer.
            let n = unsafe { libc::recv(self.fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
            if n <= 0 {
                return;
            }
            let Some(records) = parse_records(&buf[..n as usize]) else { continue };
            for r in records {
                match r.kind {
                    k::PACE if r.payload.len() >= 8 => {
                        let limit = u64::from_le_bytes(r.payload[..8].try_into().unwrap_or([0; 8]));
                        self.ceiling = self.ceiling.max(limit);
                        self.stats.grant_us.store(self.ceiling, Ordering::SeqCst);
                    }
                    k::HELLO => self.sent_hello = false,
                    k::INPUT if !r.payload.is_empty() => {
                        self.forced.retain(|f| f.0 != r.index);
                        if r.payload[0] <= 1 {
                            self.forced.push((r.index, r.payload[0] == 1));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn hello(&mut self) {
        let mut batch = Vec::new();
        if self.script.format >= 2 {
            let mut body = Vec::new();
            put16(&mut body, self.script.format);
            put32(&mut body, self.script.generation);
            put64(&mut body, 0);
            put32(&mut body, 65536);
            body.push(0);
            put_record(&mut batch, k::HELLO, 0, 1, 0, &body);
        }
        for chunk in self.script.declarations.clone().split_inclusive('\n').collect::<Vec<_>>().chunks(10) {
            put_record(&mut batch, k::DECLARE, 0, 1, 0, chunk.concat().as_bytes());
        }
        self.send(&batch);
        self.sent_hello = true;
    }

    fn plan_move(&mut self, target: [i64; 6], feed: f64) {
        let deltas: Vec<i64> = (0..6).map(|i| target[i] - self.position[i] - self.pending_delta(i)).collect();
        let longest = deltas.iter().map(|d| d.unsigned_abs()).max().unwrap_or(0);
        if longest == 0 || feed <= 0.0 {
            return;
        }
        let duration = longest as f64 / feed;
        let mut events: Vec<(u64, Timed)> = Vec::new();
        for (i, d) in deltas.iter().enumerate() {
            let n = d.unsigned_abs();
            for j in 1..=n {
                let t = self.clock + (duration * 1e6 * j as f64 / n as f64) as u64;
                events.push((t, Timed::Step(i as u8, *d > 0)));
            }
        }
        events.sort_by_key(|e| e.0);
        self.clock = events.last().map_or(self.clock, |e| e.0);
        self.queue.extend(events);
    }

    fn pending_delta(&self, axis: usize) -> i64 {
        self.queue
            .iter()
            .map(|(_, e)| match e {
                Timed::Step(a, up) if usize::from(*a) == axis => {
                    if *up {
                        1
                    } else {
                        -1
                    }
                }
                _ => 0,
            })
            .sum()
    }

    fn advance_script(&mut self) {
        while self.queue.is_empty() && self.until.is_none() && self.next_step < self.script.steps.len() {
            let step = self.script.steps[self.next_step].clone();
            self.next_step += 1;
            match step {
                ScriptStep::MoveLinear { target_steps, feed_steps_per_s } => {
                    self.plan_move(target_steps, feed_steps_per_s);
                }
                ScriptStep::MoveUntilInput {
                    actuator,
                    direction,
                    rate_steps_per_s,
                    pin,
                    level,
                    max_steps,
                } => {
                    self.until =
                        Some((actuator, direction, rate_steps_per_s, pin, level, max_steps, self.clock));
                    self.until_steps = 0;
                }
                ScriptStep::SetOutput { pin, level } => {
                    self.queue.push_back((self.clock, Timed::Pin(pin, level)));
                }
                ScriptStep::SetDuty { channel, duty, frequency_hz } => {
                    if self.script.format >= 2 {
                        self.queue.push_back((self.clock, Timed::Duty(channel, duty, frequency_hz)));
                    }
                }
                ScriptStep::SetTemperature { channel, centi_celsius, heater } => {
                    self.queue.push_back((self.clock, Timed::Temp(channel, centi_celsius, heater)));
                }
                ScriptStep::SelectTool(t) => self.queue.push_back((self.clock, Timed::Tool(t))),
                ScriptStep::Dwell { us } => self.clock += us,
                ScriptStep::Fault(f) => self.fault(f),
                ScriptStep::Restart => {
                    self.next_step = self.script.steps.len();
                }
            }
        }
    }

    fn fault(&mut self, f: FaultKind) {
        let mut b = Vec::new();
        match f {
            FaultKind::DropBatch => {
                self.drop_next = true;
                return;
            }
            FaultKind::Malformed => {
                put_record(&mut b, k::STEP, 0, 1, self.clock, &[1]);
                let n = b.len();
                b[n - 1] = 0;
                b.truncate(n - 1);
                b[1] = 40; // payload length lies
            }
            FaultKind::Truncated => {
                put_record(&mut b, k::STEP, 0, 1, self.clock, &[1]);
                b.truncate(b.len() - 5);
            }
            FaultKind::Oversized => b = vec![0u8; 70_000],
            FaultKind::BadPayloadSize => put_record(&mut b, k::STEP, 0, 1, self.clock, &[1, 2, 3]),
            FaultKind::UnknownKind => put_record(&mut b, 200, 0, 1, self.clock, &[0]),
            FaultKind::RingInversion { us } => {
                put_record(&mut b, k::STEP, 0, 1, self.last_time.saturating_sub(us), &[1]);
            }
        }
        self.send(&b);
    }

    fn step_until(&mut self) {
        let Some((actuator, dir, rate, pin, level, max, started)) = self.until else { return };
        if self.forced.iter().any(|f| f.0 == pin && f.1 == level) || self.until_steps >= max {
            self.clock = self.last_time.max(started);
            self.until = None;
            return;
        }
        let t = started as f64 + (self.until_steps as f64 + 1.0) * 1e6 / rate;
        if t as u64 > self.ceiling {
            return;
        }
        self.queue.push_back((t as u64, Timed::Step(actuator, dir)));
        self.until_steps += 1;
        self.until = Some((actuator, dir, rate, pin, level, max, started));
    }

    fn encode(&mut self, batch: &mut Vec<u8>, time: u64, e: Timed) {
        self.last_time = time;
        match e {
            Timed::Step(a, up) => {
                let i = usize::from(a);
                if up {
                    self.position[i] += 1;
                    self.up[i] += 1;
                    self.stats.steps_up.fetch_add(1, Ordering::SeqCst);
                } else {
                    self.position[i] -= 1;
                    self.down[i] += 1;
                    self.stats.steps_down.fetch_add(1, Ordering::SeqCst);
                }
                put_record(batch, k::STEP, a, 1, time, &[u8::from(up)]);
            }
            Timed::Pin(pin, level) => {
                let (byte, bit) = (usize::from(pin / 8), pin % 8);
                self.pins[byte] = (self.pins[byte] & !(1 << bit)) | (u8::from(level) << bit);
                put_record(batch, k::PIN, pin, 1, time, &[u8::from(level)]);
            }
            Timed::Duty(c, duty, hz) => {
                self.pwm[usize::from(c) & 7] = (duty, hz, true);
                let mut p = Vec::new();
                put16(&mut p, duty);
                put32(&mut p, hz);
                put_record(batch, k::DUTY, c, 1, time, &p);
            }
            Timed::Temp(c, centi, heater) => {
                while self.temps.len() <= usize::from(c) {
                    self.temps.push(ChannelState::default());
                }
                self.temps[usize::from(c)] =
                    ChannelState { centi: i64::from(centi), heater: u8::from(heater) };
                let mut p = centi.to_le_bytes().to_vec();
                p.push(u8::from(heater));
                put_record(batch, k::TEMP, c, 1, time, &p);
            }
            Timed::Tool(t) => put_record(batch, k::TOOL, 0, 1, time, &t.to_le_bytes()),
        }
    }

    fn keyframe(&self, batch: &mut Vec<u8>, time: u64) {
        let axes = (0..6)
            .filter(|i| self.up[*i] + self.down[*i] > 0 || *i == 0)
            .map(|i| AxisTotals {
                axis: i as u8,
                position: self.position[i],
                up: self.up[i],
                down: self.down[i],
            })
            .collect();
        let pwm = if self.script.format >= 2 {
            self.pwm
                .iter()
                .enumerate()
                .filter(|(_, p)| p.2)
                .map(|(i, p)| PwmState { channel: i as u8, duty: p.0, frequency: p.1 })
                .collect()
        } else {
            Vec::new()
        };
        let body = encode_state(
            &FullState { axes, pins: self.pins, channels: self.temps.clone(), pwm },
            self.script.format,
        );
        let mut p = Vec::new();
        put16(&mut p, body.len() as u16);
        p.extend_from_slice(&body);
        put_record(batch, k::STATE, 0, 1, time, &p);
    }

    /// Background records of `emit_rate_records_per_us` up to the granted ceiling, merged into the queue in
    /// time order. They never run past the last queued event: later events (the next script step, the next
    /// step of a move until an input) start at or after it, so records stay in time order, and a finished
    /// script still ends.
    fn fill_background(&mut self) {
        let Some(rate) = self.script.emit_rate_records_per_us.filter(|r| r.is_finite() && *r > 0.0) else {
            return;
        };
        let period = ((1.0 / rate).round() as u64).max(1);
        let upto = self.ceiling.min(self.queue.back().map_or(self.last_fill, |(t, _)| *t));
        if upto < self.last_fill + period {
            return;
        }
        let temp = self.temps.first().map_or((0, false), |c| (c.centi as i32, c.heater != 0));
        let mut merged =
            VecDeque::with_capacity(self.queue.len() + ((upto - self.last_fill) / period) as usize);
        let mut next = self.last_fill + period;
        for (t, e) in self.queue.drain(..) {
            while next <= upto && next <= t {
                merged.push_back((next, Timed::Temp(0, temp.0, temp.1)));
                next += period;
            }
            merged.push_back((t, e));
        }
        while next <= upto {
            merged.push_back((next, Timed::Temp(0, temp.0, temp.1)));
            next += period;
        }
        self.last_fill = next - period;
        self.queue = merged;
    }

    /// One loop turn with the capture ring: due events enter the ring (dropping the oldest on overflow); the
    /// ring is drained unless the reader stalls, a `DROPPED` record first when records were lost.
    fn ring_step(&mut self, capacity: usize) {
        if self.ceiling > 0 && self.first_grant.is_none() {
            self.first_grant = Some(std::time::Instant::now());
        }
        while let Some((t, e)) = self.queue.front().copied() {
            if t > self.ceiling {
                break;
            }
            self.queue.pop_front();
            let mut record = Vec::new();
            self.encode(&mut record, t, e);
            if t >= self.last_keyframe + self.script.keyframe_us {
                self.last_keyframe = t;
                self.keyframe(&mut record, t);
            }
            self.ring.push_back(record);
            while self.ring.len() > capacity.max(1) {
                self.ring.pop_front();
                self.ring_dropped += 1;
            }
        }
        let stalled = self
            .first_grant
            .is_some_and(|t0| t0.elapsed() < Duration::from_millis(self.script.reader_stall_ms));
        if !stalled {
            let mut batch = Vec::new();
            if self.ring_dropped > 0 {
                let mut p = Vec::new();
                put32(&mut p, std::mem::take(&mut self.ring_dropped));
                put_record(&mut batch, k::DROPPED, 0, 1, self.last_time, &p);
            }
            // One packet per turn, like the plain path, so the channel is never overrun.
            while self.ring.front().is_some_and(|r| batch.is_empty() || batch.len() + r.len() <= 3500) {
                if let Some(record) = self.ring.pop_front() {
                    batch.extend_from_slice(&record);
                }
            }
            // Caught up: nothing left at or below the ceiling (a move until an input makes one step per turn).
            let caught_up = self.ring.is_empty()
                && self.until.is_none()
                && self.queue.front().is_none_or(|(t, _)| *t > self.ceiling);
            if self.script.pace_reports && caught_up && self.reported != Some(self.ceiling) {
                // Bypasses the ring, like the firmware's pace report: a lost report would stop the grants.
                self.reported = Some(self.ceiling);
                let mut p = Vec::new();
                put64(&mut p, self.ceiling);
                p.push(1);
                if self.script.format >= 2 {
                    put32(&mut p, 0);
                }
                put_record(&mut batch, k::PACE, 0, 1, self.ceiling, &p);
                self.last_time = self.ceiling;
            }
            self.send(&batch);
        }
        self.stats.time_us.store(self.last_time, Ordering::SeqCst);
        let done = self.queue.is_empty()
            && self.ring.is_empty()
            && self.until.is_none()
            && self.next_step >= self.script.steps.len();
        if done && !self.stats.finished.load(Ordering::SeqCst) {
            let mut last = Vec::new();
            self.keyframe(&mut last, self.last_time);
            self.send(&last);
            self.stats.finished.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_micros(500));
    }

    fn run(mut self) {
        while !self.stop.load(Ordering::SeqCst) {
            self.read_controls();
            if !self.sent_hello && (self.script.format >= 2 || self.next_step == 0) {
                self.hello();
            }
            self.advance_script();
            self.step_until();
            self.fill_background();
            if let Some(capacity) = self.script.ring_capacity_records {
                self.ring_step(capacity);
                continue;
            }
            let mut batch = Vec::new();
            while let Some((t, e)) = self.queue.front().copied() {
                if t > self.ceiling || batch.len() > 3500 {
                    break;
                }
                self.queue.pop_front();
                self.encode(&mut batch, t, e);
                if t >= self.last_keyframe + self.script.keyframe_us {
                    self.last_keyframe = t;
                    self.keyframe(&mut batch, t);
                }
            }
            self.send(&batch);
            self.stats.time_us.store(self.last_time, Ordering::SeqCst);
            let done =
                self.queue.is_empty() && self.until.is_none() && self.next_step >= self.script.steps.len();
            if done && !self.stats.finished.load(Ordering::SeqCst) {
                let mut last = Vec::new();
                self.keyframe(&mut last, self.last_time);
                self.send(&last);
                self.stats.finished.store(true, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        // SAFETY: the board owns the descriptor.
        unsafe { libc::close(self.fd) };
    }
}
