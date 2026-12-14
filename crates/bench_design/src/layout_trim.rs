//! The trimmed outline of a rectangular head plate: the plate keeps a band along its machine-side edge and
//! rises around each tool's support area, so material the tools do not need is removed.
//!
//! Each tool's region is the convex hull of its support points grown by a margin together with their
//! projection onto the machine-side edge. Such a region fills every column from the edge up to the upper
//! hull of the grown points, so the union of the regions is the upper envelope of those hulls, joined with the
//! edge band. The envelope is one simple polygon that always touches the whole machine-side edge.

/// Material kept around each support area, mm. A drafting assumption, not a manufacturing rule.
pub(crate) const MARGIN_MM: f64 = 3.0;
/// Depth of the band kept along the whole machine-side edge, mm. A drafting assumption.
pub(crate) const BAND_MM: f64 = 8.0;

/// The upper hull of the grown support points of one tool, ordered by x.
fn upper_hull(polygons: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let mut points: Vec<[f64; 2]> = polygons
        .iter()
        .flatten()
        .flat_map(|[x, y]| [[x - MARGIN_MM, y + MARGIN_MM], [x + MARGIN_MM, y + MARGIN_MM]])
        .collect();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    let mut hull: Vec<[f64; 2]> = Vec::new();
    for point in points {
        while hull.len() >= 2 {
            let [ax, ay] = hull[hull.len() - 2];
            let [bx, by] = hull[hull.len() - 1];
            // Drop the last point when it lies on or below the line to the new one.
            if (bx - ax) * (point[1] - ay) - (by - ay) * (point[0] - ax) >= 0.0 {
                hull.pop();
            } else {
                break;
            }
        }
        hull.push(point);
    }
    hull
}

/// The hull height at `x`, if `x` lies in its closed span.
fn height_at(hull: &[[f64; 2]], x: f64) -> Option<f64> {
    let (first, last) = (hull.first()?, hull.last()?);
    if x < first[0] || x > last[0] {
        return None;
    }
    hull.windows(2).find(|pair| x >= pair[0][0] && x <= pair[1][0]).map(|pair| {
        let [[ax, ay], [bx, by]] = [pair[0], pair[1]];
        if bx > ax { ay + (by - ay) * (x - ax) / (bx - ax) } else { ay.max(by) }
    })
}

/// The trimmed outline of a `width` by `depth` plate whose machine-side edge is `v = 0`, counter-clockwise from
/// the origin edge. `supports` holds each tool's support polygons. The result stays inside the plate.
pub(crate) fn rectangle(width: f64, depth: f64, supports: &[Vec<Vec<[f64; 2]>>]) -> Vec<[f64; 2]> {
    let half = width / 2.0;
    let hulls: Vec<Vec<[f64; 2]>> =
        supports.iter().map(|polygons| upper_hull(polygons)).filter(|hull| !hull.is_empty()).collect();
    let mut xs: Vec<f64> = vec![-half, half];
    xs.extend(hulls.iter().flatten().map(|[x, _]| x.clamp(-half, half)));
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let ceiling = |x: f64, from_right: bool| {
        hulls
            .iter()
            .filter(|hull| {
                // A column belongs to a hull on the side of `x` that lies inside its span (the edges are vertical).
                let (lo, hi) = (hull[0][0], hull[hull.len() - 1][0]);
                // Every hull spans at least twice the margin, so lo < hi.
                if from_right { x >= lo && x < hi } else { x > lo && x <= hi }
            })
            .filter_map(|hull| height_at(hull, x))
            .fold(BAND_MM.min(depth), f64::max)
            .min(depth)
    };
    let mut outline = vec![[-half, 0.0], [half, 0.0]];
    for &x in xs.iter().rev() {
        for height in [ceiling(x, false), ceiling(x, true)] {
            if outline.last().is_none_or(|last| (last[0] - x).abs() > 1e-9 || (last[1] - height).abs() > 1e-9) {
                outline.push([x, height]);
            }
        }
    }
    outline
}
