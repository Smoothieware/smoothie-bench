// External
import * as THREE from 'three';

// Ours
import type { LampPose, LampSpec } from './task_lamp_pose';
import { REST_POSE, SHOULDER_MARGIN_RAD, forward, head_height } from './task_lamp_pose';
import { add_grips } from './task_lamp_grips';

/** How the head of a lamp is built. */
type HeadKind = 'bell' | 'dome' | 'cone' | 'ring';
/** How the arms are built: two parallel bars with a spring, a bendable tube, flat aluminium bars, or one boom on a pole. */
type NeckKind = 'bars' | 'tube' | 'flat' | 'boom';

/** One model of desk lamp that the shop sells. */
export interface LampModel {
    /** Catalogue entry id. */
    id: string;
    spec: LampSpec;
    head: HeadKind;
    neck: NeckKind;
    body: number;
    accent: number;
    /** Where the bulb sits on the shade's axis, and where the shade's mouth is: radius and distance, metres. */
    bulb_x: number;
    rim_x: number;
    rim_r: number;
    /** Radius of the light's source (the soft edge of shadows), metres. */
    source_r: number;
    /** Radius of the base disc, metres. */
    base_r: number;
}

const DEG = Math.PI / 180;

/** The four models, drawn after the photos the user chose. */
export const LAMP_MODELS: readonly LampModel[] = [
    { id: 'desk_lamp_swing_arm_lamp', spec: { lower_m: 0.3, upper_m: 0.3, shoulder_m: 0.07, min_elbow: 28 * DEG, min_head_m: 0.11 },
      head: 'bell', neck: 'bars', body: 0x1c1d20, accent: 0x303338, bulb_x: 0.07, rim_x: 0.15, rim_r: 0.075, source_r: 0.025, base_r: 0.04 },
    { id: 'desk_lamp_gooseneck_lamp', spec: { lower_m: 0.2, upper_m: 0.2, shoulder_m: 0.05, min_elbow: 70 * DEG, min_head_m: 0.1 },
      head: 'dome', neck: 'tube', body: 0xb9bdc2, accent: 0x6d4f35, bulb_x: 0.055, rim_x: 0.1, rim_r: 0.066, source_r: 0.022, base_r: 0.055 },
    { id: 'desk_lamp_magnifier_lamp', spec: { lower_m: 0.34, upper_m: 0.34, shoulder_m: 0.06, min_elbow: 24 * DEG, min_head_m: 0.12 },
      head: 'ring', neck: 'flat', body: 0x17181a, accent: 0x2b2d30, bulb_x: 0.012, rim_x: 0.0, rim_r: 0.0, source_r: 0.07, base_r: 0.035 },
    { id: 'desk_lamp_counterbalance_lamp', spec: { lower_m: 0.1, upper_m: 0.36, shoulder_m: 0.27, min_elbow: 40 * DEG, min_head_m: 0.1 },
      head: 'cone', neck: 'boom', body: 0x111214, accent: 0x9a9da3, bulb_x: 0.035, rim_x: 0.07, rim_r: 0.037, source_r: 0.014, base_r: 0.06 },
];

/** Lamps that used to be plain boxes: no longer sold, still in saved workshops. */
const LEGACY_LAMPS: Readonly<Record<string, string>> = {
    decoration_task_lamp: 'desk_lamp_swing_arm_lamp',
    solder_gear_magnifier_lamp: 'desk_lamp_magnifier_lamp',
};

/** The model of a catalogue entry, or null when the entry is not a desk lamp. */
export function lamp_model_of(catalogue_id: string): LampModel | null {
    // The plain-box lamps of saved workshops are drawn as the matching desk lamp.
    const id = LEGACY_LAMPS[catalogue_id] ?? catalogue_id;
    return LAMP_MODELS.find(model => model.id === id) ?? null;
}

/** Half angle of the cone of light the shade lets through, radians. */
export function cutoff_of(model: LampModel): number {
    return model.head === 'ring' ? 75 * DEG : Math.atan2(model.rim_r, model.rim_x - model.bulb_x);
}

