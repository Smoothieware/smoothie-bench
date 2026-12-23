//! `DeltaGridStrategy` (`leveling = delta grid`): G29 (grid) and G29.1 (spiral) test the bed, G31 probes the
//! grid, extrapolates the corners and installs the transform; M370/M561 clear it, M374 saves `/sd/delta.grid`
//! (M374.1 deletes it), M375 loads it (M375.1 prints it), M565 and M500. It has no G32.
use super::{c_int, c_u8, probe, save_and_reset_compensation, with_zp};
use crate::cfg::{self, Cfg};
use crate::cfmt::{xf, xfw};
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;
use crate::motion::Compensation;
use std::fmt::Write as _;

/// `GRIDFILE`.
const GRIDFILE: &str = "/sd/delta.grid";

/// Delta grid strategy state.
#[derive(Debug, Clone)]
pub(super) struct DeltaGrid {
    /// `configure` succeeded and its M-codes are registered.
    pub registered: bool,
    /// `grid_size * grid_size` heights (empty when configure failed).
    grid: Vec<f32>,
    grid_size: u8,
    tolerance: f32,
    save: bool,
    do_home: bool,
    grid_radius: f32,
    initial_height: f32,
    probe_offsets: [f32; 3],
}

fn p(v: f32, precision: usize) -> String {
    xf(f64::from(v), precision)
}

impl DeltaGrid {
    /// `DeltaGridStrategy::configure` (the object exists even when it fails).
    pub(super) fn configure(cfg: &Cfg, log: &mut Vec<String>) -> Self {
        let mut s = Self {
            registered: false,
            grid: Vec::new(),
            grid_size: 0,
            tolerance: 0.0,
            save: false,
            do_home: false,
            grid_radius: 0.0,
            initial_height: 0.0,
            probe_offsets: [0.0; 3],
        };
        let section = "delta grid leveling strategy";
        if !cfg.has_section(section) {
            log.push("configure-delta-grid: no delta grid leveling strategy section found\n".to_owned());
            return s;
        }
        let keys = cfg.section(section);
        s.grid_size = c_u8(cfg::float(&keys, "size", 7.0));
        s.tolerance = cfg::float(&keys, "tolerance", 0.03);
        s.save = cfg::boolean(&keys, "save", false);
        s.do_home = cfg::boolean(&keys, "do_home", true);
        s.grid_radius = cfg::float(&keys, "radius", 50.0);
        s.initial_height = cfg::float(&keys, "initial_height", 10.0);
        let v: Vec<f32> = cfg::string(&keys, "probe_offsets", "0,0,0").split(',').map(cfg::strtof).collect();
        if v.len() >= 3 {
            s.probe_offsets = [v[0], v[1], v[2]];
        }
        let n = usize::from(s.grid_size);
        s.grid = vec![f32::NAN; n * n];
        s.registered = true;
        s
    }

    /// The transform `doCompensation` applies with the current data.
    pub(super) fn snapshot(&self) -> Compensation {
        Compensation::DeltaGrid { grid: self.grid.clone(), size: self.grid_size, radius: self.grid_radius }
    }

    fn cell(&self, index: i32) -> f32 {
        usize::try_from(index).ok().and_then(|i| self.grid.get(i)).copied().unwrap_or(f32::NAN)
    }

    fn set_cell(&mut self, index: i32, value: f32) {
        if let Some(c) = usize::try_from(index).ok().and_then(|i| self.grid.get_mut(i)) {
            *c = value;
        }
    }

    fn reset_bed_level(&mut self) {
        self.grid.fill(f32::NAN);
    }

    fn set_adjust(&self, b: &mut Board, on: bool) {
        if on {
            b.motion.set_compensation(self.snapshot());
        } else {
            save_and_reset_compensation(b);
        }
    }

