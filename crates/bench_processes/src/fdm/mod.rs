//! FDM extrusion (spec 05 5.5, plan 05 PR-09 to PR-11): every segment that feeds filament on an extruder
//! becomes an `Add` sweep of a stadium bead (`KeepExisting`, flag `DEPOSITED`) along the nozzle path, sized
//! from the flow, the layer height and the nozzle; the checks follow the decision table of 5.5.10.
//!
//! One `ExtrusionProcess` per extruder (5.5.9). The nozzle pose is the segment's tool pose composed with the
//! fixed offset from the active tool mount to the nozzle mount (identity on a printer whose only mount is the
//! hot end; on a hybrid head both mounts sit on one link).
pub mod drag;
pub mod feed_window;
pub mod flow;
pub mod spool;
pub mod support;
pub mod thermal_gate;

use crate::process::{EditToken, PendingEdit, Process, ProcessOutput, WorkpieceQuery};
use crate::warnings::{
    warning, FDM_BED_TEMP_LOW, FDM_COLD_EXTRUSION, FDM_FILAMENT_GRIND, FDM_FLOW_CLAMPED, FDM_OVERLAP_HIGH,
    FDM_OVERTEMP, FDM_TEMP_LOW, FDM_TEMP_UNKNOWN,
};
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_types::snapshot::ExtruderView;
use bench_types::Isometry3;
use bench_workpiece::ops::{AddParams, EditOp, EditReport, StampSweep, SweepPath};
use bench_workpiece::ray_ops::AddPolicy;
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::{default_max_substep, Pose};
use bench_workpiece::types::{flags, MaterialId, TagId};
use feed_window::{FeedWindow, PathPiece};
use flow::{bead_params, stadium_area, ProfileCache, Retraction};
use glam::DVec3;
use serde::Serialize;
use spool::{FilamentRemaining, SpoolModel};
use std::collections::{BTreeMap, BTreeSet};
use thermal_gate::{GateVerdict, ThermalGate};

/// Codes of the thermal gate, latched: raised when a feeding segment first meets the condition, re-armed by a
/// feeding segment that does not.
const GATE_CODES: [&str; 5] =
    [FDM_COLD_EXTRUSION, FDM_FILAMENT_GRIND, FDM_OVERTEMP, FDM_TEMP_LOW, FDM_TEMP_UNKNOWN];

/// The feed window holds at most this many times the last step's reach, so a long travel is not kept.
const WINDOW_CAP_FACTOR: f64 = 1.5;

/// Settings of one extruder's process (spec 05 5.5.1 `ExtrusionParams` and the definition's extruder).
#[derive(Debug, Clone, PartialEq)]
pub struct ExtrusionParams {
    /// Extruder peripheral id (warning subject, spool id).
    pub extruder_id: String,
    /// Position of this extruder in the segment's per-extruder lists.
    pub index: usize,
    /// Nozzle bore, mm.
    pub nozzle_mm: f64,
    /// Filament diameter, mm.
    pub filament_mm: f64,
    /// Deposited material.
    pub material: MaterialId,
    /// Tag of printed surfaces.
    pub tag: TagId,
    /// Offset from the active tool tip to the nozzle tip (tool frame).
    pub nozzle_from_tool: Isometry3,
    /// Whether the extruder has a hot-end heater (paste extruders do not).
    pub has_heater: bool,
    /// Bed adhesion minimum of the material, °C (`None`: not checked).
    pub bed_min_c: Option<f64>,
    /// Bead width limits as nozzle multiples.
    pub width_factors: (f64, f64),
    /// Flow multiplier.
    pub flow_multiplier: f64,
    /// Layer height limits as nozzle multiples (plan 05 PR-10).
    pub height_factors: (f64, f64),
    /// Largest remembered retraction, mm.
    pub max_retraction_mm: f64,
    /// Below `(1 - this) * V` added, `FDM_OVERLAP_HIGH`.
    pub overlap_warn_fraction: f64,
    /// Support check settings.
    pub support: support::SupportParams,
    /// Build plate height in the part frame (the lattice bottom when `None`).
    pub plate_z: Option<f64>,
}

