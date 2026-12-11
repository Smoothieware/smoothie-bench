//! Schedules a single atomic display overlay for probe and user-pin interests.
use bench_types::resolution::{ResolutionMode, ResolutionPolicy};
use bench_types::SimTime;
use bench_workpiece::engine::precision::PrecisionTiles;
use bench_workpiece::resolution::precision::{PrecisionRequest, MIN_PRECISION_LEVEL};
use bench_workpiece::types::Aabb;
use bench_workpiece::{TriDexelWorkpiece, WorkpieceError};
use glam::DVec3;
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

const CHECK_EVERY_MS: u64 = 100;
const LOOKAHEAD_SECONDS: f64 = 0.1;
const WINDOW_MAX_TILE_BYTES: usize = 100_000_000;

pub(crate) struct ProbeWindowSample {
    pub(crate) id: Option<String>,
    pub(crate) centre: DVec3,
    pub(crate) direction: DVec3,
    pub(crate) radius: f64,
    pub(crate) feed_mm_s: f64,
    pub(crate) time: SimTime,
}

#[derive(Default)]
pub(crate) struct PrecisionHost {
    flight: Option<Flight>,
    stock_generation: u64,
    probes: BTreeMap<Option<String>, TrackedProbe>,
    published: Option<Requests>,
    last_checked_ms: Option<u64>,
    unavailable: Option<(u64, Requests)>,
    reduced_limit: Option<(Requests, usize)>,
}

struct TrackedProbe {
    sample: ProbeWindowSample,
    velocity: DVec3,
    request: PrecisionRequest,
    quiet_since_ms: Option<u64>,
}

#[derive(Clone)]
struct Requests {
    regions: Vec<PrecisionRequest>,
    probe_count: usize,
    ray_limit: usize,
}

impl Requests {
    fn same_scope(&self, other: &Self) -> bool {
        self.ray_limit == other.ray_limit
            && self.probe_count == other.probe_count
            && self.regions[self.probe_count..] == other.regions[other.probe_count..]
    }

    fn comparable(&self, other: &Self) -> bool {
        self.same_scope(other)
            && self.regions[..self.probe_count]
                .iter()
                .copied()
                .zip(other.regions.iter().copied())
                .all(|(a, b)| comparable(a, b))
    }

    fn accepts(&self, requested: &Self, result: &PrecisionTiles) -> bool {
        self.comparable(requested)
            || (self.same_scope(requested)
                && self.regions.iter().zip(&requested.regions).all(|(a, b)| a.level == b.level)
                && result.plan().regions().iter().all(|region| {
                    let anchor = requested.regions[region.request].anchor;
                    region.bounds.min.cmple(anchor).all() && region.bounds.max.cmpge(anchor).all()
                }))
    }
}

struct Flight {
    requests: Requests,
    ray_limit: usize,
    stock_generation: u64,
    result: Receiver<Result<PrecisionTiles, WorkpieceError>>,
}

#[derive(Default)]
pub(crate) struct PrecisionOutcome {
    pub(crate) changed: bool,
    pub(crate) warning: Option<(&'static str, String)>,
}

impl PrecisionHost {
    pub(crate) fn is_refining(&self) -> bool {
        self.flight.is_some()
    }

    pub(crate) fn published_probe_count(&self, workpiece: &TriDexelWorkpiece) -> u32 {
        self.published.as_ref().zip(workpiece.precision_window()).map_or(0, |(requests, window)| {
            window.plan().regions().iter().filter(|region| region.request < requests.probe_count).count()
                as u32
        })
    }

    pub(crate) fn reset(&mut self) {
        // Keep the worker slot, but reject its result even when a new stock has identical geometry and counters.
        self.stock_generation = self.stock_generation.wrapping_add(1);
        self.probes.clear();
        self.published = None;
        self.last_checked_ms = None;
        self.unavailable = None;
        self.reduced_limit = None;
    }

    fn requests(
        &mut self,
        samples: Vec<ProbeWindowSample>,
        pins: impl Iterator<Item = PrecisionRequest>,
        policy: &ResolutionPolicy,
        level: i8,
        now_ms: u64,
    ) -> Requests {
        for track in self.probes.values_mut() {
            track.quiet_since_ms.get_or_insert(now_ms);
        }
        if level < 0 {
            for sample in samples {
                let key = sample.id.clone();
                let velocity = self.probes.get(&key).map_or(DVec3::ZERO, |previous| {
                    let elapsed_us = sample.time.0.saturating_sub(previous.sample.time.0);
                    if elapsed_us == 0 {
                        previous.velocity
                    } else {
                        (sample.centre - previous.sample.centre) / (elapsed_us as f64 / 1e6)
                    }
                });
                let request = make_request(&sample, velocity, policy, level);
                self.probes.insert(key, TrackedProbe { sample, velocity, request, quiet_since_ms: None });
            }
        }
        self.probes.retain(|_, track| {
            level < 0
                && track.quiet_since_ms.is_none_or(|quiet_since| {
                    now_ms.saturating_sub(quiet_since) < u64::from(policy.coarsen_delay_ms)
                })
        });
        let regions = self.probes.values().map(|track| track.request).chain(pins).collect();
        Requests { regions, probe_count: self.probes.len(), ray_limit: policy.probe_max_window_rays as usize }
    }