/** A built lamp: the group to put in the scene and the moving parts to pose. */
export interface LampRig {
    model: LampModel;
    pose: LampPose;
    /** The lamp, with its origin on the desk under the base. */
    root: THREE.Group;
    /** The part that moves: the arms and head (a click on the base moves the whole item instead). */
    arms: THREE.Group;
    lower: THREE.Group;
    upper: THREE.Group;
    head: THREE.Group;
    neck: THREE.Mesh | null;
    /** The light cast on the desk and on things, added to the room by the scene. */
    pool: THREE.Mesh | null;
    light: THREE.SpotLight | null;
    /** The handles that turn one joint each (task_lamp_grips.ts). */
    grips: THREE.Group[];
}

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, name: string, x = 0, y = 0, z = 0): THREE.Mesh {
    const node = new THREE.Mesh(geometry, material);
    node.name = name;
    node.position.set(x, y, z);
    node.castShadow = true;
    return node;
}

/** A coil of wire along an arm, for the springs of a swing-arm lamp. */
function spring(length: number, material: THREE.Material): THREE.Mesh {
    const points: THREE.Vector3[] = [];
    const turns = Math.max(6, Math.round(length / 0.012));
    for (let index = 0; index <= turns * 8; index++) {
        const angle = (index / 8) * Math.PI * 2;
        points.push(new THREE.Vector3((index / (turns * 8)) * length, Math.cos(angle) * 0.0045, Math.sin(angle) * 0.0045));
    }
    return mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points), turns * 8, 0.0011, 4), material, 'spring');
}

function lathe(profile: readonly [number, number][]): THREE.LatheGeometry {
    const geometry = new THREE.LatheGeometry(profile.map(([r, along]) => new THREE.Vector2(r, along)), 28);
    geometry.rotateZ(-Math.PI / 2); // The lathe turns about y; the shade's axis is x.
    return geometry;
}

const PROFILES: Record<'bell' | 'dome' | 'cone', [number, number][]> = {
    bell: [[0.016, 0], [0.02, 0.03], [0.045, 0.062], [0.066, 0.106], [0.075, 0.15]],
    dome: [[0.02, 0], [0.04, 0.025], [0.057, 0.06], [0.066, 0.1]],
    cone: [[0.012, 0], [0.026, 0.035], [0.037, 0.07]],
};

function build_head(model: LampModel, metal: THREE.Material, inner: THREE.Material): THREE.Group {
    const head = new THREE.Group();
    head.name = 'lamp-head';
    head.add(mesh(new THREE.SphereGeometry(0.013, 12, 8), metal, 'knuckle'));
    if (model.head === 'ring') {
        const ring = mesh(new THREE.TorusGeometry(0.085, 0.014, 10, 36), metal, 'ring', 0.02);
        ring.rotation.y = Math.PI / 2;
        const lens = mesh(new THREE.CircleGeometry(0.073, 32), new THREE.MeshStandardMaterial({ color: 0xbfe6d2, transparent: true, opacity: 0.35, roughness: 0.05 }), 'lens', 0.02);
        lens.rotation.y = Math.PI / 2;
        head.add(ring, lens);
    } else {
        const shell = lathe(PROFILES[model.head]);
        head.add(mesh(shell, new THREE.MeshStandardMaterial({ color: model.body, roughness: 0.5, metalness: 0.55, side: THREE.DoubleSide }), 'shade'));
        const lining = mesh(lathe(PROFILES[model.head].map(([r, along]) => [r * 0.97, along] as [number, number])), inner, 'lining');
        head.add(lining);
        const socket = mesh(new THREE.CylinderGeometry(0.014, 0.014, 0.04, 12), metal, 'socket', model.bulb_x - 0.02);
        socket.rotation.z = Math.PI / 2;
        head.add(socket);
    }
    head.add(mesh(new THREE.SphereGeometry(model.head === 'ring' ? 0.03 : model.source_r, 14, 10), new THREE.MeshBasicMaterial({ color: 0xfff1c4 }), 'bulb', model.bulb_x));
    return head;
}

