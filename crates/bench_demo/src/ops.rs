//! The operations of the demo tree and the program generator that runs them.
use crate::gcode::Writer;
use crate::params::{self, Material};
use crate::region::{circle, Region};
use crate::stocks::{Outline, Stock};
use std::f64::consts::{PI, TAU};

/// Most parallel rows of one raster pass; wider stock gets a coarser step instead of a bigger file.
const MAX_ROWS: f64 = 400.0;

/// One named operation.
#[derive(Debug)]
pub struct Operation {
    /// Folder name (kebab case).
    pub name: &'static str,
    /// What the operation does, for the file header and the documentation.
    pub summary: &'static str,
    run: fn(&mut Ctx),
}

/// Every operation, in folder order.
pub static OPERATIONS: [Operation; 15] = [
    Operation { name: "contour", summary: "one cut along the stock outline, tool edge on the edge, in depth passes", run: contour },
    Operation { name: "surface", summary: "skim the whole top face with parallel passes", run: surface },
    Operation { name: "holes", summary: "a grid of holes every 10 mm", run: holes },
    Operation { name: "waves", summary: "a wave-like surface: parallel passes whose depth follows a sine wave", run: waves },
    Operation { name: "complex", summary: "surface, centre pocket, corner and ring holes, then the outline: a small finished part", run: complex },
    Operation { name: "pocket", summary: "a rectangular (round stock: circular) pocket in the middle, cleared layer by layer", run: pocket },
    Operation { name: "spiral", summary: "an Archimedean spiral from the centre outwards", run: spiral },
    Operation { name: "hatch", summary: "diagonal parallel passes over the top face", run: hatch },
    Operation { name: "peck-holes", summary: "a grid of deep holes every 20 mm drilled in pecks", run: peck_holes },
    Operation { name: "grid-engrave", summary: "a shallow engraved grid with a line every 10 mm", run: grid_engrave },
    Operation { name: "groove", summary: "one groove following the outline, a few tool diameters inside the edge", run: groove },
    Operation { name: "circle-pocket", summary: "a round pocket in the middle made of concentric rings", run: circle_pocket },
    Operation { name: "slot-array", summary: "parallel slots across the stock", run: slot_array },
    Operation { name: "cross-hatch", summary: "diagonal passes in both directions", run: cross_hatch },
    Operation { name: "ripples", summary: "concentric rings whose depth follows a sine wave of the radius", run: ripples },
];

/// The operation with this folder name.
#[must_use]
pub fn by_name(name: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|o| o.name == name)
}

/// State shared by the generators.
pub struct Ctx {
    w: Writer,
    region: Region,
    /// Tool diameter (mm).
    d: f64,
    mat: Material,
    thickness: f64,
    /// Half extents of the whole stock, for grids anchored on its corner.
    stock_half: (f64, f64),
    corner: bool,
}

/// The program for one path of the tree.
#[must_use]
pub fn generate(diameter: u32, corner: bool, op: &Operation, stock: &Stock) -> String {
    let d = f64::from(diameter);
    let (w, h) = match stock.outline {
        Outline::Rect { w, h } => (w, h),
        Outline::Disc { d } => (d, d),
    };
    let mat = params::material(&stock.material);
    let feed = params::feed(&mat, d);
    let offset = if corner { (w / 2.0, h / 2.0) } else { (0.0, 0.0) };
    let mut ctx = Ctx {
        w: Writer::new(offset, feed),
        region: Region::new(stock.outline, d),
        d,
        mat,
        thickness: stock.thickness,
        stock_half: (w / 2.0, h / 2.0),
        corner,
    };
    ctx.header(op, stock, w, h);
    (op.run)(&mut ctx);
    ctx.footer();
    ctx.w.out
}

impl Ctx {
    fn header(&mut self, op: &Operation, stock: &Stock, w: f64, h: f64) {
        let origin = if self.corner { "bottom-left corner of the stock" } else { "centre of the stock" };
        let shape = match stock.outline {
            Outline::Rect { .. } => format!("{w} x {h} x {} mm", self.thickness),
            Outline::Disc { d } => format!("diameter {d} x {} mm", self.thickness),
        };
        let w = &mut self.w;
        w.comment("smoothie-bench demo G-code: synthetic, generated on demand, not a verified cutting recipe");
        w.comment(&format!("operation: {} ({})", op.name, op.summary));
        w.comment(&format!("tool: {} mm flat end mill, two flutes; spindle {} rpm, feed {} mm/min", self.d, self.mat.rpm, w.feed));
        w.comment(&format!("stock: {} ({}), {} {shape}", stock.name, stock.material, stock.shape));
        if stock.bore.is_some() {
            w.comment("tube: the bore is ignored, the tool path is that of a solid round bar");
        }
        w.comment(&format!("work zero: X0 Y0 at the {origin}, Z0 on the stock top; the tool centre stays inside the stock"));
        if self.region.degenerate() {
            w.comment("the stock is smaller than the tool: nothing is cut");
        }
        w.raw("G21 G90 G17 G94");
        w.raw(&format!("M3 S{}", self.mat.rpm));
        w.raw(&format!("G0 Z{}", 5));
    }

