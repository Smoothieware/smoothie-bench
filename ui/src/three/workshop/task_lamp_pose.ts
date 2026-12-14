/**
 * Kinematics of the articulated task lamp (a swing-arm lamp: base, two spring-balanced arms, a swivelling bell shade).
 * Planar chain in a vertical plane that turns about the base: yaw, shoulder, elbow, shade tilt. Pure maths, no THREE.
 */

/** Dimensions of one lamp model's articulated chain. */
export interface LampSpec {
    /** Lower arm, shoulder pivot to elbow, metres. */
    lower_m: number;
    /** Upper arm, elbow to the shade's pivot, metres. */
    upper_m: number;
    /** Height of the shoulder pivot above the desk, metres. */
    shoulder_m: number;
    /** Smallest angle between the two arms, radians. */
    min_elbow: number;
    /** The shade's pivot stays this high above the desk so the shade never sinks into it, metres. */
    min_head_m: number;
}

/** The lower arm never lies flatter than this against the desk or past vertical, radians. */
export const SHOULDER_MARGIN_RAD = (8 * Math.PI) / 180;

/** Joint values. Angles of the arms and the shade axis are measured from the horizontal, upward positive. */
export interface LampPose {
    /** Turn of the arm plane about the vertical; 0 reaches along +z, a quarter turn along +x. */
    yaw: number;
    /** Lower arm angle from horizontal. */
    shoulder: number;
    /** Upper arm angle from horizontal (never above the lower arm's). */
    elbow: number;
    /** Shade axis angle from horizontal, negative looks down. */
    tilt: number;
}

/** The lamp as it first stands: arms raised in a Z, shade looking down at the desk. */
export const REST_POSE: LampPose = { yaw: 0.9, shoulder: 1.1, elbow: 0.25, tilt: -0.9 };

/** A point of the arm plane: u along the yaw direction, v upward, both from the shoulder pivot. */
export interface PlanePoint { u: number; v: number }

export interface LampJoints { elbow: PlanePoint; head: PlanePoint }

const clamp = (value: number, low: number, high: number): number => Math.max(low, Math.min(high, value));

/** Elbow and shade pivot of a pose, in the arm plane, from the shoulder pivot. */
export function forward(spec: LampSpec, pose: LampPose): LampJoints {
    const elbow = { u: spec.lower_m * Math.cos(pose.shoulder), v: spec.lower_m * Math.sin(pose.shoulder) };
    return { elbow, head: { u: elbow.u + spec.upper_m * Math.cos(pose.elbow), v: elbow.v + spec.upper_m * Math.sin(pose.elbow) } };
}

/**
 * Brings the shade's pivot as near as the arms allow to a wanted point of the arm plane (from the shoulder), elbow up.
 * The shade keeps its tilt. Joint limits are always respected, so the pivot may stop short of the wanted point.
 */
export function solve_plane(spec: LampSpec, want: PlanePoint, pose: LampPose): LampPose {
    const min_reach = Math.sqrt(spec.lower_m ** 2 + spec.upper_m ** 2 - 2 * spec.lower_m * spec.upper_m * Math.cos(spec.min_elbow));
    const max_reach = (spec.lower_m + spec.upper_m) * 0.9995;
    // The pivot never goes below its minimum height over the desk.
    const floor = spec.min_head_m - spec.shoulder_m;
    const v = Math.max(want.v, floor);
    const length = Math.hypot(want.u, v);
    const reach = clamp(length, min_reach, max_reach);
    const scale = length > 1e-9 ? reach / length : 1;
    const target = length > 1e-9 ? { u: want.u * scale, v: v * scale } : { u: reach, v: 0 };
    const to_target = Math.atan2(target.v, target.u);
    const spread = Math.acos(clamp((spec.lower_m ** 2 + reach ** 2 - spec.upper_m ** 2) / (2 * spec.lower_m * reach), -1, 1));
    const shoulder = clamp(to_target + spread, SHOULDER_MARGIN_RAD, Math.PI - SHOULDER_MARGIN_RAD);
    const elbow_point = { u: spec.lower_m * Math.cos(shoulder), v: spec.lower_m * Math.sin(shoulder) };
    const aim = Math.atan2(target.v - elbow_point.v, target.u - elbow_point.u);
    // The upper arm bends down from the lower arm's line, by at most the supplement of the smallest elbow angle.
    const elbow = clamp(aim, shoulder - (Math.PI - spec.min_elbow), shoulder);
    return { ...pose, shoulder, elbow };
}

/** Shade pivot of a pose in world coordinates, given the shoulder pivot. */
export function head_world(spec: LampSpec, shoulder_world: readonly [number, number, number], pose: LampPose): [number, number, number] {
    const { head } = forward(spec, pose);
    return [shoulder_world[0] + head.u * Math.sin(pose.yaw), shoulder_world[1] + head.v, shoulder_world[2] + head.u * Math.cos(pose.yaw)];
}

/** Moves the shade's pivot toward a world point, turning the arm plane to face it. */
export function solve_world(spec: LampSpec, shoulder_world: readonly [number, number, number], want: readonly [number, number, number], pose: LampPose): LampPose {
    const dx = want[0] - shoulder_world[0];
    const dz = want[2] - shoulder_world[2];
    const u = Math.hypot(dx, dz);
    // Straight above the shoulder the plane's direction is undefined: keep it.
    const yaw = u > 0.02 ? Math.atan2(dx, dz) : pose.yaw;
    return solve_plane(spec, { u, v: want[1] - shoulder_world[1] }, { ...pose, yaw });
}

/** Tilts the shade, keeping its pivot, so that its axis points at a world point. */
export function aim_at(spec: LampSpec, shoulder_world: readonly [number, number, number], pose: LampPose, point: readonly [number, number, number]): LampPose {
    const head = head_world(spec, shoulder_world, pose);
    const along = (point[0] - head[0]) * Math.sin(pose.yaw) + (point[2] - head[2]) * Math.cos(pose.yaw);
    return { ...pose, tilt: clamp(Math.atan2(point[1] - head[1], along), -Math.PI * 0.49, Math.PI * 0.49) };
}

/** The four joints a hand can turn one at a time. */
export type JointName = 'yaw' | 'shoulder' | 'elbow' | 'tilt';

/** Where the shade's pivot is above the desk for a pose, metres. */
export function head_height(spec: LampSpec, pose: LampPose): number {
    return spec.shoulder_m + forward(spec, pose).head.v;
}

/**
 * Turns one joint to an angle and leaves the others alone: the shoulder carries the upper arm with it (the elbow's bend
 * stays) but the shade keeps looking where it looked. Limits apply; a move that would sink the shade into the desk is refused.
 */
export function turn_joint(spec: LampSpec, pose: LampPose, joint: JointName, angle: number): LampPose {
    let next: LampPose;
    if (joint === 'yaw') next = { ...pose, yaw: angle };
    else if (joint === 'tilt') next = { ...pose, tilt: clamp(angle, -Math.PI * 0.49, Math.PI * 0.49) };
    else if (joint === 'shoulder') {
        const shoulder = clamp(angle, SHOULDER_MARGIN_RAD, Math.PI - SHOULDER_MARGIN_RAD);
        next = { ...pose, shoulder, elbow: pose.elbow + (shoulder - pose.shoulder) };
    } else next = { ...pose, elbow: clamp(angle, pose.shoulder - (Math.PI - spec.min_elbow), pose.shoulder) };
    return head_height(spec, next) >= spec.min_head_m ? next : pose;
}
