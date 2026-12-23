//! `DeltaCalibrationStrategy` (`calibration = delta`): G32 calibrates the endstop trims (skipped with R) and the
//! delta radius (skipped with E); G29 / G29.1 probe the towers and their opposites. No M-codes.
use super::{minmax3, probe, save_and_reset_compensation, with_zp};
use crate::cfg::{self, Cfg};
use crate::cfmt::xf;
use crate::engine::{Ctx, Reply};
use crate::gcode::Gcode;

/// Delta calibration strategy state.
#[derive(Debug, Clone)]
pub(in crate::modules) struct DeltaCalibration {
    probe_radius: f32,
    initial_height: f32,
    tolerance: f32,
}

fn p(v: f32, precision: usize) -> String {
    xf(f64::from(v), precision)
}

/// `getCoordinates(radius)`: X, Y and Z tower probe points.
fn coordinates(radius: f32) -> [[f32; 2]; 3] {
    let px = 0.866_f32 * radius;
    let py = 0.5_f32 * radius;
    [[-px, -py], [px, -py], [0.0, radius]]
}

const FAILED: &str =
    "Calibration failed to complete, check the initial probe height and/or initial_height settings\n";

impl DeltaCalibration {
    /// `DeltaCalibrationStrategy::configure`; `(strategy, configured)`.
    pub(super) fn configure(cfg: &Cfg, log: &mut Vec<String>) -> (Self, bool) {
        let section = "delta calibration strategy";
        if !cfg.has_section(section) {
            log.push("configure-delta-calibration: no delta calibration strategy section found\n".to_owned());
            return (Self { probe_radius: 0.0, initial_height: 0.0, tolerance: 0.0 }, false);
        }
        let keys = cfg.section(section);
        let s = Self {
            probe_radius: cfg::float(&keys, "radius", 100.0),
            initial_height: cfg::float(&keys, "initial_height", 20.0),
            tolerance: cfg::float(&keys, "tolerance", 0.03),
        };
        (s, true)
    }

    /// `handle_gcode`.
    pub(super) async fn handle_gcode(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        match gc.code {
            32 => {
                ctx.wait_idle().await;
                ctx.with(|b| {
                    save_and_reset_compensation(b);
                });
                if !gc.has('R') && !self.calibrate_endstops(ctx, gc, reply).await {
                    reply.print(FAILED);
                    return true;
                }
                if !gc.has('E') && !self.calibrate_radius(ctx, gc, reply).await {
                    reply.print(FAILED);
                    return true;
                }
                reply.print("Calibration complete, save settings with M500\n");
                true
            }
            29 => {
                if !self.probe_delta_points(ctx, gc, reply).await {
                    reply.print(FAILED);
                }
                true
            }
            _ => false,
        }
    }

    /// `findBed`: home, initial height, probe, back up `probe_height`; the Z to go to after homing.
    async fn find_bed(&self, ctx: &Ctx) -> Option<f32> {
        probe::home(ctx).await;
        let (fast, slow) = with_zp(ctx, |zp, _| (zp.fast_feedrate, zp.slow_feedrate))?;
        probe::move_z(ctx, self.initial_height, fast, false).await;
        if !probe::run_probe(ctx, slow, None, false).await.0 {
            return None;
        }
        let dz = with_zp(ctx, |zp, _| zp.probe_height)?;
        probe::move_z(ctx, dz, fast, true).await;
        Some(ctx.with(|b| b.machine_xyz()[2]))
    }

    /// `doProbeAt` returning the distance, `None` when it failed.
    async fn at(ctx: &Ctx, x: f32, y: f32) -> Option<f32> {
        let (ok, mm) = probe::do_probe_at(ctx, x, y).await;
        ok.then_some(mm)
    }