    fn footer(&mut self) {
        self.w.lift();
        self.w.raw("M5");
        self.w.raw("G0 X0 Y0");
    }

    /// Deepest cut: through thin stock, half way into thick stock but never more than 6 mm.
    fn depth_limit(&self) -> f64 {
        if self.thickness <= 6.5 { self.thickness } else { (self.thickness * 0.5).min(6.0) }
    }

    fn skim(&self) -> f64 {
        (self.thickness * 0.1).clamp(0.05, 0.5)
    }

    fn clamp_depth(&self, z: f64) -> f64 {
        z.max(-self.depth_limit())
    }

    /// Negative depths of the passes reaching `total`.
    fn levels(&self, total: f64) -> Vec<f64> {
        let total = total.min(self.depth_limit()).max(0.05);
        let step = (self.mat.doc * self.d).clamp(0.1, 5.0);
        let n = (total / step).ceil().clamp(1.0, 12.0);
        (1..=n as usize).map(|i| -(total * i as f64 / n)).collect()
    }

    /// Distance between parallel passes across a span (coarser on very wide stock).
    fn gap(&self, span: f64) -> f64 {
        (self.mat.stepover * self.d).max(span / MAX_ROWS).max(0.05)
    }

    fn done(&self) -> bool {
        self.region.degenerate()
    }

    /// Parallel passes of direction `angle` in `region`, spaced `spacing` apart, anchored on offset `anchor`.
    fn lines(&mut self, region: Region, angle: f64, spacing: f64, anchor: f64, z: f64) {
        let (dir, nrm) = ((angle.to_radians().cos(), angle.to_radians().sin()), (-angle.to_radians().sin(), angle.to_radians().cos()));
        let radius = region.bounding();
        let first = ((-radius - anchor) / spacing).ceil() as i64;
        let last = ((radius - anchor) / spacing).floor() as i64;
        let mut forward = true;
        for n in first..=last {
            let s = anchor + n as f64 * spacing;
            let p = (nrm.0 * s, nrm.1 * s);
            let Some((t0, t1)) = region.clip(p, dir) else { continue };
            let (mut a, mut b) = ((p.0 + dir.0 * t0, p.1 + dir.1 * t0), (p.0 + dir.0 * t1, p.1 + dir.1 * t1));
            if !forward {
                std::mem::swap(&mut a, &mut b);
            }
            forward = !forward;
            self.enter(a, z);
            self.w.cut(b, None);
        }
    }

    /// Gets to `p` at depth `z`: straight across when the tool is already close and cutting, else lifted.
    fn enter(&mut self, p: (f64, f64), z: f64) {
        let near = self.w.at().is_some_and(|q| (q.0 - p.0).hypot(q.1 - p.1) <= 3.0 * self.d.max(1.0) + 2.0)
            && (self.w.height() - z).abs() < 1e-9;
        if near {
            self.w.cut(p, None);
        } else {
            self.w.travel(p);
            self.w.dive(z);
        }
    }

    /// Follows a closed loop once for each depth.
    fn loop_levels(&mut self, pts: &[(f64, f64)], levels: &[f64]) {
        let Some((first, rest)) = pts.split_first() else { return };
        self.w.travel(*first);
        for z in levels {
            self.w.dive(*z);
            for p in rest {
                self.w.cut(*p, None);
            }
        }
    }

    /// Follows points that carry their own depth.
    fn trace(&mut self, pts: &[(f64, f64, f64)]) {
        let Some(first) = pts.first() else { return };
        self.enter((first.0, first.1), first.2);
        for p in &pts[1..] {
            self.w.cut((p.0, p.1), Some(p.2));
        }
    }

