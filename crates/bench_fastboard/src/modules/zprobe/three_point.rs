//! `ThreePointStrategy` (`leveling = three point`) and `Plane3D`: G29 tests the three points, G31 reports the
//! plane, G32 probes the points and installs the plane transform; M557, M561, M565 and M500.
use super::{c_int, minmax3, probe, save_and_reset_compensation, triggered, with_zp};
use crate::cfg::{self, Cfg};
use crate::cfmt::xf;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;
use crate::motion::Compensation;

/// `Plane3D`: unit normal and constant (`ax + by + cz + d = 0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Plane {
    normal: [f32; 3],
    d: f32,
}

impl Plane {
    /// `Plane3D(v1, v2, v3)`.
    pub(super) fn from_points(v1: [f32; 3], v2: [f32; 3], v3: [f32; 3]) -> Self {
        let ab = [v1[0] - v2[0], v1[1] - v2[1], v1[2] - v2[2]];
        let ac = [v1[0] - v3[0], v1[1] - v3[1], v1[2] - v3[2]];
        let cp =
            [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
        // `powf(x, 2)` is exact squaring.
        let denom = (cp[0] * cp[0] + cp[1] * cp[1] + cp[2] * cp[2]).sqrt();
        let normal = [cp[0] / denom, cp[1] / denom, cp[2] / denom];
        let d = -(normal[0] * v1[0] + normal[1] * v1[1] + normal[2] * v1[2]);
        Self { normal, d }
    }

    /// `Plane3D(a, b, c, d)`: the saved plane from its float bit patterns.
    pub(super) fn decode(a: u32, b: u32, c: u32, d: u32) -> Self {
        Self { normal: [f32::from_bits(a), f32::from_bits(b), f32::from_bits(c)], d: f32::from_bits(d) }
    }

    /// `Plane3D::encode`.
    pub(super) fn encode(&self) -> [u32; 4] {
        [self.normal[0].to_bits(), self.normal[1].to_bits(), self.normal[2].to_bits(), self.d.to_bits()]
    }

    fn compensation(&self) -> Compensation {
        Compensation::Plane { normal: self.normal, d: self.d }
    }

    /// `"%f, %f, %f"` of the normal.
    fn normal_text(&self) -> String {
        let n = self.normal.map(|v| xf(f64::from(v), 6));
        format!("{}, {}, {}", n[0], n[1], n[2])
    }
}

/// `parseXY` / `parseXYZ`: `strtof` values separated by one character each (missing values stay 0).
pub(super) fn parse_floats<const N: usize>(text: &str) -> [f32; N] {
    let mut out = [0.0; N];
    let mut rest = text;
    for (i, o) in out.iter_mut().enumerate() {
        let (v, used) = strtof_end(rest);
        *o = v;
        // `p + 1 < str + strlen(str)`: one separator, then at least one more character.
        let after = &rest[used..];
        if i + 1 == N || after.len() < 2 {
            break;
        }
        rest = &after[after.chars().next().map_or(0, char::len_utf8)..];
    }
    out
}

/// C `strtof` returning the value and the number of bytes it consumed (0 when no number).
fn strtof_end(text: &str) -> (f32, usize) {
    let lead = text.len() - text.trim_start().len();
    let t = &text[lead..];
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut mantissa_digits = i - digits_start;
    if i < b.len() && b[i] == b'.' {
        let dot = i;
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        mantissa_digits += i - dot - 1;
    }
    if mantissa_digits == 0 {
        return (0.0, 0);
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    (cfg::strtof(&t[..i]), lead + i)
}

/// Three-point strategy state.
#[derive(Debug, Clone)]
pub(super) struct ThreePoint {
    /// `configure` succeeded and its M-codes are registered.
    pub registered: bool,
    probe_points: [[f32; 2]; 3],
    probe_offsets: [f32; 3],
    home: bool,
    tolerance: f32,
    save: bool,
    plane: Option<Plane>,
}

impl ThreePoint {
    /// `ThreePointStrategy::configure` (the object exists even when it fails).
    pub(super) fn configure(cfg: &Cfg, log: &mut Vec<String>) -> Self {
        let mut s = Self {
            registered: false,
            probe_points: [[0.0; 2]; 3],
            probe_offsets: [0.0; 3],
            home: false,
            tolerance: 0.0,
            save: false,
            plane: None,
        };
        let section = "three point leveling strategy";
        if !cfg.has_section(section) {
            log.push("configure-zprobe: no three point leveling strategy section found\n".to_owned());
            return s;
        }
        let keys = cfg.section(section);
        for (i, key) in ["point1", "point2", "point3"].into_iter().enumerate() {
            let p = cfg::string(&keys, key, "");
            if !p.is_empty() {
                s.probe_points[i] = parse_floats::<2>(&p);
            }
        }
        s.probe_offsets = parse_floats::<3>(&cfg::string(&keys, "probe_offsets", "0,0,0"));
        s.home = cfg::boolean(&keys, "home_first", true);
        s.tolerance = cfg::float(&keys, "tolerance", 0.03);
        s.save = cfg::boolean(&keys, "save_plane", false);
        s.registered = true;
        s
    }

    /// The plane transform, when a plane is set.
    pub(super) fn snapshot(&self) -> Option<Compensation> {
        self.plane.map(|p| p.compensation())
    }

    /// `setAdjustFunction(on)`.
    fn set_adjust(&self, b: &mut Board, on: bool) {
        if on {
            if let Some(c) = self.snapshot() {
                b.motion.set_compensation(c);
            }
        } else {
            save_and_reset_compensation(b);
        }
    }

    /// `handle_gcode`.
    pub(super) async fn handle_gcode(&mut self, ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> bool {
        match gc.code {
            29 => {
                if !self.test_probe_points(ctx, reply).await {
                    reply.print("Probe failed to complete, probe not triggered or other error\n");
                }
                true
            }
            31 => {
                reply.print(match &self.plane {
                    None => "Bed leveling plane is not set\n".to_owned(),
                    Some(p) => format!("Bed leveling plane normal= {}\n", p.normal_text()),
                });
                let state = if triggered(ctx) { "Triggered" } else { "Not triggered" };
                reply.print(format!("Probe is {state}\n"));
                true
            }
            32 => {
                ctx.wait_idle().await;
                self.plane = None;
                ctx.with(|b| self.set_adjust(b, false));
                if self.do_probing(ctx, reply).await {
                    reply.print("Probe completed, bed plane defined\n");
                } else {
                    reply.print("Probe failed to complete, probe not triggered or other error\n");
                }
                true
            }
            _ => false,
        }
    }

    /// `handle_mcode`.
    pub(super) fn handle_mcode(&mut self, b: &mut Board, gc: &Gcode, reply: &mut Reply) -> bool {
        match gc.code {
            557 => {
                let (Some(point), Some(x), Some(y)) = (gc.arg('P'), gc.arg('X'), gc.arg('Y')) else {
                    reply.print("ERROR: Arguments P, X, Y are required\n");
                    return true;
                };
                let idx = c_int(point);
                match usize::try_from(idx).ok().filter(|i| *i <= 2) {
                    Some(i) => self.probe_points[i] = [x, y],
                    None => reply.print("ERROR: only 3 probe points allowed P0-P2\n"),
                }
                true
            }
            561 => {
                if gc.args.is_empty() {
                    self.plane = None;
                    self.set_adjust(b, false);
                    reply.print("saved plane cleared\n");
                } else {
                    // `get_int_arg` into a uint32_t.
                    let word = |c: char| gc.arg(c).map_or(0, |v| c_int(v) as u32);
                    self.plane = Some(Plane::decode(word('A'), word('B'), word('C'), word('D')));
                    self.set_adjust(b, true);
                }
                true
            }
            565 => {
                self.probe_offsets = ['X', 'Y', 'Z'].map(|c| gc.arg(c).unwrap_or(0.0));
                true
            }
            500 => {
                reply.print(";Probe points:\n");
                for (i, p) in self.probe_points.iter().enumerate() {
                    reply.print(format!(
                        "M557 P{i} X{} Y{}\n",
                        xf(f64::from(p[0]), 5),
                        xf(f64::from(p[1]), 5)
                    ));
                }
                let o = self.probe_offsets.map(|v| xf(f64::from(v), 5));
                reply.print(format!(";Probe offsets:\nM565 X{} Y{} Z{}\n", o[0], o[1], o[2]));
                if let (true, Some(p)) = (self.save, &self.plane) {
                    let e = p.encode();
                    reply
                        .print(format!(";Saved bed plane:\nM561 A{} B{} C{} D{} \n", e[0], e[1], e[2], e[3]));
                }
                true
            }
            _ => false,
        }
    }

    /// `doProbing`.
    async fn do_probing(&mut self, ctx: &Ctx, reply: &mut Reply) -> bool {
        if self.home {
            probe::home_xy(ctx).await;
        }
        let [ox, oy, oz] = self.probe_offsets;
        let Some((fast, slow, height)) =
            with_zp(ctx, |zp, _| (zp.fast_feedrate, zp.slow_feedrate, zp.probe_height))
        else {
            return false;
        };
        let p0 = self.probe_points[0];
        probe::move_xy(ctx, p0[0] - ox, p0[1] - oy, fast, false).await;
        if !probe::run_probe(ctx, slow, None, false).await.0 {
            return false;
        }
        ctx.with(|b| b.motion.reset_axis_position(&[(2, f64::from(oz))]));
        probe::move_z(ctx, height, slow, false).await;
        let mut v = [[0.0_f32; 3]; 3];
        for (i, [x, y]) in self.probe_points.into_iter().enumerate() {
            let (ok, mm) = probe::do_probe_at(ctx, x - ox, y - oy).await;
            if !ok {
                return false;
            }
            let height = with_zp(ctx, |zp, _| zp.probe_height).unwrap_or(height);
            let z = height - mm;
            reply.print(format!("DEBUG: P{i}:{}\n", xf(f64::from(z), 4)));
            v[i] = [x, y, z];
        }
        if v[0][2].abs() > self.tolerance {
            reply.print(format!(
                "WARNING: probe is not within tolerance: {} > {}\n",
                xf(f64::from(v[0][2].abs()), 6),
                xf(f64::from(self.tolerance), 6)
            ));
        }
        let (lo, hi) = minmax3([v[0][2], v[1][2], v[2][2]]);
        if hi - lo <= self.tolerance {
            self.plane = None;
            reply.print("DEBUG: flat plane\n");
            ctx.with(|b| self.set_adjust(b, false));
        } else {
            let plane = Plane::from_points(v[0], v[1], v[2]);
            reply.print(format!("DEBUG: plane normal= {}\n", plane.normal_text()));
            self.plane = Some(plane);
            ctx.with(|b| self.set_adjust(b, true));
        }
        true
    }

    /// `test_probe_points`.
    async fn test_probe_points(&self, ctx: &Ctx, reply: &mut Reply) -> bool {
        let mut max_delta = 0.0_f32;
        let mut last_z: Option<f32> = None;
        for [x, y] in self.probe_points {
            let (ok, z) = probe::do_probe_at(ctx, x - self.probe_offsets[0], y - self.probe_offsets[1]).await;
            if !ok {
                return false;
            }
            reply.print(format!(
                "X:{} Y:{} Z:{}\n",
                xf(f64::from(x), 4),
                xf(f64::from(y), 4),
                xf(f64::from(z), 4)
            ));
            match last_z {
                None => last_z = Some(z),
                Some(l) => max_delta = max_delta.max((z - l).abs()),
            }
        }
        reply.print(format!("max delta: {}\n", xf(f64::from(max_delta), 6)));
        true
    }
}
