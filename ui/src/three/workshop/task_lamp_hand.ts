// External
import * as THREE from 'three';

// Ours
import type { BenchFrame } from './workshop_layout';
import type { DeskRect, LampSource } from './task_lamp_light';
import { desk_occluders, trace_desk, warm_pixels } from './task_lamp_light';
import { lamp_picture_key, type LampLightCache, type LampPicture } from './lamp_light_cache';
import type { IdleWork } from './idle_work';
import type { LampRig } from './task_lamp';
import { apply_pose, cutoff_of, lamp_source, save_pose } from './task_lamp';
import type { JointName } from './task_lamp_pose';
import { aim_at, forward, solve_world, turn_joint } from './task_lamp_pose';
import { GRIP_WORDS, glow_grip, grip_of } from './task_lamp_grips';

/** The lamp that sits in an item group, if the item is one. */
export function rig_of(group: THREE.Object3D): LampRig | null {
    return (group.userData as { lamp?: LampRig }).lamp ?? null;
}

/** Where a lamp's head (or one of its grips) shows on the canvas, in canvas pixels; null for anything that is not a lamp. */
export function lamp_head_screen(group: THREE.Object3D | undefined, camera: THREE.Camera, canvas: HTMLCanvasElement, joint?: JointName): { x: number; y: number } | null {
    const rig = group === undefined ? null : rig_of(group);
    if (rig === null) return null;
    const grip = joint === undefined ? undefined : rig.grips.find(candidate => grip_of(candidate) === joint);
    const at = (grip?.userData as { at?: THREE.Vector3 } | undefined)?.at;
    const point = (grip !== undefined && at !== undefined ? grip.localToWorld(at.clone()) : rig.head.getWorldPosition(new THREE.Vector3())).project(camera);
    return { x: ((point.x + 1) / 2) * canvas.clientWidth, y: ((1 - point.y) / 2) * canvas.clientHeight };
}

/** The words shown over a lamp's arms and shade. */
export const LAMP_HINT = 'Drag the lamp to move it; hold Shift to aim the shade; click a lamp to show its rings and knob, which turn one joint each';

const MOVING_TEXELS = 64;
const RESTING_TEXELS = 256;

/** The image already bound to each receiver, so a cache hit can leave its texture alone. */
const displayed = new WeakMap<LampRig, LampPicture>();

/** What the pointer is over on a lamp: a grip that turns one joint, or the body (arms and shade). */
export interface LampHit { item_id: string; rig: LampRig; point: THREE.Vector3; grip: JointName | null; distance: number }

const wrap = (angle: number): number => Math.atan2(Math.sin(angle), Math.cos(angle));

/** The angle of a joint's value that the pointer ray asks for, or null when the ray cannot say (parallel to its plane). */
function pointer_angle(rig: LampRig, joint: JointName, ray: THREE.Ray): number | null {
    const spec = rig.model.spec;
    const local = ray.clone().applyMatrix4(new THREE.Matrix4().copy(rig.root.matrixWorld).invert());
    const joints = forward(spec, rig.pose);
    const shoulder_y = spec.shoulder_m;
    if (joint === 'yaw') {
        const point = local.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -(shoulder_y + joints.head.v)), new THREE.Vector3());
        return point === null || Math.hypot(point.x, point.z) < 0.02 ? null : Math.atan2(point.x, point.z);
    }
    const [sin, cos] = [Math.sin(rig.pose.yaw), Math.cos(rig.pose.yaw)];
    const point = local.intersectPlane(new THREE.Plane(new THREE.Vector3(cos, 0, -sin), 0), new THREE.Vector3());
    if (point === null) return null;
    const from = joint === 'shoulder' ? { u: 0, v: 0 } : joint === 'elbow' ? joints.elbow : joints.head;
    return Math.atan2(point.y - shoulder_y - from.v, point.x * sin + point.z * cos - from.u);
}