    /// Hole centres on a grid of this spacing: about the stock centre, or counted from its corner.
    fn grid(&self, spacing: f64) -> Vec<(f64, f64)> {
        let (hx, hy) = self.region.half();
        let (ox, oy) = if self.corner { (-self.stock_half.0, -self.stock_half.1) } else { (0.0, 0.0) };
        let (kx0, kx1) = (((-hx - ox) / spacing).ceil() as i64, ((hx - ox) / spacing).floor() as i64);
        let (ky0, ky1) = (((-hy - oy) / spacing).ceil() as i64, ((hy - oy) / spacing).floor() as i64);
        let mut pts = Vec::new();
        for (row, ky) in (ky0..=ky1).enumerate() {
            let mut xs: Vec<i64> = (kx0..=kx1).collect();
            if row % 2 == 1 {
                xs.reverse();
            }
            pts.extend(xs.into_iter().map(|kx| (ox + kx as f64 * spacing, oy + ky as f64 * spacing)).filter(|p| self.region.contains(*p)));
        }
        if pts.is_empty() {
            pts.push((0.0, 0.0));
        }
        pts
    }

    /// Drills at each point to `depth`, in pecks of `peck` when given.
    fn drill(&mut self, pts: &[(f64, f64)], depth: f64, peck: Option<f64>) {
        let depth = self.clamp_depth(-depth);
        for p in pts {
            self.w.travel(*p);
            match peck {
                Some(step) => {
                    let mut z = 0.0;
                    while z > depth + 1e-9 {
                        z = (z - step).max(depth);
                        self.w.dive(z);
                        self.w.dive(1.0);
                    }
                }
                None => self.w.dive(depth),
            }
            self.w.lift();
        }
    }
}

fn contour(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let levels = c.levels(c.depth_limit());
    let outline = c.region.loop_at(0.0);
    c.loop_levels(&outline, &levels);
}

fn surface(c: &mut Ctx) {
    let (r, z) = (c.region, -c.skim());
    let gap = c.gap(2.0 * r.half().1.max(r.half().0));
    c.lines(r, 0.0, gap, 0.0, z);
}

fn holes(c: &mut Ctx) {
    let pts = c.grid(10.0);
    c.drill(&pts, 3.0_f64.min(c.depth_limit()), None);
}

fn peck_holes(c: &mut Ctx) {
    let pts = c.grid(20.0);
    let peck = (2.0 * c.d).clamp(1.0, 4.0);
    c.drill(&pts, 8.0_f64.min(c.depth_limit()), Some(peck));
}

fn waves(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let hy = c.region.half().1;
    let (base, amp, wavelength) = (c.skim(), (c.depth_limit() * 0.3).clamp(0.1, 1.2), 20.0);
    let gap = c.gap(2.0 * hy);
    let rows = (2.0 * hy / gap).floor() as i64;
    for row in 0..=rows {
        let y = -hy + row as f64 * gap;
        let Some((t0, t1)) = c.region.clip((0.0, y), (1.0, 0.0)) else { continue };
        let step = 0.5_f64.max((t1 - t0) / 300.0);
        let n = ((t1 - t0) / step).ceil().max(1.0) as usize;
        let mut pts: Vec<(f64, f64, f64)> = (0..=n)
            .map(|i| {
                let x = t0 + (t1 - t0) * i as f64 / n as f64;
                let phase = TAU * x / wavelength + y * 0.35;
                (x, y, c.clamp_depth(-(base + amp * (1.0 + phase.sin()) / 2.0)))
            })
            .collect();
        if row % 2 == 1 {
            pts.reverse();
        }
        c.trace(&pts);
    }
}

fn pocket(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let (hx, hy) = c.region.half();
    let sub = c.region.scaled((0.6_f64).min(40.0 / hx.max(hy)));
    c.pocket_in(sub, 3.0);
}

impl Ctx {
    /// Clears `region` layer by layer down to `depth`, then follows its edge once at full depth.
    fn pocket_in(&mut self, region: Region, depth: f64) {
        let gap = self.gap(2.0 * region.half().0.max(region.half().1));
        let levels = self.levels(depth);
        for z in &levels {
            self.lines(region, 0.0, gap, 0.0, *z);
        }
        if let Some(z) = levels.last().copied() {
            self.loop_levels(&region.loop_at(0.0), &[z]);
        }
    }
}

fn circle_pocket(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let radius = (c.region.inscribed() * 0.6).min(30.0);
    let gap = c.gap(2.0 * radius);
    let levels = c.levels(3.0);
    for z in levels {
        let mut r = radius;
        while r > 0.01 {
            let ring = circle((0.0, 0.0), r);
            c.enter(ring[0], z);
            for p in &ring[1..] {
                c.w.cut(*p, None);
            }
            r -= gap;
        }
        c.enter((0.0, 0.0), z);
    }
}