    pub(crate) fn tick(
        &mut self,
        workpiece: &mut TriDexelWorkpiece,
        policy: &ResolutionPolicy,
        samples: Vec<ProbeWindowSample>,
        pins: impl Iterator<Item = PrecisionRequest>,
        now_ms: u64,
        time: SimTime,
    ) -> PrecisionOutcome {
        let mut outcome = PrecisionOutcome::default();
        let ready = self.flight.as_ref().and_then(|flight| match flight.result.try_recv() {
            Ok(result) => Some((flight.stock_generation, flight.requests.clone(), flight.ray_limit, result)),
            Err(TryRecvError::Disconnected) => Some((
                flight.stock_generation,
                flight.requests.clone(),
                flight.ray_limit,
                Err(WorkpieceError::RefineStale("precision window worker ended without a result".into())),
            )),
            Err(TryRecvError::Empty) => None,
        });
        if ready.is_some() {
            self.flight = None;
        }
        if policy.mode == ResolutionMode::Full || policy.probe_max_window_rays == 0 {
            self.probes.clear();
            outcome.changed = workpiece.retire_precision_window(time);
            self.published = None;
            return outcome;
        }
        let requested_level = (policy.probe_pitch_mm / workpiece.dims().pitch).log2().round() as i8;
        let level = requested_level.max(MIN_PRECISION_LEVEL);
        let requested = self.requests(samples, pins, policy, level, now_ms);
        if requested.regions.is_empty()
            || workpiece.precision_window().is_some_and(|window| window.plan().rays() > requested.ray_limit)
        {
            outcome.changed = workpiece.retire_precision_window(time);
            self.published = None;
        }
        if requested.regions.is_empty() {
            return outcome;
        }
        if let Some((_, requests, ray_limit, result)) =
            ready.filter(|(generation, ..)| *generation == self.stock_generation)
        {
            let comparable = requests.comparable(&requested);
            match result {
                Ok(result) if result.is_current(workpiece) && requests.accepts(&requested, &result) => {
                    if workpiece.finish_precision_window(result, time).is_ok() {
                        self.published = Some(requests);
                        outcome.changed = true;
                    }
                }
                Ok(_) | Err(WorkpieceError::RefineStale(_)) => {}
                Err(WorkpieceError::MemoryLimit(_)) if comparable => {
                    self.reduced_limit = Some((requested.clone(), ray_limit / 2));
                }
                Err(error) if comparable => {
                    self.unavailable = Some((workpiece.version(), requested.clone()));
                    outcome.warning = Some((error.code(), error.to_string()));
                }
                Err(_) => {}
            }
        }
        if self.last_checked_ms.is_some_and(|last| now_ms.saturating_sub(last) < CHECK_EVERY_MS) {
            return outcome;
        }
        self.last_checked_ms = Some(now_ms);
        if workpiece.precision_window().is_none() {
            self.published = None;
        }
        if self.flight.is_some()
            || self.published.as_ref().is_some_and(|published| published.comparable(&requested))
            || self.unavailable.as_ref().is_some_and(|(version, previously_requested)| {
                *version == workpiece.version() && previously_requested.comparable(&requested)
            })
        {
            return outcome;
        }
        let ray_limit = self
            .reduced_limit
            .as_ref()
            .filter(|(requests, _)| requests.comparable(&requested))
            .map_or(requested.ray_limit, |(_, limit)| *limit);
        match workpiece.prepare_precision_windows(&requested.regions, ray_limit) {
            Ok(Some(job)) => {
                let (sender, receiver) = channel();
                let used = workpiece.precision_window().map_or(0, PrecisionTiles::tile_bytes);
                let tile_budget = WINDOW_MAX_TILE_BYTES.saturating_sub(used);
                let name = "bench-precision-window".into();
                match std::thread::Builder::new().name(name).spawn(move || {
                    let _ = sender.send(job.run(tile_budget));
                }) {
                    Ok(_) => {
                        self.flight = Some(Flight {
                            requests: requested,
                            ray_limit,
                            stock_generation: self.stock_generation,
                            result: receiver,
                        });
                    }
                    Err(error) => outcome.warning = Some(("RES_REFINE_STALE", error.to_string())),
                }
            }
            Ok(None) => {
                outcome.changed |= workpiece.retire_precision_window(time);
                self.published = None;
                self.unavailable = Some((workpiece.version(), requested));
            }
            Err(error) => {
                self.unavailable = Some((workpiece.version(), requested));
                outcome.warning = Some((error.code(), error.to_string()));
            }
        }
        outcome
    }
}

fn make_request(
    sample: &ProbeWindowSample,
    velocity: DVec3,
    policy: &ResolutionPolicy,
    level: i8,
) -> PrecisionRequest {
    let direction = velocity.try_normalize().unwrap_or(sample.direction);
    let ahead =
        sample.centre + direction * 5.0_f64.max(velocity.length().max(sample.feed_mm_s) * LOOKAHEAD_SECONDS);
    let pad = DVec3::splat(policy.probe_window_half_mm + sample.radius);
    PrecisionRequest {
        anchor: sample.centre,
        bounds: Aabb { min: sample.centre.min(ahead) - pad, max: sample.centre.max(ahead) + pad },
        level,
        ray_limit: policy.probe_max_window_rays as usize,
    }
}

fn comparable(previous: PrecisionRequest, next: PrecisionRequest) -> bool {
    previous.level == next.level
        && previous.ray_limit == next.ray_limit
        && previous.anchor.distance(next.anchor) <= 0.25
        && previous.bounds.min.distance(next.bounds.min) <= 0.5
        && previous.bounds.max.distance(next.bounds.max) <= 0.5
}
