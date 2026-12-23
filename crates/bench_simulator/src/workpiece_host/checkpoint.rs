//! The workpiece host's part of a session checkpoint. Process settings, fixtures and libraries come from the
//! definition; background resolution and precision work is requested again.
use super::{milling_removal::MillingRemoval, Active, WorkpieceHost};
use bench_types::resolution::{PinView, ResolutionPolicy};
use bench_types::workpiece::{WorkpieceChangeEntry, WorkpieceCreate};
use bench_types::SimTime;
use bench_workpiece::TriDexelWorkpiece;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct State {
    processes: Vec<u8>,
    pause_requested: bool,
    cut_since_check: bool,
    stock: Option<Stock>,
    epoch: u32,
    #[serde(with = "crate::state_json")]
    changes: Vec<WorkpieceChangeEntry>,
    #[serde(with = "crate::state_json")]
    policy: ResolutionPolicy,
    pins: BTreeMap<String, PinView>,
    #[serde(with = "crate::state_json")]
    defaults: ResolutionPolicy,
    sim_time: SimTime,
}

#[derive(Serialize, Deserialize)]
struct Stock {
    #[serde(with = "crate::state_json")]
    request: WorkpieceCreate,
    part: Vec<u8>,
    has_motion: bool,
    volumes_mm3: (f64, f64, f64),
    is_unheld: bool,
    has_warned_unheld: bool,
}

impl WorkpieceHost {
    /// Drops the stock and its history, keeping settings and libraries.
    pub(crate) fn remove_stock(&mut self) {
        self.workpiece = None;
        self.changes.clear();
        self.epoch = 0;
    }

    pub(crate) fn save_state(&self) -> Option<Vec<u8>> {
        // A held coalescing run is not in the workpiece yet; the simulation flushes before it checkpoints.
        if self.dispatcher.has_held() {
            return None;
        }
        let stock = match &self.workpiece {
            None => None,
            Some(active) => Some(Stock {
                request: active.request.clone(),
                part: active.wp.save_state()?,
                has_motion: active.has_motion,
                volumes_mm3: (active.initial_volume_mm3, active.removed_mm3, active.added_mm3),
                is_unheld: active.is_unheld,
                has_warned_unheld: active.has_warned_unheld,
            }),
        };
        let mut bytes = postcard::to_stdvec(&State {
            processes: self.dispatcher.save_state()?,
            pause_requested: self.pause_requested,
            cut_since_check: self.cutouts.cut_since_check(),
            stock,
            epoch: self.epoch,
            changes: self.changes.clone(),
            policy: self.resolution.policy().clone(),
            pins: self.resolution.pins().clone(),
            defaults: self.defaults.clone(),
            sim_time: self.sim_time,
        })
        .ok()?;
        // Append presentation provenance after the original sections so older checkpoints still load.
        if let Some(active) = &self.workpiece {
            bytes.extend(postcard::to_stdvec(&active.milling).ok()?);
        }
        Some(bytes)
    }

    /// Restores into a host set up by the same definition and libraries.
    #[must_use]
    pub(crate) fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((state, trailing)) = postcard::take_from_bytes::<State>(bytes) else { return false };
        if !self.dispatcher.load_state(&state.processes) {
            return false;
        }
        self.workpiece = None;
        if let Some(stock) = state.stock {
            let Some(mut wp) = TriDexelWorkpiece::from_state(&stock.part) else { return false };
            if wp.set_threads(self.threads).is_err() {
                return false;
            }
            let checksum = (wp.version(), wp.checksum(), None);
            let (initial_volume_mm3, removed_mm3, added_mm3) = stock.volumes_mm3;
            self.workpiece = Some(Active {
                request: stock.request,
                wp,
                has_motion: stock.has_motion,
                initial_volume_mm3,
                removed_mm3,
                added_mm3,
                milling: if trailing.is_empty() {
                    MillingRemoval::baseline(&self.dispatcher)
                } else {
                    let Ok(milling) = postcard::from_bytes(trailing) else { return false };
                    milling
                },
                is_unheld: stock.is_unheld,
                has_warned_unheld: stock.has_warned_unheld,
                checksum,
                summarised: 0,
            });
        }
        self.pause_requested = state.pause_requested;
        self.cutouts.set_cut_since_check(state.cut_since_check);
        self.epoch = state.epoch;
        self.changes = state.changes;
        self.defaults = state.defaults;
        self.sim_time = state.sim_time;
        self.fixtures.1 = None;
        self.precision.reset();
        self.resolution.restore(self.workpiece.as_ref().map(|active| &active.wp), state.policy, state.pins);
        true
    }
}