/**
 * Handling a lamp: a drag on the arms or shade moves the shade (the arms bend to reach the pointer); a drag on one of the
 * grips turns only that joint (swing, lower arm, elbow, tilt); the light is traced again as it moves.
 */
export class LampHand {
    private rig: { rig: LampRig; item_id: string; grip: JointName | null; grab: number } | null = null;
    private offset = new THREE.Vector3();
    private plane = new THREE.Plane();
    private last_trace = 0;
    private hot: LampRig | null = null;
    /** The words for what the pointer was last over. */
    public hint = LAMP_HINT;

    public constructor(private readonly workshop: () => string = () => 'default') {}

    public get is_busy(): boolean { return this.rig !== null; }
    /** The item whose lamp is being dragged. */
    public get grabbed_id(): string | null { return this.rig?.item_id ?? null; }

    /** The lamp part the ray crosses (grips first, as they are drawn on top), with the crossing point; lights the grip under it. */
    public over(raycaster: THREE.Raycaster, groups: ReadonlyMap<string, THREE.Group>): LampHit | null {
        let best: LampHit | null = null;
        for (const [item_id, group] of groups) {
            const rig = rig_of(group);
            if (rig === null) continue;
            const grip_hit = raycaster.intersectObjects(rig.grips.filter(candidate => candidate.visible), true)[0];
            const body_hit = grip_hit === undefined ? raycaster.intersectObject(rig.arms, true).find(hit => grip_of(hit.object) === null) : undefined;
            const hit = grip_hit ?? body_hit;
            if (hit === undefined) continue;
            const grip = grip_hit === undefined ? null : grip_of(grip_hit.object);
            const better = best === null || (grip !== null && best.grip === null) || (grip === null) === (best.grip === null) && hit.distance < best.distance;
            if (better) best = { item_id, rig, point: hit.point, grip, distance: hit.distance };
        }
        this.glow(best?.rig ?? null, best?.grip ?? null);
        this.hint = best?.grip != null ? GRIP_WORDS[best.grip] : LAMP_HINT;
        return best;
    }

    private glow(rig: LampRig | null, grip: JointName | null): void {
        if (this.hot !== null && this.hot !== rig) glow_grip(this.hot, null);
        if (rig !== null) glow_grip(rig, grip);
        this.hot = rig;
    }

    /** Starts a drag when the ray is on a lamp; true when it did. */
    public press(raycaster: THREE.Raycaster, groups: ReadonlyMap<string, THREE.Group>, camera: THREE.Camera): boolean {
        const hit = this.over(raycaster, groups);
        if (hit === null) return false;
        const pivot = hit.rig.head.getWorldPosition(new THREE.Vector3());
        const forward_dir = camera.getWorldDirection(new THREE.Vector3());
        forward_dir.y = 0;
        if (forward_dir.lengthSq() < 1e-6) forward_dir.set(0, 0, -1);
        this.plane.setFromNormalAndCoplanarPoint(forward_dir.normalize(), pivot);
        this.offset.copy(pivot).sub(hit.point);
        // A grip remembers where on its joint the pointer took hold, so the joint does not jump to the pointer.
        const start = hit.grip === null ? null : pointer_angle(hit.rig, hit.grip, raycaster.ray);
        const grab = hit.grip === null || start === null ? 0 : wrap(hit.rig.pose[hit.grip] - start);
        this.rig = { rig: hit.rig, item_id: hit.item_id, grip: hit.grip, grab };
        return true;
    }