/** Builds a lamp standing on the desk, in the given pose. Does not light anything yet. */
export function build_lamp(model: LampModel, pose: LampPose = REST_POSE): LampRig {
    const metal = new THREE.MeshStandardMaterial({ color: model.body, metalness: 0.6, roughness: 0.4 });
    const accent = new THREE.MeshStandardMaterial({ color: model.accent, metalness: 0.5, roughness: 0.45 });
    const inner = new THREE.MeshStandardMaterial({ color: 0xf2efe6, roughness: 0.7, side: THREE.BackSide });
    const wire = new THREE.MeshStandardMaterial({ color: 0xaeb2b8, metalness: 0.8, roughness: 0.35 });
    const spec = model.spec;
    const root = new THREE.Group();
    root.name = 'lamp';
    const base = mesh(new THREE.CylinderGeometry(model.base_r, model.base_r * 1.08, 0.02, 24), metal, 'lamp-base', 0, 0.01);
    root.add(base);
    if (model.neck === 'boom') root.add(mesh(new THREE.CylinderGeometry(0.011, 0.014, spec.shoulder_m, 12), accent, 'lamp-pole', 0, spec.shoulder_m / 2));
    else root.add(mesh(new THREE.BoxGeometry(0.03, spec.shoulder_m, 0.036), metal, 'lamp-post', 0, spec.shoulder_m / 2 + 0.01));
    const arms = new THREE.Group();
    arms.name = 'lamp-arms';
    arms.position.y = spec.shoulder_m;
    const lower = new THREE.Group();
    const upper = new THREE.Group();
    const head = build_head(model, metal, inner);
    lower.add(upper);
    upper.add(head);
    arms.add(lower);
    root.add(arms);
    const joint = (parent: THREE.Group, radius: number): void => {
        const cap = mesh(new THREE.CylinderGeometry(radius, radius, model.neck === 'flat' ? 0.05 : 0.034, 16), accent, 'joint');
        cap.rotation.x = Math.PI / 2;
        parent.add(cap);
    };
    let neck: THREE.Mesh | null = null;
    if (model.neck === 'bars' || model.neck === 'flat') {
        const is_flat = model.neck === 'flat';
        for (const [group, length] of [[lower, spec.lower_m], [upper, spec.upper_m]] as const) {
            for (const side of [-1, 1]) {
                group.add(mesh(new THREE.BoxGeometry(length, is_flat ? 0.014 : 0.007, is_flat ? 0.034 : 0.012), metal, 'bar', length / 2, side * (is_flat ? 0.017 : 0.011), 0));
            }
            if (!is_flat) { const coil = spring(length * 0.8, wire); coil.position.set(length * 0.1, 0, 0); group.add(coil); }
            joint(group, is_flat ? 0.026 : 0.017);
        }
    } else if (model.neck === 'boom') {
        lower.add(mesh(new THREE.BoxGeometry(spec.lower_m, 0.012, 0.02), metal, 'bar', spec.lower_m / 2));
        upper.add(mesh(new THREE.CylinderGeometry(0.0045, 0.0045, spec.upper_m + 0.1, 8).rotateZ(Math.PI / 2), wire, 'boom', (spec.upper_m - 0.1) / 2));
        upper.add(mesh(new THREE.CylinderGeometry(0.02, 0.02, 0.05, 14).rotateZ(Math.PI / 2), metal, 'counterweight', -0.07));
        joint(lower, 0.015);
        joint(upper, 0.015);
    } else {
        neck = mesh(new THREE.BufferGeometry(), new THREE.MeshStandardMaterial({ color: model.accent, metalness: 0.7, roughness: 0.35 }), 'neck');
        arms.add(neck);
    }
    const rig: LampRig = { model, pose, root, arms, lower, upper, head, neck, pool: null, light: null, grips: [] };
    add_grips(rig);
    apply_pose(rig, pose);
    return rig;
}

