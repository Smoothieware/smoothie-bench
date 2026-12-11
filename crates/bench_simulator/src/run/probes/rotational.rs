//! Bounded time search for contact involving a changing orientation.
use super::scene::CONTACT_TOLERANCE_MM;
use super::sweep::rigid_ball_hit;
use super::target::Target;
use bench_types::Isometry3;
use bench_workpiece::error::WorkpieceError;
use glam::DVec3;
use std::ops::RangeInclusive;

/// Transform the probe centre into the target frame. A second-derivative bound
/// encloses each interval in a straight ball stroke dilated by its chord error.
pub(super) fn moving_ball_hit(
    target: Target<'_>,
    before: Isometry3,
    start: DVec3,
    end: DVec3,
    radius: f64,
) -> Result<Option<(f64, DVec3, Target<'_>)>, WorkpieceError> {
    let offset_start = start - before.translation;
    let offset_end = end - target.pose.translation;
    let angle = before.rotation.angle_between(target.pose.rotation).abs();
    let relative_travel = offset_start.distance(offset_end);
    let reach = offset_start.length().max(offset_end.length());
    // The library can use normalized linear interpolation for very small angles.
    let acceleration = 2.0 * angle * (2.0 * relative_travel + angle * reach);
    let roundoff = 32.0 * f64::EPSILON * reach.max(radius).max(1.0);
    let target_local = target.at_pose(Isometry3::IDENTITY);
    let local =
        |t| before.rotation.slerp(target.pose.rotation, t).inverse() * offset_start.lerp(offset_end, t);
    let pair = |t| {
        let centre = local(t);
        let point = target_local.nearest(centre);
        (centre.distance(point), point)
    };
    let witness = |t| {
        let (distance, point) = pair(t);
        let at = target.at_pose(before.lerp_slerp(&target.pose, t));
        (distance <= radius + roundoff).then_some((at.pose.transform_point(point), at))
    };
    let may_touch = |lo: f64, hi: f64| {
        let padding = acceleration * (hi - lo).powi(2) / 8.0 + roundoff;
        rigid_ball_hit(target_local, Isometry3::IDENTITY, local(lo), local(hi), radius + padding).is_some()
    };
    if !may_touch(0.0, 1.0) {
        return Ok(None);
    }
    let travel = relative_travel + angle * reach;
    if travel == 0.0 {
        return Ok(witness(0.0).map(|(point, at)| (0.0, point, at)));
    }
    // These local minima supply candidate witnesses only. The chord bounds must
    // independently rule out an earlier contact before returning a candidate.
    let mut seed = None;
    if let Some(found) = witness(0.0) {
        seed = Some((0.0, found));
    } else {
        for segment in 0..16 {
            let lo = f64::from(segment) / 16.0;
            let hi = f64::from(segment + 1) / 16.0;
            if !may_touch(lo, hi) {
                continue;
            }
            let t = minimize(lo, hi, |t| pair(t).0);
            if let Some(found) = witness(t) {
                seed = Some((t, found));
                break;
            }
        }
    }
    Ok(first_rotational_hit(
        travel,
        1.0,
        seed,
        |t| Ok(witness(t)),
        |span| Ok(may_touch(*span.start(), *span.end())),
    )?
    .map(|(time, (point, at))| (time, point, at)))
}

fn minimize(mut lo: f64, mut hi: f64, evaluate: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..64 {
        let third = (hi - lo) / 3.0;
        if evaluate(lo + third) <= evaluate(hi - third) {
            hi -= third;
        } else {
            lo += third;
        }
    }
    (lo + hi) * 0.5
}

/// Search time in order. Only positive contact at an actual pose becomes an edge.
/// An inflated stroke can prove separation, and otherwise only requests further subdivision.
#[allow(clippy::float_cmp)] // exact comparison of stored values is intended
pub(super) fn first_rotational_hit<T>(
    travel: f64,
    limit: f64,
    seed: Option<(f64, T)>,
    mut at: impl FnMut(f64) -> Result<Option<T>, WorkpieceError>,
    mut may_touch: impl FnMut(RangeInclusive<f64>) -> Result<bool, WorkpieceError>,
) -> Result<Option<(f64, T)>, WorkpieceError> {
    if let Some(hit) = at(0.0)? {
        return Ok(Some((0.0, hit)));
    }
    let mut best = match seed {
        Some(seed) => Some(seed),
        None => at(limit)?.map(|hit| (limit, hit)),
    };
    let mut pending = vec![(0.0, limit)];
    for _ in 0..4096 {
        let Some((lo, hi)) = pending.pop() else { return Ok(best) };
        if best.as_ref().is_some_and(|(time, _)| (*time - lo) * travel <= CONTACT_TOLERANCE_MM) {
            return Ok(best);
        }
        match may_touch(lo..=hi) {
            Ok(false) => continue,
            Ok(true) | Err(WorkpieceError::ProbeQueryInvalid(_)) => {}
            Err(error) => return Err(error),
        }
        let mid = (lo + hi) * 0.5;
        if (hi - lo) * travel <= 1e-8 || mid == lo || mid == hi {
            break;
        }
        if let Some(hit) = at(mid)? {
            if best.as_ref().is_none_or(|(time, _)| mid < *time) {
                best = Some((mid, hit));
            }
        } else {
            pending.push((mid, hi));
        }
        pending.push((lo, mid));
    }
    Err(WorkpieceError::ProbeQueryInvalid("could not certify rotational probe contact".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::probes::geometry::Primitive;
    use glam::DQuat;

    #[test]
    fn isolated_corner_tangency_on_a_rotating_box() {
        let half = DVec3::new(0.25, 0.6, 0.2);
        let end = Isometry3 { rotation: DQuat::from_rotation_z(0.45), ..Isometry3::IDENTITY };
        let target = Target::primitive(Primitive::Box(half), end);
        let t = 2.0_f64.sqrt() / 3.0;
        let corner = DQuat::from_rotation_z(0.45 * t) * DVec3::new(half.x, half.y, 0.0);
        let radius = 0.06;
        let centre = corner + corner.normalize() * radius;
        let (found, point, _) =
            moving_ball_hit(target, Isometry3::IDENTITY, centre, centre, radius).unwrap().unwrap();
        assert!((found - t).abs() < 1e-4, "{found} != {t}");
        assert!(point.distance(corner) < 1e-5);
        let miss = centre + corner.normalize() * 1e-7;
        assert!(moving_ball_hit(target, Isometry3::IDENTITY, miss, miss, radius).unwrap().is_none());
    }
}