    /** Follows the pointer; returns the lamp when it may have changed. */
    public move(ray: THREE.Ray, is_aiming: boolean): LampRig | null {
        if (this.rig === null) return null;
        const { rig, grip, grab } = this.rig;
        const spec = rig.model.spec;
        if (grip !== null) {
            const angle = pointer_angle(rig, grip, ray);
            if (angle === null) return null;
            apply_pose(rig, turn_joint(spec, rig.pose, grip, wrap(angle + grab)));
            return rig;
        }
        rig.root.updateWorldMatrix(true, false);
        const shoulder: [number, number, number] = [0, spec.shoulder_m, 0];
        if (is_aiming) {
            // The desk's height at the lamp's foot; the shade turns to face where the pointer crosses it.
            const foot = rig.root.getWorldPosition(new THREE.Vector3());
            const point = ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -foot.y), new THREE.Vector3());
            if (point === null) return null;
            const local = rig.root.worldToLocal(point);
            apply_pose(rig, aim_at(spec, shoulder, rig.pose, [local.x, local.y, local.z]));
            return rig;
        }
        const point = ray.intersectPlane(this.plane, new THREE.Vector3());
        if (point === null) return null;
        const local = rig.root.worldToLocal(point.add(this.offset));
        apply_pose(rig, solve_world(spec, shoulder, [local.x, local.y, local.z], rig.pose));
        return rig;
    }

    /** Ends a drag and keeps the pose; returns the lamp that was dragged. */
    public release(): LampRig | null {
        if (this.rig === null) return null;
        const { rig, item_id } = this.rig;
        this.rig = null;
        save_pose(this.workshop(), item_id, rig.pose);
        return rig;
    }

    public abort(): void { this.rig = null; }

    /** Whether enough time has passed to trace again while dragging (the trace is the costly part). */
    public is_trace_due(now: number): boolean {
        if (now - this.last_trace < 80) return false;
        this.last_trace = now;
        return true;
    }
}

/** Boxes of what stands on the desk, for shadows: every item but the lamp itself, ignoring name tags. */
function occluder_boxes(groups: ReadonlyMap<string, THREE.Group>, except: THREE.Object3D): THREE.Box3[] {
    const boxes: THREE.Box3[] = [];
    for (const group of groups.values()) {
        if (group === except) continue;
        const rig = rig_of(group);
        const box = new THREE.Box3();
        for (const child of rig === null ? group.children : [rig.root.getObjectByName('lamp-base') ?? rig.root]) {
            if (child.name !== 'label') box.expandByObject(child);
        }
        if (!box.isEmpty()) boxes.push(box);
    }
    return boxes;
}

/** What lets lamp light be reused and refined later: the picture cache, the idle-time queue and a redraw request. */
export interface LampLighting { cache: LampLightCache; idle: IdleWork; wake: () => void }

/** One picture size and the key of its trace. */
interface PicturePlan { nx: number; ny: number; key: string }

/**
 * Lights things from a lamp: a spot light for the items, and a traced picture of the light on the desk top
 * (rays from the bulb to every texel, stopped by boxes standing on the desk, so things throw soft shadows).
 *
 * With `lighting`, a resting lamp first shows a picture it already traced for the same pose and surroundings; otherwise
 * it shows a coarse trace at once and the fine one is traced in idle time (progressive refinement), so a room rebuild
 * never waits for the full-detail trace. Without it (tests), the fine trace runs at once as before.
 */
