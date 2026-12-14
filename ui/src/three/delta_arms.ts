// External
import { Vector3 } from 'three';

// Ours
import type { KinematicsDefinition } from '@shared-types/generated';

/**
 * The arms of parallel (delta) machines as rods between ball joints, in the machine frame (Z up, mm), from the
 * effector position the simulator reports (pure, unit-tested). It repeats the geometry of `bench_machine`'s
 * delta solvers for drawing only; the simulator stays authoritative for positions.
 */

/** One straight member between two joints. */
export interface Rod {
    /** Fixed or carriage end. */
    from: Vector3;
    /** Effector (or elbow) end. */
    to: Vector3;
}

export const TOWER_ANGLES_DEG = [210, 330, 90] as const;
const TAN30 = 1 / Math.sqrt(3);

type Linear = Extract<KinematicsDefinition, { type: 'delta' }>;
type Rotary = Extract<KinematicsDefinition, { type: 'rotary_delta' }>;

/** Carriage to effector, one rod per tower; towers the arm cannot reach are left out. */
function linear_rods(geometry: Linear, effector: Vector3): Rod[] {
    const [dx, dy] = geometry.effector_offset;
    const end = new Vector3(effector.x - dx, effector.y - dy, effector.z);
    const rods: Rod[] = [];
    TOWER_ANGLES_DEG.forEach((nominal, i) => {
        const angle = ((nominal + (geometry.tower_angle_trim_deg[i] ?? 0)) * Math.PI) / 180;
        const radius = geometry.tower_radius + (geometry.tower_radius_trim[i] ?? 0);
        const x = radius * Math.cos(angle);
        const y = radius * Math.sin(angle);
        const radicand = geometry.arm_length ** 2 - (end.x - x) ** 2 - (end.y - y) ** 2;
        if (radicand >= 0) {
            rods.push({ from: new Vector3(x, y, end.z + Math.sqrt(radicand)), to: end.clone() });
        }
    });
    return rods;
}

/** The upper arm angle (radians) that reaches `point` seen in one arm's plane (`delta_calcAngleYZ`). */
function arm_angle(g: Required<Rotary>, point: Vector3): number | null {
    const y1 = -0.5 * TAN30 * g.delta_f;
    const y0 = point.y - 0.5 * TAN30 * g.delta_e;
    const a = (point.x ** 2 + y0 ** 2 + point.z ** 2 + g.delta_rf ** 2 - g.delta_re ** 2 - y1 ** 2) / (2 * point.z);
    const b = (y1 - y0) / point.z;
    const d = -((a + b * y1) ** 2) + g.delta_rf * (b * b * g.delta_rf + g.delta_rf);
    if (d < 0) {
        return null;
    }
    const yj = (y1 - a * b - Math.sqrt(d)) / (b * b + 1);
    const zj = a + b * yj;
    return Math.atan(-zj / (y1 - yj)) + (yj > y1 ? Math.PI : 0);
}

/** Shoulder to elbow and elbow to effector, two rods per reachable arm. */
function rotary_rods(g: Required<Rotary>, effector: Vector3): Rod[] {
    const z_offset = -(g.delta_z_offset - g.tool_offset - g.delta_ee_offs);
    const sign = g.mirror_xy ? -1 : 1;
    // The solver frame: mirrored X and Y, shoulders in the plane z = 0.
    const solver = new Vector3(sign * effector.x, sign * effector.y, effector.z + z_offset);
    const up = new Vector3(0, 0, 1);
    // The solver's point is the effector's ball joint plane, `tool_offset + delta_ee_offs` above the tool tip, which
    // puts the shoulders at `delta_z_offset` above the table.
    const joint_height = g.tool_offset + g.delta_ee_offs;
    const to_machine = (p: Vector3): Vector3 => new Vector3(sign * p.x, sign * p.y, p.z - z_offset + joint_height);
    const rods: Rod[] = [];
    for (const turn of [0, (2 * Math.PI) / 3, (-2 * Math.PI) / 3]) {
        const point = solver.clone().applyAxisAngle(up, -turn);
        const angle = arm_angle(g, point);
        if (angle === null) {
            continue;
        }
        const shoulder = new Vector3(0, -0.5 * TAN30 * g.delta_f, 0);
        const elbow = new Vector3(0, shoulder.y - g.delta_rf * Math.cos(angle), -g.delta_rf * Math.sin(angle));
        const wrist = new Vector3(point.x, point.y - 0.5 * TAN30 * g.delta_e, point.z);
        const [s, e, w] = [shoulder, elbow, wrist].map(p => to_machine(p.applyAxisAngle(up, turn))) as [Vector3, Vector3, Vector3];
        rods.push({ from: s, to: e }, { from: e.clone(), to: w });
    }
    return rods;
}

type Scara = Extract<KinematicsDefinition, { type: 'scara' }>;

/** Height of the SCARA's upper arm above the table plane; the forearm runs just under it. */
const SCARA_ARM_MM = 112;
const SCARA_FOREARM_MM = 92;

/** Upper arm and forearm of a Morgan SCARA reaching `effector` (the same solve as `bench_machine`'s). */
function scara_rods(g: Required<Scara>, effector: Vector3): Rod[] {
    const [ox, oy] = g.offset as [number, number];
    const [x, y] = [effector.x - ox, effector.y - oy];
    const [l1, l2] = [g.arm1_length, g.arm2_length];
    const c2 = Math.max(-0.95, Math.min(0.95, (x * x + y * y - l1 * l1 - l2 * l2) / (2 * l1 * l1)));
    const theta = -(Math.atan2(x, y) - Math.atan2(l1 + l2 * c2, l2 * Math.sqrt(1 - c2 * c2)));
    const elbow = [ox + l1 * Math.cos(theta), oy + l1 * Math.sin(theta)] as const;
    return [
        { from: new Vector3(ox, oy, SCARA_ARM_MM), to: new Vector3(elbow[0], elbow[1], SCARA_ARM_MM) },
        { from: new Vector3(elbow[0], elbow[1], SCARA_FOREARM_MM), to: new Vector3(effector.x, effector.y, SCARA_FOREARM_MM) },
    ];
}

/** How many rods the machine draws (0 for machines without parallel arms). */
export function rod_count(kinematics: KinematicsDefinition): number {
    return kinematics.type === 'delta' ? 3 : kinematics.type === 'rotary_delta' ? 6 : kinematics.type === 'scara' ? 2 : 0;
}

/** The rods with the effector at `effector`. */
export function delta_rods(kinematics: KinematicsDefinition, effector: Vector3): Rod[] {
    if (kinematics.type === 'delta') {
        return linear_rods(kinematics, effector);
    }
    // The server sends every field of the geometry (serde fills the firmware defaults).
    if (kinematics.type === 'scara') return scara_rods(kinematics as Required<Scara>, effector);
    return kinematics.type === 'rotary_delta' ? rotary_rods(kinematics as Required<Rotary>, effector) : [];
}
