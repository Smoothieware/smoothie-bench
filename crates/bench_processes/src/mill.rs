//! Milling, routing and drilling (spec 05 5.4): every feed segment with the spindle at speed becomes a
//! `Subtract` sweep of the loaded tool's body in the part frame; checks follow the decision table of 5.4.7.
//! Checks: no tool, spindle off, spin-up and direction, rapid in material, plunge kind and feed, shank, holder,
//! table and fixture collisions, depth past the flutes, full slots with small tools, chip load against the tool
//! and the harder engaged material, air cutting and (optional) tool wear.
pub mod cutting;
pub mod holder;
mod turning;

use crate::process::{EditToken, MillingReading, PendingEdit, Process, ProcessOutput, WorkpieceQuery};
use crate::spindle::SpindleState;
use crate::tools::{ToolDefinition, ToolLibrary, ToolShape};
use crate::warnings::{self, warning};
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_types::warning::{CollisionEvidence, CollisionLocation};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{EditOp, EditReport, StampSweep, SweepPath};
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::{default_max_substep, Pose};
use bench_workpiece::tool_profile::default_chord_error;
use bench_workpiece::types::TagId;
use cutting::CutMaterials;
use glam::DVec3;
use holder::FixtureBox;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Radius loss at which a worn cutter's body is rebuilt, mm (plan 05 PR-18).
const WEAR_STEP_MM: f64 = 0.005;

/// Settings of the milling process (spec 05 5.4.1 `MillParams`, M3 subset).
#[derive(Debug, Clone, PartialEq)]
pub struct MillParams {
    /// Spin-up and spin-down time, s (cutting waits for 90 percent of the target).
    pub spindle_spin_up_s: f64,
    /// Tool axis of the mount, tool frame (spec 03 3.5; default `(0, 0, -1)`).
    pub tool_axis: DVec3,
    /// Feed time removing nothing before `MILL_AIR_CUTTING`, s.
    pub air_cut_notice_after_s: f64,
    /// Workpiece tag given to milled surfaces.
    pub tag: TagId,
    /// Subject of warnings (the mount id).
    pub subject: String,
    /// Vises, fixtures and chucks the tool must not touch.
    pub fixtures: Vec<FixtureBox>,
    /// The stock rests on a table: going below it is a collision.
    pub table: bool,
    /// `crash_policy = Pause`: a collision asks the bench to pause.
    pub pause_on_crash: bool,
    /// Life of tools that declare none ([`ToolDefinition::life_mm3`]), mm^3 of aluminium; `None` never wears them.
    pub tool_life_mm3: Option<f64>,
}

impl Default for MillParams {
    fn default() -> Self {
        Self {
            spindle_spin_up_s: 2.0,
            tool_axis: DVec3::new(0.0, 0.0, -1.0),
            air_cut_notice_after_s: 3.0,
            tag: TagId(1),
            subject: "spindle".into(),
            fixtures: Vec::new(),
            table: false,
            pause_on_crash: false,
            tool_life_mm3: None,
        }
    }
}

/// Counters shown by the UI (spec 05 5.4.3).
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
pub struct MillStats {
    /// Time cutting at speed, µs.
    pub cutting_time_us: u64,
    /// Time moving with the spindle off, µs.
    pub rapid_time_us: u64,
    /// Material removed, mm^3.
    pub removed_mm3: f64,
    /// Path length of cutting moves, mm.
    pub distance_cut_mm: f64,
    /// Rapid-in-material events.
    pub rapid_in_material: u64,
    /// Edits asked for.
    pub edits: u64,
    /// Largest radial engagement seen (fraction of the diameter).
    pub max_engagement: f64,
}

/// Keep legacy tool-only checkpoint keys. Valid library ids never contain a
/// colon, so an arbitrary assembly id (even one containing colons) is unambiguous.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
#[serde(transparent)]
struct CutterKey(String);

