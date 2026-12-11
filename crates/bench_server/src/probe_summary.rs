//! Derived probing analyses (plan 10 step 10.10): a plane fit over many contacts, and the centre and
//! separation of two opposing contacts. Pure arithmetic over retained results; no firmware behaviour.

use bench_types::api::{EdgeFindSummary, ProbeGridSummary, ProbeResult, ProbeSource, ProbeSummary};

/// Normals closer than this to antiparallel count as opposing faces (about 2.5 degrees).
const OPPOSING_DOT: f64 = -0.999;

/// Summarises the probe contacts among `rows`; releases, endstops and tool setters are ignored.
#[must_use]
pub fn summarise(rows: &[ProbeResult]) -> ProbeSummary {
    let contacts: Vec<&ProbeResult> =
        rows.iter().filter(|row| row.is_contact && row.source == ProbeSource::Probe).collect();
    ProbeSummary { grid: grid(&contacts), edge: edge(&contacts) }
}

fn grid(contacts: &[&ProbeResult]) -> Option<ProbeGridSummary> {
    if contacts.len() < 3 {
        return None;
    }
    let count = contacts.len() as f64;
    let mut mean = [0.0; 3];
    for row in contacts {
        for (total, value) in mean.iter_mut().zip(row.position_mm) {
            *total += value / count;
        }
    }
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for row in contacts {
        let [x, y, z] = std::array::from_fn(|axis| row.position_mm[axis] - mean[axis]);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xz += x * z;
        yz += y * z;
    }
    // Points on one line (or one spot) do not define a plane.
    let determinant = xx * yy - xy * xy;
    if determinant <= 1e-9 * (xx + yy) * (xx + yy) {
        return None;
    }
    let slope_x = (xz * yy - yz * xy) / determinant;
    let slope_y = (yz * xx - xz * xy) / determinant;
    let height = |row: &ProbeResult| row.position_mm[2];
    let residual = |row: &ProbeResult| {
        height(row)
            - (mean[2] + slope_x * (row.position_mm[0] - mean[0]) + slope_y * (row.position_mm[1] - mean[1]))
    };
    let fold = |value: &dyn Fn(&ProbeResult) -> f64| {
        contacts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), row| {
            (lo.min(value(row)), hi.max(value(row)))
        })
    };
    let (min_z_mm, max_z_mm) = fold(&height);
    let (low, high) = fold(&residual);
    Some(ProbeGridSummary {
        count: u32::try_from(contacts.len()).unwrap_or(u32::MAX),
        min_z_mm,
        max_z_mm,
        slope_x,
        slope_y,
        z_at_origin_mm: mean[2] - slope_x * mean[0] - slope_y * mean[1],
        flatness_mm: high - low,
    })
}

/// The latest contact paired with the most recent earlier contact on an opposing face.
fn edge(contacts: &[&ProbeResult]) -> Option<EdgeFindSummary> {
    let (last, earlier) = contacts.split_last()?;
    let normal = last.normal?;
    let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let first =
        earlier.iter().rev().find(|row| row.normal.is_some_and(|other| dot(other, normal) < OPPOSING_DOT))?;
    let between = std::array::from_fn(|axis| last.position_mm[axis] - first.position_mm[axis]);
    Some(EdgeFindSummary {
        first_index: first.index,
        second_index: last.index,
        separation_mm: dot(between, normal).abs(),
        centre_mm: std::array::from_fn(|axis| f64::midpoint(first.position_mm[axis], last.position_mm[axis])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(index: u64, position_mm: [f64; 3], normal: [f64; 3]) -> ProbeResult {
        serde_json::from_value(serde_json::json!({
            "index": index, "sim_time_us": index, "position_mm": position_mm, "is_contact": true,
            "source": "probe", "probe_id": "touch", "expected_surface_mm": null, "deviation_mm": null,
            "body_id": null, "normal": normal,
        }))
        .expect("probe result")
    }

    #[test]
    fn a_tilted_grid_gives_its_plane_and_flatness() {
        let rows: Vec<ProbeResult> = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [10.0, 10.0]]
            .iter()
            .enumerate()
            .map(|(i, [x, y])| contact(i as u64, [*x, *y, 2.0 + 0.01 * x - 0.02 * y], [0.0, 0.0, 1.0]))
            .collect();
        let grid = summarise(&rows).grid.expect("grid");
        assert!((grid.slope_x - 0.01).abs() < 1e-12 && (grid.slope_y + 0.02).abs() < 1e-12);
        assert!((grid.z_at_origin_mm - 2.0).abs() < 1e-12 && grid.flatness_mm.abs() < 1e-12);
        assert!(summarise(&rows).edge.is_none());
    }

    #[test]
    fn opposing_faces_give_a_centre_and_collinear_points_no_plane() {
        let rows = [
            contact(0, [1.0, 5.0, 0.0], [1.0, 0.0, 0.0]),
            contact(1, [4.0, 5.0, 0.0], [0.0, 1.0, 0.0]),
            contact(2, [9.0, 5.0, 0.0], [-1.0, 0.0, 0.0]),
        ];
        let summary = summarise(&rows);
        let edge = summary.edge.expect("edge");
        assert_eq!((edge.first_index, edge.second_index), (0, 2));
        assert!((edge.separation_mm - 8.0).abs() < 1e-12);
        assert!((edge.centre_mm[0] - 5.0).abs() < 1e-12);
        assert!(summary.grid.is_none());
    }
}
