//! Counters the metrics route reports and no other part of the server already keeps (spec 06 section 6.4).
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Keeps the observed portion of a simulator counter when its source process restarts.
#[derive(Debug, Default)]
pub(crate) struct SampledTotal {
    start: u32,
    last: u64,
    pub(crate) total: u64,
}

impl SampledTotal {
    pub(crate) fn update(&mut self, start: u32, count: u64) {
        let delta = if self.start == start { count.saturating_sub(self.last) } else { count };
        if self.start != start || count >= self.last {
            self.start = start;
            self.last = count;
        }
        self.total = self.total.saturating_add(delta);
    }
}

/// Request, WebSocket and renderer counters.
#[derive(Debug, Default)]
pub struct Counters {
    requests: Mutex<BTreeMap<(String, u16), u64>>,
    open_sockets: AtomicU64,
    ws_gaps: Mutex<BTreeMap<&'static str, u64>>,
    render_queue: AtomicU64,
    renders: Mutex<RenderSamples>,
}

const RENDER_SAMPLE_WINDOW: usize = 256;

#[derive(Debug, Default)]
struct RenderSamples {
    jobs: u64,
    tile_bytes: u64,
    mesh_hits: u64,
    milliseconds: VecDeque<u64>,
}

/// Tracks a queued or in-flight render until the supervisor releases its request.
pub(crate) struct QueuedRender(Arc<Counters>);

impl QueuedRender {
    pub(crate) fn complete(&self, output: &bench_wire::ipc::RenderOutput) {
        let mut samples = self.0.renders.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        samples.jobs += 1;
        if let Some(piece) = &output.workpiece {
            samples.tile_bytes = samples.tile_bytes.saturating_add(piece.tile_bytes_copied);
            samples.mesh_hits += u64::from(piece.mesh_cache_hit);
        }
        if samples.milliseconds.len() == RENDER_SAMPLE_WINDOW {
            samples.milliseconds.pop_front();
        }
        samples.milliseconds.push_back(output.milliseconds);
    }
}

impl Drop for QueuedRender {
    fn drop(&mut self) {
        self.0.render_queue.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Counts one open WebSocket until dropped.
#[derive(Debug)]
pub struct OpenSocket<'a>(&'a Counters);

impl Drop for OpenSocket<'_> {
    fn drop(&mut self) {
        self.0.open_sockets.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Counters {
    pub(crate) fn render_queued(self: &Arc<Self>) -> QueuedRender {
        self.render_queue.fetch_add(1, Ordering::Relaxed);
        QueuedRender(Arc::clone(self))
    }

    /// Counts an answered request of a route pattern.
    pub fn request(&self, route: &str, status: u16) {
        let mut requests = self.requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *requests.entry((route.to_owned(), status)).or_default() += 1;
    }

    /// Counts a WebSocket as open while the guard lives.
    pub fn socket(&self) -> OpenSocket<'_> {
        self.open_sockets.fetch_add(1, Ordering::Relaxed);
        OpenSocket(self)
    }

    pub(crate) fn ws_dropped(&self, topic: &'static str, dropped: u64) {
        let mut gaps = self.ws_gaps.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let total = gaps.entry(topic).or_default();
        *total = total.saturating_add(dropped);
    }

    /// The counters under their metric names.
    #[must_use]
    pub fn values(&self) -> BTreeMap<String, f64> {
        #[allow(clippy::cast_precision_loss)]
        let number = |count: u64| count as f64;
        let requests = self.requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut values: BTreeMap<String, f64> = requests
            .iter()
            .map(|((route, status), count)| {
                let name = format!("bench_http_requests_total{{route=\"{route}\",status=\"{status}\"}}");
                (name, number(*count))
            })
            .collect();
        values.insert("bench_ws_connections".into(), number(self.open_sockets.load(Ordering::Relaxed)));
        let gaps = self.ws_gaps.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        values.extend(gaps.iter().map(|(topic, count)| {
            (format!("bench_ws_dropped_messages_total{{topic=\"{topic}\"}}"), number(*count))
        }));
        values.insert("render_queue_depth".into(), number(self.render_queue.load(Ordering::Relaxed)));
        let renders = self.renders.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        values.insert("bench_render_jobs_total".into(), number(renders.jobs));
        values.insert("tile_bytes_copied_total".into(), number(renders.tile_bytes));
        values.insert("render_mesh_cache_hits_total".into(), number(renders.mesh_hits));
        let mut milliseconds = renders.milliseconds.iter().copied().collect::<Vec<_>>();
        drop(renders);
        milliseconds.sort_unstable();
        for (metric, percentile) in [("render_ms_p50", 50), ("render_ms_p95", 95)] {
            let rank = (milliseconds.len() * percentile).div_ceil(100).saturating_sub(1);
            values.insert(metric.into(), number(milliseconds.get(rank).copied().unwrap_or_default()));
        }
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cumulative_samples_survive_restarts_and_deduplicate_repeats() {
        let mut value = SampledTotal::default();
        for (start, count) in [(1, 150), (1, 150), (1, 190), (1, 188), (2, 4), (2, 10)] {
            value.update(start, count);
        }
        assert_eq!(value.total, 200);
    }

    #[test]
    fn counts_requests_and_open_sockets() {
        let counters = Counters::default();
        counters.request("/health", 200);
        counters.request("/health", 200);
        let open = counters.socket();
        let name = "bench_http_requests_total{route=\"/health\",status=\"200\"}";
        assert_eq!(counters.values().get(name), Some(&2.0));
        assert_eq!(counters.values().get("bench_ws_connections"), Some(&1.0));
        drop(open);
        assert_eq!(counters.values().get("bench_ws_connections"), Some(&0.0));
    }
}