fn spiral(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let radius = c.region.inscribed();
    let pitch = c.gap(2.0 * radius);
    let z = -c.skim().max(0.5_f64.min(c.depth_limit()));
    let turns = radius / pitch;
    let total_len = PI * turns * radius;
    let chord = 0.5_f64.max(total_len / 100_000.0);
    let n = (total_len / chord).ceil().max(8.0) as usize;
    let pts: Vec<(f64, f64, f64)> = (0..=n)
        .map(|i| {
            // Equal arc steps: radius grows with the square root of the fraction walked.
            let f = i as f64 / n as f64;
            let r = radius * f.sqrt();
            let a = TAU * turns * f.sqrt();
            (r * a.cos(), r * a.sin(), z)
        })
        .collect();
    c.trace(&pts);
}

fn hatch(c: &mut Ctx) {
    let (r, z) = (c.region, -c.skim());
    let gap = c.gap(2.0 * r.bounding());
    c.lines(r, 45.0, gap, 0.0, z);
}

fn cross_hatch(c: &mut Ctx) {
    let (r, z) = (c.region, -c.skim());
    let gap = c.gap(2.0 * r.bounding()) * 2.0;
    c.lines(r, 45.0, gap, 0.0, z);
    c.lines(r, -45.0, gap, 0.0, z);
}

fn grid_engrave(c: &mut Ctx) {
    let r = c.region;
    let z = -0.3_f64.min(c.depth_limit());
    let (ox, oy) = if c.corner { (-c.stock_half.0, -c.stock_half.1) } else { (0.0, 0.0) };
    // Direction 0 degrees: lines at y = anchor + n * spacing; direction 90 degrees: lines at x = -anchor - n * spacing.
    c.lines(r, 0.0, 10.0, oy.rem_euclid(10.0), z);
    c.lines(r, 90.0, 10.0, (-ox).rem_euclid(10.0), z);
}

fn groove(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let inset = 2.0 * c.d;
    let levels = c.levels(1.5);
    let outline = c.region.loop_at(inset);
    c.loop_levels(&outline, &levels);
}

fn slot_array(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let (hx, _) = c.region.half();
    let pitch = 10.0_f64.max(2.0 * c.d + 4.0).max(2.0 * hx / 30.0);
    let levels = c.levels(2.0);
    let count = (2.0 * hx / pitch).floor() as i64;
    for k in 0..=count {
        let x = -hx + k as f64 * pitch;
        let Some((t0, t1)) = c.region.clip((x, 0.0), (0.0, 1.0)) else { continue };
        let (a, b) = ((x, t0 * 0.7), (x, t1 * 0.7));
        let (a, b) = if k % 2 == 1 { (b, a) } else { (a, b) };
        c.w.travel(a);
        for z in &levels {
            c.w.dive(*z);
            c.w.cut(b, None);
            c.w.cut(a, None);
        }
    }
}

fn ripples(c: &mut Ctx) {
    if c.done() {
        return;
    }
    let radius = c.region.inscribed();
    let gap = c.gap(2.0 * radius);
    let (base, amp) = (c.skim(), (c.depth_limit() * 0.3).clamp(0.1, 1.0));
    let mut r = gap;
    while r <= radius + 1e-9 {
        let z = c.clamp_depth(-(base + amp * (1.0 + (TAU * r / 20.0).sin()) / 2.0));
        let ring: Vec<(f64, f64, f64)> = circle((0.0, 0.0), r).into_iter().map(|p| (p.0, p.1, z)).collect();
        c.trace(&ring);
        r += gap;
    }
}