impl CutterKey {
    fn new(tool: &ToolId, assembly: Option<&str>) -> Self {
        Self(match assembly {
            Some(id) => format!("{}:{id}", tool.as_str()),
            None => tool.as_str().to_owned(),
        })
    }

    fn library_id(&self) -> ToolId {
        ToolId::new(self.0.split_once(':').map_or(self.0.as_str(), |(tool, _)| tool))
    }
}

/// The milling process.
#[derive(Debug)]
pub struct MillProcess {
    origin: DVec3,
    library: ToolLibrary,
    params: MillParams,
    spindle: SpindleState,
    bodies: BTreeMap<CutterKey, (StampBody, f64)>,
    /// Whole [`WEAR_STEP_MM`] steps each tool's radius has lost.
    wear_steps: BTreeMap<CutterKey, f64>,
    raised: BTreeSet<&'static str>,
    air_us: u64,
    stats: MillStats,
    last_cut: (SimTime, Option<[f64; 3]>),
    materials: MaterialTable,
    /// Materials under the tool for the edits not yet reported, by segment id.
    engaged: BTreeMap<u64, CutMaterials>,
    /// Wear-weighted volume removed per tool, mm^3.
    worn: BTreeMap<CutterKey, f64>,
}

impl MillProcess {
    /// A milling process using `library`.
    #[must_use]
    pub fn new(library: ToolLibrary, params: MillParams) -> Self {
        let spindle = SpindleState::new(params.spindle_spin_up_s);
        Self {
            origin: DVec3::ZERO,
            library,
            params,
            spindle,
            bodies: BTreeMap::new(),
            wear_steps: BTreeMap::new(),
            raised: BTreeSet::new(),
            air_us: 0,
            stats: MillStats::default(),
            last_cut: (SimTime(0), None),
            materials: MaterialTable::builtin(),
            engaged: BTreeMap::new(),
            worn: BTreeMap::new(),
        }
    }