export function relight_lamp(item_group: THREE.Group, rig: LampRig, room: THREE.Object3D, groups: ReadonlyMap<string, THREE.Group>, frames: readonly BenchFrame[], is_resting: boolean, lighting?: LampLighting): void {
    const { bulb, axis } = lamp_source(rig);
    const cutoff = cutoff_of(rig.model);
    if (rig.light === null) {
        rig.light = new THREE.SpotLight(0xffd9a0, 2.4, 1.8, cutoff, 0.55, 1.3);
        rig.light.name = 'lamp-light';
        room.add(rig.light, rig.light.target);
    }
    rig.light.angle = Math.min(cutoff * 1.05, Math.PI / 2.2);
    rig.light.position.copy(bulb);
    rig.light.target.position.copy(bulb).addScaledVector(axis, 0.5);
    rig.light.target.updateMatrixWorld();
    const foot = rig.root.getWorldPosition(new THREE.Vector3());
    const frame = frames.find(candidate => foot.x >= candidate.left_x - 0.01 && foot.x <= candidate.left_x + candidate.width + 0.01 && Math.abs(foot.z) <= candidate.depth / 2 + 0.01);
    const item_id = String((item_group.userData as { item_id?: string }).item_id ?? '');
    const key = `lamp:${item_id}`;
    if (frame === undefined || Math.abs(frame.height - foot.y) > 0.02) {
        lighting?.idle.cancel(key);
        rig.light.visible = false;
        if (rig.pool !== null) rig.pool.visible = false;
        return;
    }
    rig.light.visible = true;
    const desk: DeskRect = { x0: frame.left_x, x1: frame.left_x + frame.width, z0: -frame.depth / 2, z1: frame.depth / 2, y: frame.height };
    const source: LampSource = { bulb, axis, cutoff, radius: rig.model.source_r };
    const occluders = desk_occluders(source, desk, occluder_boxes(groups, item_group));
    const plan = (fine: boolean): PicturePlan => {
        const longest = Math.max(frame.width, frame.depth);
        const nx = fine ? Math.max(32, Math.round(RESTING_TEXELS * frame.width / longest)) : MOVING_TEXELS;
        const ny = fine ? Math.max(32, Math.round(RESTING_TEXELS * frame.depth / longest)) : MOVING_TEXELS;
        return { nx, ny, key: lamp_picture_key(source, desk, occluders, nx, ny) };
    };
    const trace = ({ nx, ny, key }: PicturePlan): LampPicture => {
        const picture = { nx, ny, pixels: warm_pixels(trace_desk(source, desk, occluders, nx, ny)) };
        lighting?.cache.set(key, picture);
        return picture;
    };
    const show = (picture: LampPicture): void => show_pool(rig, room, frame, picture);
    const fine = plan(is_resting);
    if (lighting === undefined) { show(trace(fine)); return; }
    const ready = lighting.cache.get(fine.key);
    if (ready !== undefined || !is_resting) {
        lighting.idle.cancel(key);
        show(ready ?? trace(fine));
        return;
    }
    const coarse = plan(false);
    show(lighting.cache.get(coarse.key) ?? trace(coarse));
    lighting.idle.schedule(key, () => {
        // A rebuilt room has a new lamp, which scheduled its own refinement under this key; this one is then gone.
        if (rig.pool?.parent !== room || !rig.light?.visible || groups.get(item_id) !== item_group) return;
        show(trace(fine));
        lighting.wake();
    }, 120);
}

/** Puts a traced picture on the lamp's pool of light, creating the pool the first time. */
function show_pool(rig: LampRig, room: THREE.Object3D, frame: BenchFrame, picture: LampPicture): void {
    const { nx, ny, pixels } = picture;
    if (rig.pool === null) {
        rig.pool = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false }));
        rig.pool.name = 'lamp-pool';
        rig.pool.rotation.x = -Math.PI / 2;
        rig.pool.renderOrder = 1;
        room.add(rig.pool);
    }
    const material = rig.pool.material as THREE.MeshBasicMaterial;
    const previous = displayed.get(rig);
    if (previous !== picture) {
        const map = material.map;
        if (map instanceof THREE.DataTexture && previous?.nx === nx && previous.ny === ny) {
            map.image.data = pixels;
            map.needsUpdate = true;
        } else {
            map?.dispose();
            const texture = new THREE.DataTexture(pixels, nx, ny, THREE.RGBAFormat);
            texture.magFilter = THREE.LinearFilter;
            texture.minFilter = THREE.LinearFilter;
            texture.colorSpace = THREE.SRGBColorSpace;
            texture.needsUpdate = true;
            material.map = texture;
            material.needsUpdate = true;
        }
        displayed.set(rig, picture);
    }
    rig.pool.visible = true;
    rig.pool.scale.set(frame.width, frame.depth, 1);
    rig.pool.position.set(frame.left_x + frame.width / 2, frame.height + 0.0012, 0);
}
