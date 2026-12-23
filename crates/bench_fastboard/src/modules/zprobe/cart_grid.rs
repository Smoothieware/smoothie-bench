//! `CartGridStrategy` (`leveling = cartesian grid`): G29 scans the bed, G31/G32 probe the grid and install the
//! bilinear grid transform; M370/M561 clear it, M374 saves `/sd/cartesian.grid` (M374.1 deletes it), M375 loads
//! it (M375.1 prints the grid), M565 and M500.
use super::{c_int, c_u8, probe, save_and_reset_compensation, with_zp};
use crate::cfg::{self, Cfg};
use crate::cfmt::{xf, xfw};
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;
use crate::motion::{CartGrid, Compensation};
use std::fmt::Write as _;

/// `GRIDFILE`.
const GRIDFILE: &str = "/sd/cartesian.grid";

/// Cartesian grid strategy state.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware's strategy flags")]
pub(super) struct CartGridStrategy {
    /// `configure` succeeded and its M-codes are registered.
    pub registered: bool,
    /// The grid buffer (`configured_grid_x_size * configured_grid_y_size`; empty when configure failed).
    grid: Vec<f32>,
    configured_x: u8,
    configured_y: u8,
    current_x: u8,
    current_y: u8,
    tolerance: f32,
    save: bool,
    do_home: bool,
    only_by_two_corners: bool,
    human_readable: bool,
    height_limit: f32,
    dampening_start: f32,
    damping_interval: f32,
    x_start: f32,
    y_start: f32,
    x_size: f32,
    y_size: f32,
    initial_height: f32,
    probe_offsets: [f32; 3],
    before_probe: String,
    after_probe: String,
}

/// `%1.3f`-style text of a float through the console printf.
fn p(v: f32, precision: usize) -> String {
    xf(f64::from(v), precision)
}

impl CartGridStrategy {
    /// `CartGridStrategy::configure` (the object exists even when it fails).
    pub(super) fn configure(cfg: &Cfg, log: &mut Vec<String>) -> Self {
        let mut s = Self {
            registered: false,
            grid: Vec::new(),
            configured_x: 0,
            configured_y: 0,
            current_x: 0,
            current_y: 0,
            tolerance: 0.0,
            save: false,
            do_home: false,
            only_by_two_corners: false,
            human_readable: false,
            height_limit: 0.0,
            dampening_start: 0.0,
            damping_interval: 0.0,
            x_start: 0.0,
            y_start: 0.0,
            x_size: 0.0,
            y_size: 0.0,
            initial_height: 0.0,
            probe_offsets: [0.0; 3],
            before_probe: String::new(),
            after_probe: String::new(),
        };
        let section = "cartesian grid leveling strategy";
        if !cfg.has_section(section) {
            log.push("configure-cart-grid: no cart grid leveling strategy section found\n".to_owned());
            return s;
        }
        let keys = cfg.section(section);
        s.configured_x = c_u8(cfg::float(&keys, "grid_x_size", 7.0));
        s.configured_y = c_u8(cfg::float(&keys, "grid_y_size", 7.0));
        s.current_x = s.configured_x;
        s.current_y = s.configured_y;
        s.tolerance = cfg::float(&keys, "tolerance", 0.03);
        s.save = cfg::boolean(&keys, "save", false);
        s.do_home = cfg::boolean(&keys, "do_home", true);
        s.only_by_two_corners = cfg::boolean(&keys, "only_by_two_corners", false);
        s.human_readable = cfg::boolean(&keys, "human_readable", false);
        s.height_limit = cfg::float(&keys, "height_limit", 0.0);
        s.dampening_start = cfg::float(&keys, "dampening_start", 0.0);
        s.damping_interval = if s.dampening_start > 0.001 && s.height_limit > s.dampening_start {
            s.height_limit - s.dampening_start
        } else {
            0.0
        };
        s.x_size = cfg::float(&keys, "x_size", 0.0);
        s.y_size = cfg::float(&keys, "y_size", 0.0);
        if s.x_size == 0.0 || s.y_size == 0.0 {
            log.push("configure-cart-grid: Invalid config, x_size and y_size must be defined\n".to_owned());
            return s;
        }
        s.initial_height = cfg::float(&keys, "initial_height", 10.0);
        let v: Vec<f32> = cfg::string(&keys, "probe_offsets", "0,0,0").split(',').map(cfg::strtof).collect();
        if v.len() >= 3 {
            s.probe_offsets = [v[0], v[1], v[2]];
        }
        s.before_probe = cfg::string(&keys, "before_probe_gcode", "");
        s.after_probe = cfg::string(&keys, "after_probe_gcode", "");
        s.grid = vec![f32::NAN; usize::from(s.configured_x) * usize::from(s.configured_y)];
        s.registered = true;
        s
    }