    /// Uses `materials` (the built-ins plus the user's) instead of the built-ins.
    #[must_use]
    pub fn with_materials(mut self, materials: MaterialTable) -> Self {
        self.materials = materials;
        self
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> &MillStats {
        &self.stats
    }

    /// Raises `code` once per run of the condition; a false condition re-arms it.
    fn latch(
        &mut self,
        code: &'static str,
        condition: bool,
        message: impl FnOnce() -> String,
        out: &mut ProcessOutput,
    ) -> bool {
        if !condition {
            self.raised.remove(code);
        } else if self.raised.insert(code) {
            out.warnings.push(warning(code, &self.params.subject, message()));
            return true;
        }
        false
    }

    /// Evidence for a collision: the involved bodies and the `contact` the test found. Without one (the shank and
    /// holder tests against material answer yes or no) it is the tool tip at the end of the segment, labelled so.
    fn collision(
        segment: &ToolMotionSegment,
        end: &Pose,
        hit: (&str, &str, &str),
        contact: Option<DVec3>,
        out: &mut ProcessOutput,
    ) {
        let (tool_id, tool_part, body) = hit;
        out.collisions.push(CollisionEvidence {
            body: body.to_owned(),
            tool_id: tool_id.to_owned(),
            tool_part: tool_part.to_owned(),
            segment_id: segment.id.to_string(),
            part_position_mm: Some(contact.unwrap_or(end.position).to_array()),
            location: if contact.is_some() {
                CollisionLocation::Contact
            } else {
                CollisionLocation::ToolTipAtDetection
            },
        });
    }

    /// Tip pose of a tool-frame isometry in the part frame: the tip and the body axis (tip to shank).
    fn pose(&self, iso: &Isometry3) -> Pose {
        let axis = -(iso.rotation * self.params.tool_axis);
        Pose::new(iso.translation, axis)
    }

    /// Direction, plunge feed and collision checks, which apply whatever the spindle does.
    fn crash_checks(
        &mut self,
        tool: &ToolDefinition,
        segment: &ToolMotionSegment,
        poses: (Pose, Pose),
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        let id = tool.id.as_str();
        let wrong = self.spindle.on()
            && tool
                .spindle_direction
                .is_some_and(|d| d.is_counterclockwise() != segment.spindle_counterclockwise);
        self.latch(
            warnings::MILL_WRONG_SPINDLE_DIRECTION,
            wrong,
            || format!("{id} turns the wrong way for its cutting edges"),
            out,
        );
        let (start, end) = poses;
        let path_mm = start.position.distance(end.position);
        let down = -(end.position - start.position).dot(start.axis);
        let dt = micros(segment);
        if let Some(limit) = tool.plunge_feed_limit_mm_min {
            #[allow(clippy::cast_precision_loss)]
            let feed = if dt > 0 { path_mm / (dt as f64 * 1e-6) * 60.0 } else { 0.0 };
            let fast = segment.kind == SegmentKind::Feed && down > 0.5 * path_mm && feed > limit * 1.001;
            self.latch(
                warnings::MILL_PLUNGE_TOO_FAST,
                fast,
                || format!("{id} plunged at {feed:.0} mm/min, above {limit:.0}"),
                out,
            );
        }
        let shank = holder::shank_hits(workpiece, tool, poses);
        if self.latch(
            warnings::MILL_SHANK_COLLISION,
            shank,
            || format!("the shank of {id} touched material"),
            out,
        ) {
            Self::collision(segment, &end, (id, "shank", "material"), None, out);
        }
        let holder_hit = holder::holder_hits(workpiece, tool, poses);
        if self.latch(
            warnings::MILL_HOLDER_COLLISION,
            holder_hit,
            || format!("the holder of {id} touched material"),
            out,
        ) {
            Self::collision(segment, &end, (id, "holder", "material"), None, out);
        }
        let hit = holder::fixture_hit(workpiece, tool, poses, &self.params.fixtures, self.params.table);
        let table = hit.is_some();
        let body = hit.as_ref().map_or("", |hit| hit.body.as_str());
        let is_new = self.latch(warnings::MILL_TABLE_COLLISION, table, || format!("{id} hit {body}"), out);
        if let (true, Some(hit)) = (is_new, &hit) {
            Self::collision(segment, &end, (id, hit.tool_part, &hit.body), hit.contact, out);
        }
        if (shank || holder_hit || table) && self.params.pause_on_crash {
            out.pause = true;
        }
    }

    /// Adds a report's volume to the tool's wear.
    fn wear(&mut self, tool: &ToolDefinition, key: &CutterKey, removed_mm3: f64, factor: f64, out: &mut ProcessOutput) {
        // Every cutter's use is counted; only one with a declared life gets thinner and is ever spent.
        // Look up first: the id is only cloned the first time a tool is seen, not on every report.
        if !self.worn.contains_key(key) {
            self.worn.insert(key.clone(), tool.used_mm3);
        }
        let worn = self.worn.get_mut(key).expect("wear entry was just ensured");
        *worn += removed_mm3 * factor;
        let Some(life) = tool.life_mm3.or(self.params.tool_life_mm3).filter(|l| *l > 0.0) else { return };
        let left = (1.0 - *worn / life).max(0.0);
        // A worn cutter is thinner: its body is rebuilt each time the radius loses another step.
        let steps = ((1.0 - left) * tool.worn_radius_loss_mm / WEAR_STEP_MM).floor();
        let seen = self.wear_steps.get(key).copied().unwrap_or(0.0);
        if steps > seen {
            self.wear_steps.insert(key.clone(), steps);
            self.bodies.remove(key);
        }
        self.latch(
            warnings::MILL_TOOL_WORN,
            left < 0.1,
            || format!("{} has {:.0}% of its life left", key.0, left * 100.0),
            out,
        );
    }

    fn body(&mut self, tool: &ToolDefinition, key: &CutterKey, pitch: f64) -> Option<(StampBody, f64)> {
        if let Some(found) = self.bodies.get(key) {
            return Some(found.clone());
        }
        let mut worn = tool.clone();
        // Wear from earlier sessions thins the cutter before it removes anything.
        let life = tool.life_mm3.or(self.params.tool_life_mm3).filter(|life| *life > 0.0);
        let carried = life.map_or(0.0, |life| {
            ((tool.used_mm3 / life).min(1.0) * tool.worn_radius_loss_mm / WEAR_STEP_MM).floor()
        });
        let steps = self.wear_steps.get(key).copied().unwrap_or(0.0).max(carried);
        worn.diameter_mm -= 2.0 * WEAR_STEP_MM * steps;
        let profile = worn.profile(default_chord_error(pitch))?;
        let substep = default_max_substep(pitch, profile.feature_radius_mm);
        let entry = (StampBody::revolved(profile), substep);
        self.bodies.insert(key.clone(), entry.clone());
        Some(entry)
    }
}

fn micros(segment: &ToolMotionSegment) -> u64 {
    segment.t1.0.saturating_sub(segment.t0.0)
}

impl Process for MillProcess {
    fn save_state(&self) -> Option<Vec<u8>> {
        // The stamp bodies are a cache of the tools and their wear steps.
        let raised: Vec<&str> = self.raised.iter().copied().collect();
        postcard::to_stdvec(&(
            &self.spindle,
            &self.wear_steps,
            raised,
            self.air_us,
            &self.stats,
            &self.engaged,
            &self.worn,
        ))
        .ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        type Saved = (
            SpindleState,
            BTreeMap<CutterKey, f64>,
            Vec<String>,
            u64,
            MillStats,
            BTreeMap<u64, CutMaterials>,
            BTreeMap<CutterKey, f64>,
        );
        let Ok((spindle, wear_steps, raised, air_us, stats, engaged, worn)) =
            postcard::from_bytes::<Saved>(bytes)
        else {
            return false;
        };
        let Some(raised) = warnings::intern_all(&raised) else { return false };
        self.bodies.clear();
        self.spindle = spindle;
        self.wear_steps = wear_steps;
        self.raised = raised;
        self.air_us = air_us;
        self.stats = stats;
        self.last_cut = (SimTime(0), None);
        self.engaged = engaged;
        self.worn = worn;
        true
    }

