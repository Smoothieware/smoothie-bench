//! Extruder model (spec 03 3.11): the extruder actuator's steps become filament length (the machine converts
//! them with the declared steps per mm). Tracks net feed, forward and backward totals, filament left on the
//! spool (`spool − forward + backward`, never above the initial length nor below zero), retraction (backward
//! from the furthest point by more than `retraction_detection_mm`), the hot-end gate (temperature from the
//! firmware's `Temp` records against `min_extrusion_temp_c`) and volumetric flow over a short window. The
//! `process.cold_extrusion` warning belongs to the deposition process (M4); this model only sets the flag.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_config::definition::ExtruderDefinition;
use bench_types::SimTime;

/// Flow is measured over windows of at least this length, µs.
pub const FLOW_WINDOW_US: u64 = 1_000;
/// With no feed for this long the flow is zero and the next feed starts a new window, µs.
pub const FLOW_STALE_US: u64 = 100_000;

/// Extruder state.
#[derive(Debug, Clone)]
pub struct ExtruderModel {
    definition: ExtruderDefinition,
    /// Net filament fed, mm.
    fed_mm: f64,
    forward_mm: f64,
    backward_mm: f64,
    /// Furthest net feed reached, mm (retraction is measured back from it).
    furthest_mm: f64,
    hot: bool,
    cold_extrusion: bool,
    flow_mm3_per_s: f64,
    window_start: SimTime,
    window_fed_mm: f64,
    last_feed: Option<SimTime>,
    /// Net feed already made when the current spool was loaded, mm.
    spool_loaded_at_mm: f64,
    /// The definition's spool length (`definition.spool` holds the loaded spool's), mm.
    configured_spool_mm: f64,
}

impl ExtruderModel {
    /// A cold extruder with a full spool.
    #[must_use]
    pub fn new(definition: ExtruderDefinition) -> Self {
        Self {
            configured_spool_mm: definition.spool.length_mm,
            definition,
            fed_mm: 0.0,
            forward_mm: 0.0,
            backward_mm: 0.0,
            furthest_mm: 0.0,
            hot: false,
            cold_extrusion: false,
            flow_mm3_per_s: 0.0,
            window_start: SimTime::ZERO,
            window_fed_mm: 0.0,
            last_feed: None,
            spool_loaded_at_mm: 0.0,
        }
    }

    /// Filament cross-section, mm².
    #[must_use]
    pub fn filament_area_mm2(&self) -> f64 {
        let radius = self.definition.filament_diameter_mm / 2.0;
        std::f64::consts::PI * radius * radius
    }

    /// Filament left on the spool, mm.
    #[must_use]
    pub fn filament_left_mm(&self) -> f64 {
        let length = self.definition.spool.length_mm;
        let used = self.forward_mm - self.backward_mm - self.spool_loaded_at_mm;
        (length - used).clamp(0.0, length.max(0.0))
    }

    /// Total forward and backward feed, mm.
    #[must_use]
    pub fn totals_mm(&self) -> (f64, f64) {
        (self.forward_mm, self.backward_mm)
    }

    fn retracted(&self) -> bool {
        self.furthest_mm - self.fed_mm > self.definition.retraction_detection_mm
    }

    fn flags(&self) -> (bool, bool, bool) {
        (self.hot, self.retracted(), self.cold_extrusion)
    }
}

impl PeripheralModel for ExtruderModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(
            &self.fed_mm,
            &self.forward_mm,
            &self.backward_mm,
            &self.furthest_mm,
            &self.hot,
            &self.cold_extrusion,
            &self.flow_mm3_per_s,
            &self.window_start,
            &self.window_fed_mm,
            &self.last_feed,
            &self.spool_loaded_at_mm,
            &self.definition.spool.length_mm,
        ))
        .ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((
            fed_mm,
            forward_mm,
            backward_mm,
            furthest_mm,
            hot,
            cold_extrusion,
            flow_mm3_per_s,
            window_start,
            window_fed_mm,
            last_feed,
            spool_loaded_at_mm,
            spool_mm,
        )) = postcard::from_bytes(bytes)
        else {
            return false;
        };
        self.fed_mm = fed_mm;
        self.forward_mm = forward_mm;
        self.backward_mm = backward_mm;
        self.furthest_mm = furthest_mm;
        self.hot = hot;
        self.cold_extrusion = cold_extrusion;
        self.flow_mm3_per_s = flow_mm3_per_s;
        self.window_start = window_start;
        self.window_fed_mm = window_fed_mm;
        self.last_feed = last_feed;
        self.spool_loaded_at_mm = spool_loaded_at_mm;
        self.definition.spool.length_mm = spool_mm;
        true
    }

    fn id(&self) -> &str {
        &self.definition.peripheral_id
    }

    fn on_pin(&mut self, _role: PinRole, _value: PinValue, _now: SimTime) -> bool {
        false
    }

    fn on_feed(&mut self, delta_mm: f64, now: SimTime) -> bool {
        let before = self.flags();
        self.fed_mm += delta_mm;
        if self.last_feed.is_none_or(|t| now.saturating_since(t).0 > FLOW_STALE_US) {
            // This feed is the window's starting point.
            self.window_start = now;
            self.window_fed_mm = self.fed_mm;
        }
        if delta_mm > 0.0 {
            self.forward_mm += delta_mm;
            self.cold_extrusion = !self.hot;
        } else {
            self.backward_mm -= delta_mm;
        }
        self.furthest_mm = self.furthest_mm.max(self.fed_mm);
        self.last_feed = Some(now);
        let window = now.saturating_since(self.window_start).0;
        if window >= FLOW_WINDOW_US {
            #[allow(clippy::cast_precision_loss)]
            let seconds = window as f64 * 1e-6;
            self.flow_mm3_per_s = (self.fed_mm - self.window_fed_mm) / seconds * self.filament_area_mm2();
            self.window_start = now;
            self.window_fed_mm = self.fed_mm;
        }
        before != self.flags()
    }

    fn on_hotend(&mut self, celsius: f32, _now: SimTime) -> bool {
        let before = self.flags();
        self.hot = f64::from(celsius) >= self.definition.min_extrusion_temp_c;
        if self.hot {
            self.cold_extrusion = false;
        }
        before != self.flags()
    }

    fn replace_spool(&mut self, length_mm: Option<f64>) -> Option<f64> {
        let length = length_mm.unwrap_or(self.configured_spool_mm);
        self.definition.spool.length_mm = length;
        self.spool_loaded_at_mm = self.forward_mm - self.backward_mm;
        Some(length)
    }

    fn advance(&mut self, now: SimTime) {
        if self.last_feed.is_none_or(|t| now.saturating_since(t).0 > FLOW_STALE_US) {
            self.flow_mm3_per_s = 0.0;
        }
    }

    fn snapshot(&self) -> PeripheralData {
        PeripheralData::Extruder {
            filament_fed_mm: self.fed_mm,
            filament_left_mm: self.filament_left_mm(),
            hot: self.hot,
            retracted: self.retracted(),
            flow_mm3_per_s: self.flow_mm3_per_s,
            cold_extrusion: self.cold_extrusion,
        }
    }
}