impl ExtrusionParams {
    /// Defaults for a 0.4 mm nozzle and 1.75 mm PLA.
    #[must_use]
    pub fn new(extruder_id: &str, index: usize, material: MaterialId) -> Self {
        Self {
            extruder_id: extruder_id.to_owned(),
            index,
            nozzle_mm: 0.4,
            filament_mm: 1.75,
            material,
            tag: TagId(2),
            nozzle_from_tool: Isometry3::IDENTITY,
            has_heater: true,
            bed_min_c: None,
            width_factors: (0.5, 2.5),
            flow_multiplier: 1.0,
            height_factors: (0.2, 0.9),
            max_retraction_mm: 20.0,
            overlap_warn_fraction: 0.5,
            support: support::SupportParams::default(),
            plate_z: None,
        }
    }

    fn filament_area(&self) -> f64 {
        let r = self.filament_mm / 2.0;
        std::f64::consts::PI * r * r
    }
}

/// Counters shown by the UI (spec 05 5.5.1 `ExtrusionStats`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
pub struct ExtrusionStats {
    /// Filament pushed forward, mm.
    pub filament_used_mm: f64,
    /// Volume the flow asked to deposit, mm³.
    pub commanded_mm3: f64,
    /// Volume the workpiece reported added, mm³.
    pub deposited_mm3: f64,
    /// Beads (edits) asked for.
    pub beads: u64,
    /// Retractions.
    pub retracts: u64,
    /// Filament fed cold (not deposited), mm.
    pub cold_fed_mm: f64,
    /// Beads with the width clamped.
    pub clamped_beads: u64,
    /// Unsupported beads.
    pub unsupported_beads: u64,
    /// Last layer height used, mm.
    pub layer_height_mm: f64,
    /// Hot-end temperature last reported, °C.
    pub hotend_c: Option<f32>,
    /// Bed temperature last reported, °C.
    pub bed_c: Option<f32>,
    /// Spool.
    pub spool: Option<SpoolModel>,
}

/// What a pending bead was for (kept until its report).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct BeadRecord {
    volume_mm3: f64,
    start: DVec3,
    end: DVec3,
    height_mm: f64,
}

/// The extrusion process of one extruder.
#[derive(Debug)]
pub struct ExtrusionProcess {
    params: ExtrusionParams,
    gate: ThermalGate,
    spool: SpoolModel,
    retraction: Retraction,
    profiles: ProfileCache,
    /// Layer height measured per quantized nozzle Z (`round(z / 0.01)`).
    heights: BTreeMap<i64, f64>,
    pending: BTreeMap<u64, BeadRecord>,
    /// Non-feeding path since the last extruder step.
    window: FeedWindow,
    /// Path the last step could cover at the narrowest bead, mm (the nozzle bore before any step).
    reach_mm: f64,
    raised: BTreeSet<&'static str>,
    bed_warned_layer: Option<i64>,
    stats: ExtrusionStats,
}