    fn consumables(&self) -> Vec<bench_types::consumable::ConsumableView> {
        self.worn
            .iter()
            .map(|(tool, used)| bench_types::consumable::ConsumableView {
                id: tool.0.clone(),
                kind: "cutter".to_owned(),
                used: *used,
                limit: self.library.get(&tool.library_id()).and_then(|t| t.life_mm3).or(self.params.tool_life_mm3),
                unit: "mm3".to_owned(),
            })
            .collect()
    }

    fn name(&self) -> &'static str {
        "mill"
    }

    fn on_segment(
        &mut self,
        process: usize,
        segment: &ToolMotionSegment,
        workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        // The commanded target, timed at the command: the segment's own `spindle_rpm` already follows the
        // machine model's lag and would restart this ramp on every segment.
        self.spindle
            .command(segment.spindle_command_time.min(segment.t0), f64::from(segment.spindle_target_rpm));
        if segment.kind == SegmentKind::Dwell {
            return;
        }
        let tool =
            segment.tool.as_ref().and_then(|id| self.library.get(id)).filter(|t| t.is_cutter()).cloned();
        let spindle_on = self.spindle.on();
        let Some(tool) = tool else {
            let name = segment
                .tool
                .as_ref()
                .map_or_else(|| "no tool".to_owned(), |id| format!("tool {}", id.as_str()));
            self.latch(
                warnings::MILL_NO_TOOL,
                spindle_on,
                || format!("spindle running with {name} loaded (not a cutter in the tool library)"),
                out,
            );
            return;
        };
        self.latch(warnings::MILL_NO_TOOL, false, String::new, out);
        if tool.kind == bench_config::definition::ToolKind::Turning {
            self.turn(process, segment, &tool, workpiece, out);
            return;
        }
        let key = CutterKey::new(&tool.id, segment.assembly_id.as_deref());
        let Some((body, substep)) = self.body(&tool, &key, workpiece.pitch_mm()) else { return };
        let (start, end) = (self.pose(&segment.from), self.pose(&segment.to));
        let path_mm = start.position.distance(end.position);
        self.crash_checks(&tool, segment, (start, end), workpiece, out);
        let sweep = StampSweep {
            body,
            path: SweepPath { start, end, max_substep_mm: substep },
            tag: self.params.tag,
        };
        if !spindle_on {
            self.stats.rapid_time_us += micros(segment);
            let hit = path_mm > 0.0 && workpiece.sweep_overlaps(&sweep, false);
            self.latch(
                warnings::MILL_CUT_WITHOUT_SPINDLE,
                hit,
                || format!("{} moved through material with the spindle off", tool.id.as_str()),
                out,
            );
            return;
        }
        self.latch(warnings::MILL_CUT_WITHOUT_SPINDLE, false, String::new, out);
        if !self.spindle.at_speed(segment.t1) {
            let hit = path_mm > 0.0 && workpiece.sweep_overlaps(&sweep, false);
            let rpm = self.spindle.effective(segment.t1);
            let target = self.spindle.target();
            self.latch(
                warnings::MILL_SPINDLE_NOT_AT_SPEED,
                hit,
                || format!("cutting at {rpm:.0} rpm before the spindle reached 90% of {target:.0} rpm"),
                out,
            );
            return;
        }
        self.latch(warnings::MILL_SPINDLE_NOT_AT_SPEED, false, String::new, out);
        if path_mm <= 0.0 {
            return;
        }
        if segment.kind == SegmentKind::Rapid {
            let hit = workpiece.sweep_overlaps(&sweep, true);
            if hit {
                self.stats.rapid_in_material += 1;
            }
            self.latch(warnings::MILL_RAPID_IN_MATERIAL, hit, || "rapid move through material".into(), out);
        }
        let axial_down = -(end.position - start.position).dot(start.axis);
        if axial_down > 0.5 * path_mm && !tool.plunges() {
            let hit = workpiece.sweep_overlaps(&sweep, true);
            self.latch(
                warnings::MILL_PLUNGE_NON_CENTER_CUTTING,
                hit,
                || format!("{} is not center cutting and plunged axially", tool.id.as_str()),
                out,
            );
        }
        self.stats.edits += 1;
        let material = cutting::sample(workpiece, &tool, end.position);
        self.engaged.insert(segment.id, material);
        // A radial or shallow cut can remove material with the centre of the tip in air.
        // Preserve the tip of the matching sweep before the edit changes the stock.
        let touched_stock = workpiece.material_at(end.position).is_some_and(|material| material != 0)
            || workpiece.sweep_overlaps(&sweep, true);
        let token = EditToken {
            process,
            segment_id: segment.id,
            assembly_id: segment.assembly_id.clone(),
            tool: Some(tool.id.clone()),
            t0: segment.t0,
            t1: segment.t1,
            path_mm,
            rpm: self.spindle.effective(segment.t1),
            tip_part_mm: touched_stock.then(|| end.position.to_array()),
        };
        out.edits.push(PendingEdit { token, op: EditOp::Subtract { sweep } });
    }