    /// `handle_gcode`.
    pub(super) async fn handle_gcode(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        match gc.code {
            29 => {
                ctx.wait_idle().await;
                let mut n = gc.arg('I').map_or(0, c_int);
                let radius = gc.arg('J').unwrap_or(self.grid_radius);
                if gc.subcode == 1 {
                    if n == 0 {
                        n = 50;
                    }
                    self.probe_spiral(ctx, n, radius, reply).await;
                } else {
                    if n == 0 {
                        n = 7;
                    }
                    self.probe_grid(ctx, n, radius, reply).await;
                }
                true
            }
            31 => {
                ctx.wait_idle().await;
                if self.do_probe(ctx, gc, reply).await {
                    reply.print("Probe completed. Use M374 to save it\n");
                } else {
                    reply.print(
                        "Probe failed to complete, check the initial probe height and/or initial_height settings\n",
                    );
                }
                true
            }
            _ => false,
        }
    }

    /// `handle_mcode`.
    pub(super) fn handle_mcode(&mut self, b: &mut Board, gc: &Gcode, reply: &mut Reply) -> bool {
        match gc.code {
            370 | 561 => {
                self.set_adjust(b, false);
                self.reset_bed_level();
                reply.print("grid cleared and disabled\n");
            }
            374 => {
                if gc.subcode == 1 {
                    if let Some(path) = b.sd.resolve_mut(GRIDFILE) {
                        let _ = std::fs::remove_file(path);
                    }
                    reply.print(format!("{GRIDFILE} deleted\n"));
                } else {
                    self.save_grid(b, reply);
                }
            }
            375 => {
                if gc.subcode == 1 {
                    self.print_bed_level(reply);
                } else if self.load_grid(b, reply) {
                    self.set_adjust(b, true);
                }
            }
            565 => self.probe_offsets = ['X', 'Y', 'Z'].map(|c| gc.arg(c).unwrap_or(0.0)),
            500 => {
                let o = self.probe_offsets.map(|v| p(v, 5));
                reply.print(format!(";Probe offsets:\nM565 X{} Y{} Z{}\n", o[0], o[1], o[2]));
                if self.save {
                    if !self.cell(0).is_nan() {
                        reply.print(";Load saved grid\nM375\n");
                    } else if gc.subcode == 3 {
                        reply.print(";WARNING No grid to save\n");
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn save_grid(&self, b: &Board, reply: &mut Reply) {
        if self.cell(0).is_nan() {
            reply.print("error:No grid to save\n");
            return;
        }
        let mut bytes = vec![self.grid_size];
        bytes.extend_from_slice(&self.grid_radius.to_le_bytes());
        for v in &self.grid {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        match b.sd.resolve_mut(GRIDFILE).map(|path| std::fs::write(path, bytes)) {
            Some(Ok(())) => reply.print(format!("grid saved to {GRIDFILE}\n")),
            _ => reply.print(format!("error:Failed to open grid file {GRIDFILE}\n")),
        }
    }

    fn load_grid(&mut self, b: &Board, reply: &mut Reply) -> bool {
        let Some(data) = b.sd.resolve(GRIDFILE).and_then(|path| std::fs::read(path).ok()) else {
            reply.print(format!("error:Failed to open grid {GRIDFILE}\n"));
            return false;
        };
        let Some(&size) = data.first() else {
            reply.print("error:Failed to read grid size\n");
            return false;
        };
        if size != self.grid_size {
            reply.print(format!("error:grid size is different read {size} - config {}\n", self.grid_size));
            return false;
        }
        let float = |at: usize| data.get(at..at + 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        let Some(radius) = float(1) else {
            reply.print("error:Failed to read grid radius\n");
            return false;
        };
        #[allow(clippy::float_cmp, reason = "the firmware compares the stored radius exactly")]
        let changed = radius != self.grid_radius;
        if changed {
            reply.print(format!(
                "warning:grid radius is different read {} - config {}, overriding config\n",
                p(radius, 6),
                p(self.grid_radius, 6)
            ));
            self.grid_radius = radius;
        }
        for i in 0..self.grid.len() {
            let Some(v) = float(5 + 4 * i) else {
                reply.print("error:Failed to read grid\n");
                return false;
            };
            self.grid[i] = v;
        }
        reply.print(format!("grid loaded, radius: {}, size: {}\n", p(self.grid_radius, 6), self.grid_size));
        true
    }

    fn print_bed_level(&self, reply: &mut Reply) {
        let n = usize::from(self.grid_size);
        let mut out = String::new();
        for y in 0..n {
            for x in 0..n {
                let _ = write!(out, "{} ", xfw(f64::from(self.grid[x + n * y]), 7, 4));
            }
            out.push('\n');
        }
        reply.print(out);
    }

    /// `findBed`: home, initial height, centre, find the bed and stay `probe_height` above it; the height above
    /// the bed.
    async fn find_bed(&self, ctx: &Ctx) -> Option<f32> {
        if self.do_home {
            probe::home(ctx).await;
        }
        let (fast, slow) = with_zp(ctx, |zp, _| (zp.fast_feedrate, zp.slow_feedrate))?;
        let deltaz = self.initial_height;
        probe::move_z(ctx, deltaz, fast, false).await;
        probe::move_xy(ctx, 0.0, 0.0, fast, false).await;
        let (ok, mm) = probe::run_probe_return(ctx, slow, None, false).await;
        if !ok {
            return None;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height)?;
        probe::move_z(ctx, height - mm, fast, true).await;
        Some(mm + deltaz - height)
    }

    /// `probe_grid` (G29): heights of a `points` x `points` grid within `radius`.
    async fn probe_grid(&self, ctx: &Ctx, points: i32, radius: f32, reply: &mut Reply) -> bool {
        if points < 5 {
            reply.print("Need at least a 5x5 grid to probe\n");
            return true;
        }
        let (mut maxz, mut minz) = (f32::NAN, f32::NAN);
        if self.find_bed(ctx).await.is_none() {
            return false;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0);
        let pitch = (radius * 2.0) / (points - 1) as f32;
        for row in 0..points {
            let mut scanline = String::new();
            let y = -radius + pitch * row as f32;
            for col in 0..points {
                let x = -radius + pitch * col as f32;
                let distance_from_center = (x * x + y * y).sqrt();
                let mut z = 0.0_f32;
                if distance_from_center <= radius {
                    let (ok, mm) = probe::do_probe_at(ctx, x, y).await;
                    if !ok {
                        return false;
                    }
                    z = height - mm;
                    if maxz.is_nan() || z > maxz {
                        maxz = z;
                    }
                    if minz.is_nan() || z < minz {
                        minz = z;
                    }
                }
                // snprintf into a 16 byte buffer.
                let _ = write!(scanline, "{:8.4} ", f64::from(z));
            }
            reply.print(format!("{scanline}\n"));
        }
        reply.print(format!("max: {}, min: {}, delta: {}\n", p(maxz, 4), p(minz, 4), p(maxz - minz, 4)));
        true
    }

    /// `probe_spiral` (G29.1): `points` points on a spiral within `radius`.
    async fn probe_spiral(&self, ctx: &Ctx, points: i32, radius: f32, reply: &mut Reply) -> bool {
        // sqrtf(n * M_PI): the double product converted to float.
        let a = radius / (2.0 * ((f64::from(points) * std::f64::consts::PI) as f32).sqrt());
        let step_length = radius * radius / (2.0 * a * points as f32);
        if self.find_bed(ctx).await.is_none() {
            return false;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0);
        let theta = |length: f32| (2.0 * length / a).sqrt();
        let (mut maxz, mut minz) = (f32::NAN, f32::NAN);
        for i in 0..points {
            let angle = theta(i as f32 * step_length);
            let dist = angle * a;
            let x = dist * angle.cos();
            let y = dist * angle.sin();
            let (ok, mm) = probe::do_probe_at(ctx, x, y).await;
            if !ok {
                return false;
            }
            let z = height - mm;
            reply.print(format!("PROBE: X{}, Y{}, Z{}\n", p(x, 4), p(y, 4), p(z, 4)));
            if maxz.is_nan() || z > maxz {
                maxz = z;
            }
            if minz.is_nan() || z < minz {
                minz = z;
            }
        }
        reply.print(format!("max: {}, min: {}, delta: {}\n", p(maxz, 4), p(minz, 4), p(maxz - minz, 4)));
        true
    }

    /// `doProbe` (G31).
    async fn do_probe(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        reply.print("Delta Grid Probe...\n");
        ctx.with(|b| self.set_adjust(b, false));
        self.reset_bed_level();
        if let Some(j) = gc.arg('J') {
            self.grid_radius = j;
        }
        let radius = self.grid_radius;
        let Some(initial_z) = self.find_bed(ctx).await else {
            reply.print("Finding bed failed, check the max_travel and initial height settings\n");
            return false;
        };
        let size = i32::from(self.grid_size);
        reply.print(format!(
            "Probe start ht is {} mm, probe radius is {} mm, grid size is {size}x{size}\n",
            p(initial_z, 6),
            p(radius, 6)
        ));
        let [ox, oy, _] = self.probe_offsets;
        let (ok, mm) = probe::do_probe_at(ctx, -ox, -oy).await;
        if !ok {
            return false;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0);
        let z_reference = height - mm;
        reply.print(format!("probe at 0,0 is {} mm\n", p(z_reference, 6)));
        // AUTO_BED_LEVELING_GRID_X/Y.
        let step = (self.grid_radius - -self.grid_radius) / (size - 1) as f32;
        for y_count in 0..size {
            let y_probe = -self.grid_radius + step * y_count as f32;
            let (start, stop, inc) = if y_count % 2 == 1 { (0, size, 1) } else { (size - 1, -1, -1) };
            let mut x_count = start;
            while x_count != stop {
                let x_probe = -self.grid_radius + step * x_count as f32;
                let distance_from_center = (x_probe * x_probe + y_probe * y_probe).sqrt();
                if distance_from_center <= radius {
                    let (ok, mm) = probe::do_probe_at(ctx, x_probe - ox, y_probe - oy).await;
                    if !ok {
                        return false;
                    }
                    let measured_z = height - mm - z_reference;
                    reply.print(format!(
                        "DEBUG: X{}, Y{}, Z{}\n",
                        p(x_probe, 4),
                        p(y_probe, 4),
                        p(measured_z, 4)
                    ));
                    self.set_cell(x_count + size * y_count, measured_z);
                }
                x_count += inc;
            }
        }
        self.extrapolate_unprobed_bed_level();
        self.print_bed_level(reply);
        ctx.with(|b| self.set_adjust(b, true));
        true
    }

    fn extrapolate_one_point(&mut self, x: i32, y: i32, xdir: i32, ydir: i32) {
        let size = i32::from(self.grid_size);
        if !self.cell(x + size * y).is_nan() {
            return;
        }
        let at = |xx: i32, yy: i32| self.cell(xx + yy * size);
        let ea = 2.0 * at(x + xdir, y) - at(x + xdir * 2, y);
        let eb = 2.0 * at(x, y + ydir) - at(x, y + ydir * 2);
        let ec = 2.0 * at(x + xdir, y + ydir) - at(x + xdir * 2, y + ydir * 2);
        let mut median = ec;
        if ea < eb {
            if eb < ec {
                median = eb;
            }
            if ec < ea {
                median = ea;
            }
        } else {
            if ec < eb {
                median = eb;
            }
            if ea < ec {
                median = ea;
            }
        }
        self.set_cell(x + size * y, median);
    }

    fn extrapolate_unprobed_bed_level(&mut self) {
        let half = (i32::from(self.grid_size) - 1) / 2;
        for y in 0..=half {
            for x in 0..=half {
                if x + y < 3 {
                    continue;
                }
                let dx = i32::from(x > 1);
                let dy = i32::from(y > 1);
                self.extrapolate_one_point(half - x, half - y, dx, dy);
                self.extrapolate_one_point(half + x, half - y, -dx, dy);
                self.extrapolate_one_point(half - x, half + y, dx, -dy);
                self.extrapolate_one_point(half + x, half + y, -dx, -dy);
            }
        }
    }
}