impl ExtrusionProcess {
    /// A process for one extruder.
    #[must_use]
    pub fn new(params: ExtrusionParams, gate: ThermalGate, spool: SpoolModel) -> Self {
        let reach_mm = params.nozzle_mm;
        Self {
            params,
            gate,
            spool,
            retraction: Retraction::default(),
            profiles: ProfileCache::default(),
            heights: BTreeMap::new(),
            pending: BTreeMap::new(),
            window: FeedWindow::default(),
            reach_mm,
            raised: BTreeSet::new(),
            bed_warned_layer: None,
            stats: ExtrusionStats::default(),
        }
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> ExtrusionStats {
        ExtrusionStats {
            spool: Some(self.spool.clone()),
            retracts: self.retraction.retracts,
            ..self.stats.clone()
        }
    }

    /// The spool.
    #[must_use]
    pub fn spool(&self) -> &SpoolModel {
        &self.spool
    }

    fn raise(&self, code: &'static str, message: String, out: &mut ProcessOutput) {
        out.warnings.push(warning(code, &self.params.extruder_id, message));
    }

    /// Raises `code` once per run of the condition; a false condition re-arms it.
    fn latch(
        &mut self,
        code: &'static str,
        condition: bool,
        message: impl FnOnce() -> String,
        out: &mut ProcessOutput,
    ) {
        if !condition {
            self.raised.remove(code);
        } else if self.raised.insert(code) {
            out.warnings.push(warning(code, &self.params.extruder_id, message()));
        }
    }

    fn nozzle(&self, tool: &Isometry3) -> DVec3 {
        tool.compose(&self.params.nozzle_from_tool).translation
    }

    fn plate_z(&self, workpiece: &dyn WorkpieceQuery) -> f64 {
        self.params.plate_z.unwrap_or_else(|| workpiece.bottom_z())
    }

    /// Layer height at nozzle height `z` over `(x, y)`: the gap to the surface below (the plate when there is
    /// none), measured once per nozzle height and reused while the nozzle stays at that height.
    fn layer_height(&mut self, at: DVec3, workpiece: &dyn WorkpieceQuery) -> f64 {
        #[allow(clippy::cast_possible_truncation)]
        let key = (at.z / 0.01).round() as i64;
        if let Some(h) = self.heights.get(&key) {
            return *h;
        }
        let surface = workpiece.surface_below(at.x, at.y, at.z).unwrap_or_else(|| self.plate_z(workpiece));
        let (lo, hi) = self.params.height_factors;
        let n = self.params.nozzle_mm;
        let h = (at.z - surface).clamp(lo * n, hi * n);
        if self.heights.len() > 4096 {
            self.heights.clear();
        }
        self.heights.insert(key, h);
        h
    }
}

impl Process for ExtrusionProcess {
    fn save_state(&self) -> Option<Vec<u8>> {
        // The profile cache is rebuilt on demand.
        let raised: Vec<&str> = self.raised.iter().copied().collect();
        let feed = (&self.gate, &self.spool, self.spool.latches(), &self.retraction);
        let path = (&self.heights, &self.pending, &self.window, self.reach_mm);
        postcard::to_stdvec(&(feed, path, raised, self.bed_warned_layer, &self.stats)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        type Saved = (
            (ThermalGate, SpoolModel, (bool, bool), Retraction),
            (BTreeMap<i64, f64>, BTreeMap<u64, BeadRecord>, FeedWindow, f64),
            Vec<String>,
            Option<i64>,
            ExtrusionStats,
        );
        let Ok((feed, path, raised, bed_warned_layer, stats)) = postcard::from_bytes::<Saved>(bytes) else {
            return false;
        };
        let Some(raised) = crate::warnings::intern_all(&raised) else { return false };
        let (gate, mut spool, latches, retraction) = feed;
        spool.set_latches(latches);
        (self.gate, self.spool, self.retraction) = (gate, spool, retraction);
        (self.heights, self.pending, self.window, self.reach_mm) = path;
        self.raised = raised;
        self.bed_warned_layer = bed_warned_layer;
        self.stats = stats;
        true
    }

    fn name(&self) -> &'static str {
        "extrusion"
    }

    fn on_reset(&mut self) {
        self.gate.on_reset();
        self.heights.clear();
        self.window.drain();
    }

    fn replace_spool(&mut self, extruder: &str, length_mm: f64) -> bool {
        if extruder != self.params.extruder_id {
            return false;
        }
        self.spool.replace(length_mm);
        true
    }