    /// The transform `doCompensation` applies with the current data.
    pub(super) fn snapshot(&self) -> Compensation {
        Compensation::CartGrid(CartGrid {
            grid: self.grid.clone(),
            nx: self.current_x,
            ny: self.current_y,
            x_start: self.x_start,
            y_start: self.y_start,
            x_size: self.x_size,
            y_size: self.y_size,
            height_limit: self.height_limit,
            dampening_start: self.dampening_start,
            damping_interval: self.damping_interval,
        })
    }

    fn cell(&self, index: i32) -> f32 {
        usize::try_from(index).ok().and_then(|i| self.grid.get(i)).copied().unwrap_or(f32::NAN)
    }

    fn set_cell(&mut self, index: i32, value: f32) {
        if let Some(c) = usize::try_from(index).ok().and_then(|i| self.grid.get_mut(i)) {
            *c = value;
        }
    }

    /// `reset_bed_level` (current sizes).
    fn reset_bed_level(&mut self) {
        let w = i32::from(self.current_x);
        for y in 0..i32::from(self.current_y) {
            for x in 0..w {
                self.set_cell(x + w * y, f32::NAN);
            }
        }
    }

    /// `setAdjustFunction(on)`.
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
                if !self.before_probe.is_empty() {
                    probe::dispatch_null(ctx, &self.before_probe).await;
                }
                if !self.scan_bed(ctx, gc, reply).await {
                    reply.print("scan failed to complete\n");
                }
                if !self.after_probe.is_empty() {
                    probe::dispatch_null(ctx, &self.after_probe).await;
                }
                true
            }
            31 | 32 => {
                ctx.wait_idle().await;
                let r1 = gc.arg('R').is_some_and(|r| c_int(r) == 1);
                if self.do_home && !self.only_by_two_corners && !r1 {
                    probe::home(ctx).await;
                }
                if !self.before_probe.is_empty() {
                    probe::dispatch_null(ctx, &self.before_probe).await;
                    ctx.wait_idle().await;
                }
                ctx.with(|b| b.motion.set_segmentation_disabled(true));
                if self.do_probe(ctx, gc, reply).await {
                    reply.print("Probe completed.");
                    reply.print(if self.only_by_two_corners {
                        "\n"
                    } else {
                        " Enter M374 to save this grid\n"
                    });
                } else {
                    reply.print(
                        "Probe failed to complete, check the initial probe height and/or initial_height settings\n",
                    );
                }
                ctx.with(|b| b.motion.set_segmentation_disabled(false));
                if !self.after_probe.is_empty() {
                    probe::dispatch_null(ctx, &self.after_probe).await;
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
                    if self.grid.first().is_some_and(|g| !g.is_nan()) {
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

    /// `save_grid`.
    fn save_grid(&self, b: &Board, reply: &mut Reply) {
        if self.only_by_two_corners {
            reply.print("error:Unable to save grid in only_by_two_corners mode\n");
            return;
        }
        if self.cell(0).is_nan() {
            reply.print("error:No grid to save\n");
            return;
        }
        if self.current_x != self.configured_x || self.current_y != self.configured_y {
            reply.print("error:Unable to save grid with size different from configured\n");
            return;
        }
        let mut bytes = vec![self.configured_x];
        if self.configured_y != self.configured_x {
            bytes.push(self.configured_y);
        }
        bytes.extend_from_slice(&self.x_size.to_le_bytes());
        bytes.extend_from_slice(&self.y_size.to_le_bytes());
        for v in &self.grid {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        match b.sd.resolve_mut(GRIDFILE).map(|path| std::fs::write(path, bytes)) {
            Some(Ok(())) => reply.print(format!("grid saved to {GRIDFILE}\n")),
            _ => reply.print(format!("error:Failed to open grid file {GRIDFILE}\n")),
        }
    }

    /// `load_grid`.
    fn load_grid(&mut self, b: &Board, reply: &mut Reply) -> bool {
        if self.only_by_two_corners {
            reply.print("error:Unable to load grid in only_by_two_corners mode\n");
            return false;
        }
        let Some(data) = b.sd.resolve(GRIDFILE).and_then(|path| std::fs::read(path).ok()) else {
            reply.print(format!("error:Failed to open grid {GRIDFILE}\n"));
            return false;
        };
        let mut at = 0;
        let mut take = |n: usize| {
            let chunk = data.get(at..at + n);
            if chunk.is_some() {
                at += n;
            }
            chunk
        };
        let float = |c: &[u8]| f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        let Some(&[load_x]) = take(1) else {
            reply.print("error:Failed to read grid size\n");
            return false;
        };
        if load_x != self.configured_x {
            reply.print(format!(
                "error:grid size x is different read {load_x} - config {}\n",
                self.configured_x
            ));
            return false;
        }
        let mut load_y = load_x;
        if self.configured_x != self.configured_y {
            let Some(&[y]) = take(1) else {
                reply.print("error:Failed to read grid size\n");
                return false;
            };
            load_y = y;
            if load_y != self.configured_y {
                // The firmware prints the configured X size here.
                reply.print(format!(
                    "error:grid size y is different read {load_y} - config {}\n",
                    self.configured_x
                ));
                return false;
            }
        }
        let Some(x) = take(4).map(float) else {
            reply.print("error:Failed to read grid x size\n");
            return false;
        };
        let Some(y) = take(4).map(float) else {
            reply.print("error:Failed to read grid y size\n");
            return false;
        };
        #[allow(clippy::float_cmp, reason = "the firmware compares the stored sizes exactly")]
        let changed = x != self.x_size || y != self.y_size;
        if changed {
            reply.print(format!(
                "error:bed dimensions changed read ({}, {}) - config ({},{})\n",
                p(x, 6),
                p(y, 6),
                p(self.x_size, 6),
                p(self.y_size, 6)
            ));
            return false;
        }
        for i in 0..self.grid.len() {
            let Some(v) = take(4).map(float) else {
                reply.print("error:Failed to read grid\n");
                return false;
            };
            self.grid[i] = v;
        }
        reply.print(format!(
            "grid loaded, grid: ({}, {}), size: {load_x} x {load_y}\n",
            p(self.x_size, 6),
            p(self.y_size, 6)
        ));
        true
    }

    /// `print_bed_level`.
    fn print_bed_level(&self, reply: &mut Reply) {
        let (cx, cy) = (i32::from(self.current_x), i32::from(self.current_y));
        let mut out = String::new();
        if self.human_readable {
            let (xs, xe, xi) = if self.x_size > 0.0 { (0, cx, 1) } else { (cx - 1, -1, -1) };
            let (ys, ye, yi) = if self.y_size < 0.0 { (0, cy, 1) } else { (cy - 1, -1, -1) };
            let mut y = ys;
            while y != ye {
                let label = y as f32 * (self.y_size / (cy - 1) as f32);
                let _ = write!(out, "{}|", xfw(f64::from(label), 10, 4));
                let mut x = xs;
                while x != xe {
                    let _ = write!(out, "{} ", xfw(f64::from(self.cell(x + cx * y)), 10, 4));
                    x += xi;
                }
                out.push('\n');
                y += yi;
            }
            out.push_str("           ");
            let mut x = xs;
            while x != xe {
                out.push_str("-----+-----");
                x += xi;
            }
            out.push('\n');
            out.push_str("           ");
            let mut x = xs;
            while x != xe {
                let _ = write!(out, "{} ", p(x as f32 * (self.x_size / (cx - 1) as f32), 4));
                x += xi;
            }
            out.push('\n');
        } else {
            for y in 0..cy {
                for x in 0..cx {
                    let _ = write!(out, "{} ", p(self.cell(x + cx * y), 4));
                }
                out.push('\n');
            }
        }
        reply.print(out);
    }

    /// `findBed`: initial height, move to the start, find the bed and stay `probe_height` above it.
    async fn find_bed(&self, ctx: &Ctx, x: f32, y: f32) -> bool {
        let Some((fast, slow)) = with_zp(ctx, |zp, _| (zp.fast_feedrate, zp.slow_feedrate)) else {
            return false;
        };
        probe::move_z(ctx, self.initial_height, fast, false).await;
        probe::move_xy(ctx, x - self.probe_offsets[0], y - self.probe_offsets[1], fast, false).await;
        let (ok, mm) = probe::run_probe_return(ctx, slow, None, false).await;
        if !ok {
            return false;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0);
        probe::move_z(ctx, height - mm, fast, true).await;
        true
    }

    /// `scan_bed` (G29).
    async fn scan_bed(&self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        let cols = gc.arg('I').map_or(i32::from(self.configured_x), c_int);
        let rows = gc.arg('J').map_or(i32::from(self.configured_y), c_int);
        if cols < 5 || rows < 5 {
            reply.print("Need at least a 5x5 grid to scan\n");
            return false;
        }
        let (Some(x_size), Some(y_size)) = (gc.arg('X'), gc.arg('Y')) else {
            reply.print("X and Y parameters needed to specify x size and y size\n");
            return false;
        };
        let [ox, oy, _] = self.probe_offsets;
        let mp = ctx.with(|b| b.machine_xyz());
        let x_start = mp[0] + ox;
        let y_start = mp[1] + oy;
        if !self.find_bed(ctx, x_start, y_start).await {
            return false;
        }
        let (ok, mm) = probe::do_probe_at(ctx, x_start - ox, y_start - oy).await;
        if !ok {
            return false;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0);
        let z_reference = height - mm;
        reply.print(format!(
            "first probe at X{}, Y{} is {} mm\n",
            p(x_start, 3),
            p(y_start, 3),
            p(z_reference, 3)
        ));
        let mut max_delta = z_reference.abs();
        let x_step = x_size / cols as f32;
        let y_step = y_size / rows as f32;
        for row in 0..rows {
            let mut scanline = String::new();
            let y = y_start + y_step * row as f32;
            for col in 0..cols {
                let x = x_start + x_step * col as f32;
                let (ok, mm) = probe::do_probe_at(ctx, x - ox, y - oy).await;
                if !ok {
                    return false;
                }
                let z = height - mm - z_reference;
                // snprintf into a 16 byte buffer.
                let _ = write!(scanline, "{:.3} ", f64::from(z));
                if z.abs() > max_delta {
                    max_delta = z.abs();
                }
            }
            reply.print(format!("{scanline}\n"));
        }
        reply.print(format!("Maximum delta: {}\n", p(max_delta, 3)));
        true
    }

    /// `doProbe` (G31/G32).
    async fn do_probe(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        let mut use_wcs = false;
        reply.print("Rectangular Grid Probe...\n");
        if let Some(r) = gc.arg('R') {
            if c_int(r) == 1 {
                self.only_by_two_corners = true;
                use_wcs = true;
                reply
                    .print("NOTE: only by two corners mode using current position for start, offset by XY\n");
            } else {
                self.only_by_two_corners = false;
            }
        }
        let [ox, oy, _] = self.probe_offsets;
        if self.only_by_two_corners {
            let (Some(x), Some(y), Some(a), Some(bb)) = (gc.arg('X'), gc.arg('Y'), gc.arg('A'), gc.arg('B'))
            else {
                reply.print("In only_by_two_corners mode all XYAB parameters needed\n");
                return false;
            };
            if use_wcs {
                let mp = ctx.with(|b| b.machine_xyz());
                self.x_start = mp[0] + x + ox;
                self.y_start = mp[1] + y + oy;
            } else {
                self.x_start = x;
                self.y_start = y;
            }
            self.x_size = a;
            self.y_size = bb;
        } else {
            if let Some(x) = gc.arg('X') {
                self.x_size = x;
            }
            if let Some(y) = gc.arg('Y') {
                self.y_size = y;
            }
            self.x_start = 0.0;
            self.y_start = 0.0;
        }
        if self.x_size == 0.0 || self.y_size == 0.0 {
            reply.print("ERROR: Probe Size cannot be 0\n");
            return false;
        }
        ctx.with(|b| self.set_adjust(b, false));
        self.reset_bed_level();
        if let Some(i) = gc.arg('I') {
            self.current_x = c_u8(i);
        }
        if let Some(j) = gc.arg('J') {
            self.current_y = c_u8(j);
        }
        let (cx, cy) = (i32::from(self.current_x), i32::from(self.current_y));
        let (kx, ky) = (i32::from(self.configured_x), i32::from(self.configured_y));
        if cx * cy > kx * ky {
            // The firmware prints current x * current x as the product.
            reply.print(format!(
                "Grid size ({cx} x {cy} = {}) bigger than configured ({kx} x {ky} = {}). Change configuration.\n",
                cx * cx,
                kx * ky
            ));
            return false;
        }
        if !self.find_bed(ctx, self.x_start, self.y_start).await {
            reply.print("Finding bed failed, check the initial height setting\n");
            return false;
        }
        let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(0.0);
        reply.print(format!(
            "Probe start ht: {} mm, start MCS x,y: {},{}, rectangular bed width,height in mm: {},{}, grid size: {cx}x{cy}\n",
            p(height, 3),
            p(self.x_start, 3),
            p(self.y_start, 3),
            p(self.x_size, 3),
            p(self.y_size, 3)
        ));
        let (ok, mm) = probe::do_probe_at(ctx, self.x_start - ox, self.y_start - oy).await;
        if !ok {
            return false;
        }
        let z_reference = height - mm;
        reply.print(format!("probe at 0,0 is {} mm\n", p(z_reference, 3)));
        let mut max_delta = z_reference.abs();
        for y_count in 0..cy {
            let y_probe = self.y_start + (self.y_size / (cy - 1) as f32) * y_count as f32;
            let (start, stop, inc) = if y_count % 2 == 1 { (cx - 1, -1, -1) } else { (0, cx, 1) };
            let mut x_count = start;
            while x_count != stop {
                let x_probe = self.x_start + (self.x_size / (cx - 1) as f32) * x_count as f32;
                let (ok, mm) = probe::do_probe_at(ctx, x_probe - ox, y_probe - oy).await;
                if !ok {
                    return false;
                }
                let measured_z = height - mm - z_reference;
                reply.print(format!(
                    "DEBUG: X{}, Y{}, Z{}\n",
                    p(x_probe, 3),
                    p(y_probe, 3),
                    p(measured_z, 3)
                ));
                self.set_cell(x_count + cx * y_count, measured_z);
                if measured_z.abs() > max_delta {
                    max_delta = measured_z.abs();
                }
                x_count += inc;
            }
        }
        self.print_bed_level(reply);
        reply.print(format!("Maximum delta: {}\n", p(max_delta, 3)));
        ctx.with(|b| self.set_adjust(b, true));
        true
    }
}