    fn probe_height(ctx: &Ctx) -> f32 {
        with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0)
    }

    /// `probe_delta_points` (G29).
    async fn probe_delta_points(&self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        let Some(bedht) = self.find_bed(ctx).await else { return false };
        reply.print(format!("initial Bed ht is Z{}\n", p(bedht, 6)));
        let Some(mm) = Self::at(ctx, 0.0, 0.0).await else { return false };
        let dz = Self::probe_height(ctx) - mm;
        reply.print(format!("center probe: {}\n", p(dz, 4)));
        let [t1, t2, t3] = coordinates(self.probe_radius);
        let points = [t1, t2, t3, [0.0, 0.0], [-t1[0], -t1[1]], [-t2[0], -t2[1]], [-t3[0], -t3[1]]];
        let mut max_delta = 0.0_f32;
        let mut last_z: Option<f32> = None;
        let start_z = ctx.with(|b| b.motion.executed_actuator_position()[2] as f32);
        for [x, y] in points {
            let Some(z) = Self::at(ctx, x, y).await else { return false };
            match gc.subcode {
                0 => reply.print(format!("X:{} Y:{} Z:{}\n", p(x, 4), p(y, 4), p(z, 4))),
                1 => reply.print(format!("X{} Y{} Z{}\n", p(x, 4), p(y, 4), p(start_z - z, 4))),
                _ => {}
            }
            match last_z {
                None => last_z = Some(z),
                Some(l) => max_delta = max_delta.max((z - l).abs()),
            }
        }
        reply.print(format!("max delta: {}\n", p(max_delta, 6)));
        true
    }

    /// `set_trim` through the endstops module's `set_trim` request.
    fn set_trim(ctx: &Ctx, t: [f32; 3], reply: &mut Reply) -> bool {
        let ok = ctx.with(|b| match b.modules.endstops.as_mut() {
            Some(es) => {
                es.set_trim(t);
                true
            }
            None => false,
        });
        if ok {
            reply.print(format!("set trim to X:{} Y:{} Z:{}\n", p(t[0], 6), p(t[1], 6), p(t[2], 6)));
        } else {
            reply.print("unable to set trim, are endstops enabled?\n");
        }
        ok
    }

    /// The three tower probes; `None` when one failed.
    async fn towers(
        ctx: &Ctx,
        t: &[[f32; 2]; 3],
        round: i32,
        reply: &mut Reply,
        precision: usize,
    ) -> Option<[f32; 3]> {
        let mut z = [0.0_f32; 3];
        for (i, [x, y]) in t.iter().enumerate() {
            z[i] = Self::at(ctx, *x, *y).await?;
            reply.print(format!("T{}-{round} Z:{}\n", i + 1, p(z[i], precision)));
        }
        Some(z)
    }

    /// `calibrate_delta_endstops`.
    async fn calibrate_endstops(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        let target = gc.arg('I').unwrap_or(self.tolerance);
        if let Some(j) = gc.arg('J') {
            self.probe_radius = j;
        }
        let keep = gc.has('K');
        reply.print(format!(
            "Calibrating Endstops: target {}mm, radius {}mm\n",
            p(target, 6),
            p(self.probe_radius, 6)
        ));
        let t = coordinates(self.probe_radius);
        let mut trim = [0.0_f32; 3];
        if keep {
            // The firmware asks the endstops for "get-trim", a request they do not know.
            reply.print("Could not get current trim, are endstops enabled?\n");
            return false;
        }
        if !Self::set_trim(ctx, [0.0; 3], reply) {
            return false;
        }
        let Some(bedht) = self.find_bed(ctx).await else { return false };
        reply.print(format!("initial start ht is Z{}\n", p(bedht, 6)));
        let Some(mm) = Self::at(ctx, 0.0, 0.0).await else { return false };
        let dz = Self::probe_height(ctx) - mm;
        reply.print(format!("center probe: {}\n", p(dz, 4)));
        if dz.abs() > target {
            reply.print(format!("Probe was not repeatable to {} mm, ({})\n", p(target, 6), p(dz, 6)));
            return false;
        }
        let Some(mut tz) = Self::towers(ctx, &t, 0, reply, 4).await else { return false };
        let trimscale = 1.2522_f32;
        let (mut lo, mut hi) = minmax3(tz);
        if hi - lo <= target {
            reply.print(format!("trim already set within required parameters: delta {}\n", p(hi - lo, 6)));
            return true;
        }
        for i in 1..=10 {
            for k in 0..3 {
                trim[k] += (lo - tz[k]) * trimscale;
            }
            if !Self::set_trim(ctx, trim, reply) {
                return false;
            }
            probe::home(ctx).await;
            let fast = with_zp(ctx, |zp, _| zp.fast_feedrate).unwrap_or(0.0);
            probe::move_z(ctx, bedht, fast, false).await;
            let Some(z) = Self::towers(ctx, &t, i, reply, 4).await else { return false };
            tz = z;
            (lo, hi) = minmax3(tz);
            if hi - lo <= target {
                reply.print(format!("trim set to within required parameters: delta {}\n", p(hi - lo, 6)));
                break;
            }
        }
        if hi - lo > target {
            reply.print(format!(
                "WARNING: trim did not resolve to within required parameters: delta {}\n",
                p(hi - lo, 6)
            ));
        }
        true
    }

    /// `calibrate_delta_radius`.
    async fn calibrate_radius(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        let target = gc.arg('I').unwrap_or(self.tolerance);
        if let Some(j) = gc.arg('J') {
            self.probe_radius = j;
        }
        reply.print(format!(
            "Calibrating delta radius: target {}, radius {}\n",
            p(target, 6),
            p(self.probe_radius, 6)
        ));
        let t = coordinates(self.probe_radius);
        let Some(bedht) = self.find_bed(ctx).await else { return false };
        reply.print(format!("initial start ht is Z{}\n", p(bedht, 6)));
        let Some(mm) = Self::at(ctx, 0.0, 0.0).await else { return false };
        let dz = Self::probe_height(ctx) - mm;
        reply.print(format!("center probe: {}\n", p(dz, 4)));
        if dz.abs() > target {
            reply.print(format!("Probe was not repeatable to {} mm, ({})\n", p(target, 6), p(dz, 6)));
            return false;
        }
        let Some(dc) = Self::at(ctx, 0.0, 0.0).await else { return false };
        reply.print(format!("CT Z:{}\n", p(dc, 3)));
        let cmm = dc;
        // `get_optional` fills R only for delta arm solutions.
        let mut delta_radius = ctx.with(|b| {
            b.motion.set_arm_options(&[]).iter().find(|(k, _)| *k == 'R').map_or(0.0, |(_, v)| *v as f32)
        });
        if delta_radius == 0.0 {
            reply.print("This appears to not be a delta arm solution\n");
            return false;
        }
        let mut good = false;
        let drinc = 2.5_f32;
        for i in 1..=10 {
            let Some([dx, dy, dz]) = Self::towers(ctx, &t, i, reply, 3).await else { return false };
            let m = (dx + dy + dz) / 3.0;
            let d = cmm - m;
            reply.print(format!("C-{i} Z-ave:{} delta: {}\n", p(m, 4), p(d, 3)));
            if d.abs() <= target {
                good = true;
                break;
            }
            delta_radius += d * drinc;
            ctx.with(|b| b.motion.set_arm_options(&[('R', delta_radius)]));
            reply.print(format!("Setting delta radius to: {}\n", p(delta_radius, 4)));
            probe::home(ctx).await;
            let fast = with_zp(ctx, |zp, _| zp.fast_feedrate).unwrap_or(0.0);
            probe::move_z(ctx, bedht, fast, false).await;
        }
        if !good {
            reply.print(format!(
                "WARNING: delta radius did not resolve to within required parameters: {}\n",
                p(target, 6)
            ));
        }
        true
    }
}