    fn on_edit_report(
        &mut self,
        token: &EditToken,
        report: &EditReport,
        _workpiece: &dyn WorkpieceQuery,
        out: &mut ProcessOutput,
    ) {
        // A coalesced edit reports once for its whole run: the entries of the run's earlier segments go too.
        let kept = self.engaged.split_off(&token.segment_id.saturating_add(1));
        let engaged = std::mem::replace(&mut self.engaged, kept).remove(&token.segment_id).unwrap_or_default();
        let dt = token.t1.0.saturating_sub(token.t0.0);
        self.stats.cutting_time_us += dt;
        self.stats.distance_cut_mm += token.path_mm;
        self.stats.removed_mm3 += report.removed_volume_mm3;
        let removed = report.removed_volume_mm3 > 0.0;
        if removed {
            self.last_cut = (token.t1, token.tip_part_mm);
        }
        self.air_us = if removed { 0 } else { self.air_us + dt };
        #[allow(clippy::cast_precision_loss)]
        let air_s = self.air_us as f64 * 1e-6;
        let limit = self.params.air_cut_notice_after_s;
        self.latch(
            warnings::MILL_AIR_CUTTING,
            air_s > limit,
            || format!("feed moves removed nothing for {air_s:.1} s"),
            out,
        );
        let Some(tool) = token.tool.as_ref().and_then(|id| self.library.get(id)).cloned() else { return };
        if !removed || report.partial || tool.kind == bench_config::definition::ToolKind::Turning {
            return;
        }
        let key = CutterKey::new(&tool.id, token.assembly_id.as_deref());
        self.wear(&tool, &key, report.removed_volume_mm3, engaged.wear_factor(&self.materials), out);
        self.latch(
            warnings::MILL_MIXED_MATERIAL,
            engaged.mixed(),
            || "two materials engaged: the harder one's limits apply".into(),
            out,
        );
        let depth = report.max_depth_below_surface_mm;
        let pitch_slack = 1e-3;
        let flute = tool.flute_length_mm;
        self.latch(
            warnings::MILL_DEPTH_EXCEEDS_FLUTE,
            flute > 0.0 && depth > flute + pitch_slack,
            || {
                format!(
                    "depth of cut {depth:.2} mm exceeds the {flute:.2} mm cutting length of {}",
                    tool.id.as_str()
                )
            },
            out,
        );
        if token.path_mm > 0.0 && depth > 0.0 {
            let engagement = report.removed_volume_mm3 / (token.path_mm * depth * tool.diameter_mm);
            self.stats.max_engagement = self.stats.max_engagement.max(engagement);
            let d = tool.diameter_mm;
            self.latch(
                warnings::MILL_FULL_SLOT,
                engagement > 0.9 && d < 3.0,
                || format!("full-width slot with a {d} mm tool"),
                out,
            );
        }
        if let (Some([low, high]), true) = (tool.chip_load_mm_per_tooth, dt > 0 && token.rpm > 0.0) {
            #[allow(clippy::cast_precision_loss)]
            let feed_mm_min = token.path_mm / (dt as f64 * 1e-6) * 60.0;
            let chip = feed_mm_min / (token.rpm * f64::from(tool.flutes.max(1)));
            let high = engaged.max_chip_load(&self.materials).map_or(high, |m| m.min(high));
            self.latch(
                warnings::MILL_CHIP_LOAD_HIGH,
                chip > high,
                || {
                    format!(
                        "chip load {chip:.4} mm/tooth above {high} ({feed_mm_min:.0} mm/min at {:.0} rpm)",
                        token.rpm
                    )
                },
                out,
            );
            self.latch(
                warnings::MILL_CHIP_LOAD_LOW,
                chip < 0.2 * low,
                || format!("chip load {chip:.4} mm/tooth below 20% of {low} (rubbing)"),
                out,
            );
        }
    }

    fn on_reset(&mut self) {
        self.engaged.clear();
        self.raised.clear();
        self.air_us = 0;
    }

    fn set_part_origin(&mut self, origin: DVec3) {
        self.origin = origin;
    }

    fn set_fixtures(&mut self, fixtures: &[FixtureBox]) {
        self.params.fixtures = fixtures.to_vec();
    }

    fn milling_reading(&self) -> Option<MillingReading> {
        Some(MillingReading {
            removed_mm3: self.stats.removed_mm3,
            time: self.last_cut.0,
            tip_part_mm: self.last_cut.1,
        })
    }

    fn stats_json(&self) -> serde_json::Value {
        serde_json::to_value(&self.stats).unwrap_or_default()
    }
}