    fn on_segment(
        &mut self,
        process: usize,
        segment: &ToolMotionSegment,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let index = self.params.index;
        let hotend = segment.hotend_c.get(index).copied().flatten();
        self.stats.hotend_c = hotend;
        self.stats.bed_c = segment.bed_c;
        let delta = segment.extruder_delta_mm.get(index).copied().unwrap_or(0.0);
        let piece = PathPiece {
            id: segment.id,
            tool: segment.tool.clone(),
            t0: segment.t0,
            t1: segment.t1,
            start: self.nozzle(&segment.from),
            end: self.nozzle(&segment.to),
        };
        if delta == 0.0 {
            // Between two extruder steps: held for the next step, or travel once it is too long (feed_window).
            if segment.kind == SegmentKind::Dwell {
                let held = self.window.drain();
                self.travel(held, workpiece, out);
            } else if piece.length() > 0.0 {
                let travel = self.window.push(piece, WINDOW_CAP_FACTOR * self.reach_mm);
                self.travel(travel, workpiece, out);
            }
            return;
        }
        let (at, codes) = self.spool.consume(delta, segment.t0, segment.t1);
        for (code, message) in codes {
            self.raise(code, message, out);
        }
        out.facts.push(FilamentRemaining {
            extruder: self.params.extruder_id.clone(),
            remaining_mm: self.spool.remaining_mm,
            runout_mm: self.spool.runout_mm,
            at,
        });
        let feed = self.retraction.feed(delta, self.params.max_retraction_mm);
        if feed.retracted_mm > 0.0 {
            let held = self.window.drain();
            self.travel(held, workpiece, out);
            return;
        }
        self.stats.filament_used_mm += delta;
        if feed.deposit_mm <= 0.0 {
            return;
        }
        let (verdict, codes) =
            self.gate.verdict(hotend.map(f64::from), self.params.has_heater, segment.t0, segment.t1);
        for code in GATE_CODES {
            let message = codes.iter().find(|c| c.0 == code).map(|c| c.1.clone());
            self.latch(code, message.is_some(), || message.unwrap_or_default(), out);
        }
        let factor = match verdict {
            GateVerdict::ColdNoDeposit => {
                self.stats.cold_fed_mm += feed.deposit_mm;
                return;
            }
            GateVerdict::Deposit(f) => f,
            GateVerdict::Unknown | GateVerdict::Ungated => 1.0,
        };
        if !self.spool.has_filament() {
            return;
        }
        let volume = feed.deposit_mm * self.params.filament_area() * self.params.flow_multiplier;
        let height = self.layer_height(piece.start, workpiece);
        // The step's volume covers the path since the previous step, as far as one step can reach at the
        // narrowest bead (so a bead is never widened beyond its volume).
        let narrowest =
            stadium_area((self.params.width_factors.0 * self.params.nozzle_mm).max(height), height);
        self.reach_mm = volume / narrowest;
        if !self.window.at_height(piece.start.z) {
            let held = self.window.drain();
            self.travel(held, workpiece, out);
        }
        let travel = self.window.trim(self.reach_mm - piece.length());
        self.travel(travel, workpiece, out);
        let mut pieces = self.window.drain();
        pieces.push(piece);
        self.deposit(process, &pieces, volume, height, factor, segment.bed_c, workpiece, out);
    }

    fn on_edit_report(
        &mut self,
        token: &EditToken,
        report: &EditReport,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let Some(bead) = self.pending.remove(&token.segment_id) else { return };
        self.stats.deposited_mm3 += report.added_volume_mm3;
        let fraction = self.params.overlap_warn_fraction;
        let (added, wanted) = (report.added_volume_mm3, bead.volume_mm3);
        self.latch(
            FDM_OVERLAP_HIGH,
            added < (1.0 - fraction) * wanted,
            || format!("only {added:.4} of {wanted:.4} mm³ deposited; the rest overlapped existing material"),
            out,
        );
        support::check(self, &bead, workpiece, out);
    }

    fn stats_json(&self) -> serde_json::Value {
        serde_json::to_value(self.stats()).unwrap_or_default()
    }

    fn extruder_view(&self) -> Option<ExtruderView> {
        let s = &self.stats;
        Some(ExtruderView {
            id: self.params.extruder_id.clone(),
            material: self.spool.material.clone(),
            filament_remaining_mm: self.spool.remaining_mm,
            filament_initial_mm: self.spool.initial_mm,
            filament_remaining_g: self.spool.remaining_g(),
            runout: !self.spool.has_filament(),
            filament_used_mm: s.filament_used_mm,
            deposited_mm3: s.deposited_mm3,
            commanded_mm3: s.commanded_mm3,
            beads: s.beads,
            layer_height_mm: s.layer_height_mm,
            hotend_c: s.hotend_c,
            bed_c: s.bed_c,
        })
    }
}

impl ExtrusionProcess {
    /// Path that turned out to be travel: the feed stopped, and the nozzle must not pass through material.
    fn travel(&mut self, pieces: Vec<PathPiece>, wp: &dyn WorkpieceQuery, out: &mut ProcessOutput) {
        if pieces.is_empty() {
            return;
        }
        self.gate.feed_stopped();
        for piece in pieces {
            if piece.length() > 0.0 {
                drag::travel_check(self, piece.start, piece.end, wp, out);
            }
        }
    }