/** Poses a built lamp. The tube of a gooseneck is redrawn, everything else only turns. */
export function apply_pose(rig: LampRig, pose: LampPose): void {
    rig.pose = pose;
    const spec = rig.model.spec;
    rig.arms.rotation.y = pose.yaw - Math.PI / 2;
    rig.lower.rotation.z = pose.shoulder;
    rig.upper.position.set(spec.lower_m, 0, 0);
    rig.upper.rotation.z = pose.elbow - pose.shoulder;
    rig.head.position.set(spec.upper_m, 0, 0);
    rig.head.rotation.z = pose.tilt - pose.elbow;
    if (rig.neck !== null) {
        const joints = forward(spec, pose);
        const start = new THREE.Vector3(0, 0, 0);
        const end = new THREE.Vector3(joints.head.u, joints.head.v, 0);
        const out = new THREE.Vector3(Math.cos(pose.shoulder), Math.sin(pose.shoulder), 0).multiplyScalar(spec.lower_m * 0.9);
        const into = new THREE.Vector3(Math.cos(pose.elbow), Math.sin(pose.elbow), 0).multiplyScalar(spec.upper_m * 0.9);
        const curve = new THREE.CubicBezierCurve3(start, start.clone().add(out), end.clone().sub(into), end);
        rig.neck.geometry.dispose();
        rig.neck.geometry = new THREE.TubeGeometry(curve, 28, 0.0065, 8);
    }
}

/** The bulb in world coordinates and the unit direction the shade points in. Needs matrices up to date. */
export function lamp_source(rig: LampRig): { bulb: THREE.Vector3; axis: THREE.Vector3 } {
    rig.root.updateWorldMatrix(true, true);
    const bulb = rig.head.localToWorld(new THREE.Vector3(rig.model.bulb_x, 0, 0));
    const axis = rig.head.localToWorld(new THREE.Vector3(1, 0, 0)).sub(rig.head.localToWorld(new THREE.Vector3(0, 0, 0))).normalize();
    return { bulb, axis };
}

/** Poses the user left lamps in, kept between visits. */
const POSE_KEY = 'smoothie-bench.lamp-poses';

/** Restore only the lamp in this workshop, with joint limits for its current model. */
export function saved_pose(workshop: string, item_id: string, spec: LampSpec): LampPose | null {
    try {
        const all = JSON.parse(localStorage.getItem(POSE_KEY) ?? '{}') as Record<string, LampPose>;
        const pose = all[JSON.stringify([workshop, item_id])] ?? (workshop === 'default' ? all[item_id] : undefined);
        if (!pose || ![pose.yaw, pose.shoulder, pose.elbow, pose.tilt].every(Number.isFinite)) return null;
        const shoulder = Math.max(SHOULDER_MARGIN_RAD, Math.min(Math.PI - SHOULDER_MARGIN_RAD, pose.shoulder));
        const limited = {
            yaw: Math.atan2(Math.sin(pose.yaw), Math.cos(pose.yaw)),
            shoulder,
            elbow: Math.max(shoulder - (Math.PI - spec.min_elbow), Math.min(shoulder, pose.elbow)),
            tilt: Math.max(-Math.PI * 0.49, Math.min(Math.PI * 0.49, pose.tilt)),
        };
        return head_height(spec, limited) >= spec.min_head_m ? limited : null;
    } catch { return null; }
}

/** Save a lamp's settled joints, scoped to the workshop and item. */
export function save_pose(workshop: string, item_id: string, pose: LampPose): void {
    try {
        const all = JSON.parse(localStorage.getItem(POSE_KEY) ?? '{}') as Record<string, LampPose>;
        all[JSON.stringify([workshop, item_id])] = { yaw: pose.yaw, shoulder: pose.shoulder, elbow: pose.elbow, tilt: pose.tilt };
        localStorage.setItem(POSE_KEY, JSON.stringify(all));
    } catch { /* A full or blocked store only means the pose is not remembered. */ }
}
