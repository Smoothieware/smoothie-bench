// External
import * as THREE from 'three';

/** The mesh name a press or hover on the feed dial reports. */
export const DIAL_FEED = 'dial:feed';
/** The spindle override dial: shown, never operable, because the board has no independent spindle override. */
export const DIAL_SPINDLE = 'dial:spindle';
/** The dial turns through this sweep, from the minimum to the maximum of its range. */
export const DIAL_SWEEP_RAD = (270 * Math.PI) / 180;
const RANGE_MIN = 10;
const RANGE_MAX = 200;
const REFERENCE = 100;

/** Angle of the index for a percentage, clockwise-positive about the panel's +z axis (so it is negated when applied). */
export function dial_angle(percent: number): number {
    const clamped = Math.min(RANGE_MAX, Math.max(RANGE_MIN, percent));
    return ((clamped - (RANGE_MIN + RANGE_MAX) / 2) / (RANGE_MAX - RANGE_MIN)) * DIAL_SWEEP_RAD;
}

/** What a dial currently shows. */
export interface DialView {
    /** Confirmed factor from the board; null when unknown (the index hides). */
    confirmed: number | null;
    /** The factor being edited or awaiting confirmation; drawn as a distinct thin index. */
    requested: number | null;
    /** A command is in flight: the bezel shows the pending ring. */
    is_pending: boolean;
    /** The player can grab it. A read-only dial has no knurl highlight and shows its reason on hover. */
    is_enabled: boolean;
}

const BODY = 0x2b2e33;

/**
 * A panel knob facing +z with its back on z = 0: a knurled edge, a bright solid index for the confirmed value, a thin
 * lighter index for the requested one, and a fixed tick at 100% on the plate that never turns.
 */
export function build_dial(name: string = DIAL_FEED): THREE.Group {
    const group = new THREE.Group();
    group.name = 'panel_dial';
    group.userData.dial = name;
    const plate = new THREE.Mesh(new THREE.CylinderGeometry(0.026, 0.026, 0.003, 32), new THREE.MeshStandardMaterial({ color: 0x1b1d21, roughness: 0.6 }));
    plate.rotation.x = Math.PI / 2;
    plate.position.z = 0.0015;
    const knob = new THREE.Group();
    knob.name = 'dial_knob';
    knob.position.z = 0.003;
    const body = new THREE.Mesh(new THREE.CylinderGeometry(0.0185, 0.0185, 0.014, 36), new THREE.MeshStandardMaterial({ color: BODY, roughness: 0.45, metalness: 0.4 }));
    body.rotation.x = Math.PI / 2;
    body.position.z = 0.007;
    knob.add(body);
    // Knurling: thin ridges around the edge so the rotation reads from a distance.
    for (let ridge = 0; ridge < 24; ridge += 1) {
        const angle = (ridge / 24) * Math.PI * 2;
        const rib = new THREE.Mesh(new THREE.BoxGeometry(0.0018, 0.0026, 0.014), new THREE.MeshStandardMaterial({ color: 0x4a4e55, roughness: 0.5 }));
        rib.position.set(Math.cos(angle) * 0.0188, Math.sin(angle) * 0.0188, 0.007);
        rib.rotation.z = angle;
        knob.add(rib);
    }
    const confirmed = new THREE.Mesh(new THREE.BoxGeometry(0.0032, 0.014, 0.0014), new THREE.MeshStandardMaterial({ color: 0xfff1b0, emissive: 0xffd24a, emissiveIntensity: 0.5, roughness: 0.3 }));
    confirmed.name = 'dial_confirmed';
    confirmed.position.set(0, 0.0085, 0.0147);
    const requested = new THREE.Mesh(new THREE.BoxGeometry(0.0013, 0.016, 0.0012), new THREE.MeshStandardMaterial({ color: 0x7fd4ff, emissive: 0x3fa9e0, emissiveIntensity: 0.8, roughness: 0.3 }));
    requested.name = 'dial_requested';
    requested.position.set(0, 0.009, 0.0156);
    requested.visible = false;
    knob.add(confirmed);
    const requested_pivot = new THREE.Group();
    requested_pivot.name = 'dial_requested_pivot';
    requested_pivot.position.z = 0.003;
    requested_pivot.add(requested);
    const tick = new THREE.Mesh(new THREE.BoxGeometry(0.0022, 0.005, 0.0012), new THREE.MeshStandardMaterial({ color: 0xe9e6dc }));
    const reference_angle = -dial_angle(REFERENCE);
    tick.position.set(-Math.sin(reference_angle) * 0.0235, Math.cos(reference_angle) * 0.0235, 0.0036);
    tick.rotation.z = reference_angle;
    const ring = new THREE.Mesh(new THREE.TorusGeometry(0.0215, 0.0009, 8, 36), new THREE.MeshBasicMaterial({ color: 0xf0b429 }));
    ring.name = 'dial_pending_ring';
    ring.position.z = 0.0036;
    ring.visible = false;
    group.add(plate, knob, requested_pivot, tick, ring);
    // Every pickable part reports the dial's name for hit tests; the two indices keep their own names for in-place updates.
    for (const part of [plate, body, ...knob.children.filter((child): child is THREE.Mesh => child instanceof THREE.Mesh && child !== confirmed)]) {
        part.name = name;
    }
    confirmed.name = 'dial_confirmed';
    return group;
}

/** Updates a dial's indices in place (no allocation); an unknown factor hides the confirmed index. */
export function set_dial(group: THREE.Object3D, view: DialView): void {
    const knob = group.getObjectByName('dial_knob');
    const requested_pivot = group.getObjectByName('dial_requested_pivot');
    const requested = group.getObjectByName('dial_requested');
    const ring = group.getObjectByName('dial_pending_ring');
    const confirmed = group.getObjectByName('dial_confirmed');
    if (knob === undefined || requested_pivot === undefined || requested === undefined || ring === undefined || confirmed === undefined) return;
    // The knob body turns with the confirmed value; with none it rests at its reference.
    knob.rotation.z = -dial_angle(view.confirmed ?? REFERENCE);
    confirmed.visible = view.confirmed !== null;
    requested.visible = view.requested !== null;
    if (view.requested !== null) requested_pivot.rotation.z = -dial_angle(view.requested);
    ring.visible = view.is_pending;
}

/** Actual and target share a fixed zero-to-rated-speed arc. Missing targets stay hidden. */
export function spindle_indices(root: THREE.Object3D | undefined, actual: number | null, target: number | null, rated: number): boolean {
    const group = root?.getObjectByProperty('name', DIAL_SPINDLE)?.parent;
    const dial = group?.userData.dial === DIAL_SPINDLE ? group : group?.parent;
    if (dial?.userData.dial !== DIAL_SPINDLE) return false;
    const key = [actual, target, rated].join('/');
    if (dial.userData.speed_key === key) return false;
    dial.userData.speed_key = key;
    const scale = (rpm: number | null): number | null => rpm === null || rated <= 0 ? null : RANGE_MIN + Math.abs(rpm) / rated * (RANGE_MAX - RANGE_MIN);
    set_dial(dial, { confirmed: scale(actual), requested: scale(target), is_enabled: false, is_pending: false });
    return true;
}