    /// Lays `volume` (one step) as one bead over `pieces`, shared by length: one `Add` sweep per piece.
    #[allow(clippy::too_many_arguments)]
    fn deposit(
        &mut self,
        process: usize,
        pieces: &[PathPiece],
        volume: f64,
        height: f64,
        factor: f64,
        bed_c: Option<f32>,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let path_mm: f64 = pieces.iter().map(PathPiece::length).sum();
        for piece in pieces {
            drag::dragging_check(self, piece.start, piece.end, height, workpiece, out);
        }
        let Some(bead) =
            bead_params(volume, path_mm, height, self.params.nozzle_mm, self.params.width_factors)
        else {
            return;
        };
        if bead.placed_fraction < 1.0 {
            self.stats.clamped_beads += 1;
        }
        let wanted = bead.wanted_width_mm;
        let clamped = bead.placed_fraction < 1.0;
        let lost = 100.0 * (1.0 - bead.placed_fraction);
        self.latch(
            FDM_FLOW_CLAMPED,
            clamped,
            || format!("bead width {wanted:.3} mm outside the nozzle's range; {lost:.0}% of the volume not placed"),
            out,
        );
        self.stats.layer_height_mm = height;
        self.bed_check(pieces[0].start, height, bed_c, workpiece, out);
        // Below the recommended temperature the width shrinks by the gate's factor (spec 05 5.5.3).
        let (profile, _width, h) =
            self.profiles.bead((bead.width_mm * factor).max(bead.height_mm), bead.height_mm);
        let substep = default_max_substep(workpiece.pitch_mm(), profile.feature_radius_mm);
        let lift = DVec3::new(0.0, 0.0, -h);
        let placed = volume * bead.placed_fraction;
        self.stats.commanded_mm3 += placed;
        let now = pieces[pieces.len() - 1].t1;
        for piece in pieces {
            let length = piece.length();
            if length <= 0.0 {
                continue;
            }
            let sweep = StampSweep {
                body: StampBody::revolved(profile.clone()),
                path: SweepPath {
                    start: Pose::new(piece.start + lift, DVec3::Z),
                    end: Pose::new(piece.end + lift, DVec3::Z),
                    max_substep_mm: substep,
                },
                tag: self.params.tag,
            };
            let share = placed * length / path_mm;
            self.stats.beads += 1;
            self.pending.insert(
                piece.id,
                BeadRecord { volume_mm3: share, start: piece.start, end: piece.end, height_mm: h },
            );
            let token = EditToken {
                process,
                segment_id: piece.id,
                assembly_id: None,
                tool: piece.tool.clone(),
                t0: piece.t0,
                // Applied now: the op log stays in time order.
                t1: now,
                path_mm: length,
                rpm: 0.0,
                tip_part_mm: None,
            };
            let params = AddParams {
                material: self.params.material,
                policy: AddPolicy::KeepExisting,
                flags: flags::DEPOSITED,
            };
            out.edits.push(PendingEdit { token, op: EditOp::Add { sweep, params } });
        }
    }

    /// `FDM_BED_TEMP_LOW` once per layer for first-layer beads on a bed below the material's minimum.
    fn bed_check(
        &mut self,
        at: DVec3,
        height: f64,
        bed_c: Option<f32>,
        wp: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let (Some(min), Some(bed)) = (self.params.bed_min_c, bed_c) else { return };
        let plate = self.plate_z(wp);
        if at.z - height - plate > height {
            return;
        }
        #[allow(clippy::cast_possible_truncation)]
        let layer = (at.z / 0.01).round() as i64;
        if f64::from(bed) < min && self.bed_warned_layer != Some(layer) {
            self.bed_warned_layer = Some(layer);
            self.raise(
                FDM_BED_TEMP_LOW,
                format!("first layer on a {bed:.1} °C bed, below the material's {min:.0} °C"),
                out,
            );
        }
    }
}