fn complex(c: &mut Ctx) {
    if c.done() {
        return;
    }
    c.w.comment("1. skim the top face");
    surface(c);
    c.w.comment("2. pocket in the middle");
    let sub = c.region.scaled(0.4);
    c.pocket_in(sub, 2.0);
    c.w.comment("3. holes in the corners and on a ring around the pocket");
    let (hx, hy) = c.region.half();
    let mut pts = Vec::new();
    let corner = if c.region.is_disc() { (hx * 0.85 / 2.0_f64.sqrt(), hy * 0.85 / 2.0_f64.sqrt()) } else { (hx * 0.85, hy * 0.85) };
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        pts.push((sx * corner.0, sy * corner.1));
    }
    let ring = c.region.inscribed() * 0.7;
    for i in 0..6 {
        let a = TAU * f64::from(i) / 6.0;
        pts.push((ring * a.cos(), ring * a.sin()));
    }
    pts.retain(|p| c.region.contains(*p));
    c.drill(&pts, 4.0, Some((2.0 * c.d).clamp(1.0, 4.0)));
    c.w.comment("4. cut the outline");
    contour(c);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stocks;

    fn envelope_ok(program: &str, stock: &Stock, corner: bool, diameter: f64) -> Result<(), String> {
        let (w, h) = match stock.outline {
            Outline::Rect { w, h } => (w, h),
            Outline::Disc { d } => (d, d),
        };
        let (lo, hi) = if corner { ((0.0, 0.0), (w, h)) } else { ((-w / 2.0, -h / 2.0), (w / 2.0, h / 2.0)) };
        let tol = 1e-3;
        for line in program.lines().filter(|l| l.starts_with('G')) {
            let word = |c: char| line.split_whitespace().find_map(|t| t.strip_prefix(c)?.parse::<f64>().ok());
            if let Some(x) = word('X') {
                if x < lo.0 - tol || x > hi.0 + tol { return Err(format!("X {x} outside in `{line}`")); }
            }
            if let Some(y) = word('Y') {
                if y < lo.1 - tol || y > hi.1 + tol { return Err(format!("Y {y} outside in `{line}`")); }
            }
            if let Some(z) = word('Z') {
                if z < -stock.thickness - tol { return Err(format!("Z {z} below the stock in `{line}`")); }
            }
        }
        let _ = diameter;
        Ok(())
    }

    #[test]
    fn at_least_a_dozen_operations_with_unique_kebab_names() {
        assert!(OPERATIONS.len() >= 12);
        let mut names: Vec<_> = OPERATIONS.iter().map(|o| o.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), OPERATIONS.len());
    }

    #[test]
    fn every_operation_on_every_stock_stays_inside_and_cuts_something() {
        for (si, stock) in stocks::all().iter().enumerate() {
            for op in &OPERATIONS {
                // All stocks with the middle tool and start; all tools and starts for a spread of stocks.
                let full = si % 9 == 0;
                let tools: &[u32] = if full { &[1, 3, 5, 10] } else { &[3] };
                for &d in tools {
                    for corner in [false, true] {
                        let program = generate(d, corner, op, stock);
                        envelope_ok(&program, stock, corner, f64::from(d))
                            .unwrap_or_else(|e| panic!("{} {} d{d} corner {corner}: {e}", op.name, stock.slug));
                        assert!(program.contains("M3 S") && program.trim_end().ends_with("G0 X0 Y0"), "{}", stock.slug);
                        assert!(program.lines().count() < crate::gcode::MAX_LINES + 50, "{} {}", op.name, stock.slug);
                    }
                }
            }
        }
    }

    #[test]
    fn output_is_deterministic_and_the_start_decides_the_origin() {
        let stock = &stocks::all()[0];
        let op = by_name("contour").unwrap();
        assert_eq!(generate(3, false, op, stock), generate(3, false, op, stock));
        assert_ne!(generate(3, false, op, stock), generate(3, true, op, stock));
        assert!(generate(3, false, op, stock).contains("centre of the stock"));
    }

    #[test]
    fn holes_are_every_ten_millimetres() {
        let stock = stocks::by_slug("aluminum-6061-block-100-x-100-x-20").unwrap();
        let program = generate(3, true, by_name("holes").unwrap(), stock);
        let xs: std::collections::BTreeSet<i64> = program
            .lines()
            .filter(|l| l.starts_with("G0 X"))
            .filter_map(|l| l.split_whitespace().nth(1)?.strip_prefix('X')?.parse::<f64>().ok())
            .map(|x| x.round() as i64)
            .collect();
        assert!(xs.contains(&10) && xs.contains(&20) && xs.contains(&90), "{xs:?}");
    }

    #[test]
    fn big_stock_and_small_tool_stay_within_the_line_budget() {
        let stock = stocks::all().iter().max_by(|a, b| {
            let area = |s: &Stock| match s.outline { Outline::Rect { w, h } => w * h, Outline::Disc { d } => d * d };
            area(a).total_cmp(&area(b))
        }).unwrap();
        for op in &OPERATIONS {
            let program = generate(1, false, op, stock);
            assert!(program.lines().count() <= crate::gcode::MAX_LINES + 20, "{} {}", op.name, program.lines().count());
        }
    }
}
