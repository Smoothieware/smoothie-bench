// External
import * as THREE from 'three';

// Ours
import { auto_pose, inset_shift, TOOL_FIELD_HALF_M, type Insets } from './auto_camera';
import { ToolTracking } from './tool_tracking';
import { machine_key, type MachineBookmark, type DexieUiPreferences } from '../../persistence/ui_preferences';
import { blend, orbit_of, type CameraPose } from './camera_levels';
import { machine_pose, MACHINE_PITCH_RAD } from './machine_view';
import type { MachineStage } from './machine_stage';
import type { RoomCamera } from './room_camera';

export type ViewStorage = Pick<DexieUiPreferences, 'read_machine_view' | 'save_machine_view'>;
interface Subject { workshop: string; item: string; definition: string; bench: string }
interface Orbit { yaw: number; pitch: number; ratio: number; pivot: THREE.Vector3 | null }
interface Flight { from: CameraPose; goal: CameraPose; start: number; duration: number; serial: number; cross: boolean }
export interface MachineFit {
    pose: CameraPose;
    distance: number;
    right: THREE.Vector3;
    up: THREE.Vector3;
    diagonal: number;
    width: number;
    height: number;
    revision: number;
}

/** All explicit points live in the assembly frame, never in the moving stock frame. */
export function local_point(root: THREE.Matrix4, point: THREE.Vector3): THREE.Vector3 | null {
    if (!root.determinant()) return null;
    const local = point.clone().applyMatrix4(root.clone().invert());
    return local.toArray().every(Number.isFinite) ? local : null;
}

/** Eye distance in room metres for a 2 mm field. */
export function closest(fov: number): number { return 0.001 / Math.tan(fov * Math.PI / 360); }

/** Resolve the fit centre or an explicit local pivot with no further offsets. */
export function compose_machine_pose(fit: MachineFit, orbit: Orbit, root: THREE.Matrix4): CameraPose {
    const centre = new THREE.Vector3().copy(fit.pose.target);
    const target = orbit.pivot?.clone().applyMatrix4(root) ?? centre;
    const eye = new THREE.Vector3().copy(fit.pose.eye).sub(centre).multiplyScalar(orbit.ratio).add(target);
    return { eye, target };
}

/** Keep the saved horizontal angle relative to the machine front. */
function wrap(yaw: number): number { return Math.atan2(Math.sin(yaw), Math.cos(yaw)); }
/** Avoid the poles where the horizontal orbit becomes undefined. */
function elevation(pitch: number): number { return THREE.MathUtils.clamp(pitch, -Math.PI / 12, 85 * Math.PI / 180); }
/** New visits always start clean, even when storage is unavailable. */
function front(): Orbit { return { yaw: 0, pitch: MACHINE_PITCH_RAD, ratio: 1, pivot: null }; }

/** Validate after the model is assembled. IndexedDB rows can be stale or malformed. */
export function restored(row: MachineBookmark, subject: Subject, stage: MachineStage): Orbit | null {
    if (row.schema !== 1 || row.item !== subject.item || row.workshop !== subject.workshop || row.definition !== subject.definition
        || !Array.isArray(row.pivot) || row.pivot.length !== 3 || ![...row.pivot, row.diagonal, row.yaw, row.pitch, row.ratio].every(Number.isFinite)
        || row.diagonal <= 0 || row.ratio <= 0 || Math.abs(stage.diagonal / row.diagonal - 1) > 0.100000001
        || (row.pivot_kind !== 'fit' && row.pivot_kind !== 'explicit')) return null;
    const point = new THREE.Vector3().fromArray(row.pivot);
    if (!stage.bounds.clone().expandByScalar(stage.diagonal / 2).containsPoint(point)) return null;
    return { yaw: wrap(row.yaw), pitch: elevation(row.pitch), ratio: row.ratio, pivot: row.pivot_kind === 'fit' ? null : point };
}

interface Host {
    eye: RoomCamera;
    stage: MachineStage;
    storage?: ViewStorage;
    centre_hit?: () => THREE.Vector3 | undefined;
    note?: (text: string) => void;
    wake: () => void;
    now: () => number;
    /** What the auto camera keeps in view (null: nothing yet), and what covers the canvas. */
    frame?: (item: string) => THREE.Vector3[] | null;
    insets?: () => Insets;
}

/** One visit owns the orbit, a single interruptible flight and the last manual inspection. */
export class MachineNavigation {
    private readonly cache = new Map<string, MachineBookmark | null>();
    private readonly loading = new Set<string>();
    private subject: Subject | null = null;
    private key = '';
    private orbit = front();
    private before: Orbit | null = null;
    private flight: Flight | null = null;
    private fit: MachineFit | null = null;
    private ready = false;
    private dirty = false;
    private touched = false;
    private wheel_timer?: ReturnType<typeof setTimeout>;
    public serial = 0;
    public readonly tracking: ToolTracking;
    private moving_focus?: () => THREE.Vector3;
    public ring_start = -Infinity;
    private binding = '';
    private last_frame = 0;
    public following = false;
    private auto_wanted = true;
    /** A manual pan, zoom or inspection holds the auto camera off until the player asks again or re-enters. */
    private auto_suspended = false;
    private auto_moving = false;
    /** The closer distance ratio that following eases to, when it was started from the auto camera. */
    private follow_ratio: number | null = null;

    /** Whether the auto camera is what currently frames this view. */
    public get auto(): boolean { return this.auto_wanted && !this.auto_suspended && !this.following; }

    /** Apply the saved choice, or the toolbar's. */
    public set_auto(wanted: boolean): void {
        if (wanted && this.following) this.interrupt();
        this.auto_wanted = wanted;
        this.auto_suspended = false;
        this.auto_moving = true;
        this.host.wake();
    }

    /** The toolbar button: returns the choice to remember. */
    public toggle_auto(): boolean {
        this.set_auto(!this.auto);
        return this.auto_wanted;
    }

    /** The framed pose for the current angle and layout; null when auto is off or there is nothing to frame. */
    private auto_goal(): CameraPose | null {
        if (!this.auto || !this.ready || !this.fit || !this.subject) return null;
        if (!this.host.frame) return null;
        const points = this.host.frame(this.subject.item);
        const { stage, eye } = this.host;
        if (!points?.length) return compose_machine_pose(this.fit, { ...this.orbit, ratio: 1, pivot: null }, stage.root);
        return auto_pose({ points, fov_deg: eye.camera.fov, width: this.fit.width, height: this.fit.height, insets: this.insets(),
            yaw_rad: stage.front_rad + this.orbit.yaw, pitch_rad: this.orbit.pitch });
    }

    private insets(): Insets { return this.host.insets?.() ?? { left: 0, top: 0 }; }

    /** Keep the manual orbit equal to what auto shows, so any gesture carries on from there. */
    private adopt(pose: CameraPose): void {
        const target = new THREE.Vector3().copy(pose.target);
        this.orbit.pivot = local_point(this.host.stage.root, target);
        this.orbit.ratio = target.distanceTo(new THREE.Vector3().copy(pose.eye)) / this.fit!.distance;
    }

    /** Ease after a moving table or a growing part; small changes are ignored so the view can rest. */
    private settle(): boolean {
        const goal = this.auto_goal();
        const now = this.host.now();
        const dt = THREE.MathUtils.clamp((now - this.last_frame) / 1000, 0, 0.05);
        this.last_frame = now;
        if (!goal) return false;
        const shown = this.host.eye.displayed();
        const eye = new THREE.Vector3().copy(shown.eye), target = new THREE.Vector3().copy(shown.target);
        const to_eye = new THREE.Vector3().copy(goal.eye), to_target = new THREE.Vector3().copy(goal.target);
        const error = Math.max(eye.distanceTo(to_eye), target.distanceTo(to_target)) / to_eye.distanceTo(to_target);
        if (error < (this.auto_moving ? 0.001 : 0.012)) { this.auto_moving = false; return false; }
        this.auto_moving = true;
        const k = this.host.eye.is_reduced_motion ? 1 : 1 - Math.exp(-dt / 0.18);
        const pose = { eye: eye.lerp(to_eye, k), target: target.lerp(to_target, k) };
        this.adopt(pose);
        this.host.eye.machine(pose, this.orbit.ratio);
        return true;
    }

    /** Read availability from the same observation that supplies the machine. */
    public get follow_problem(): string | null {
        if (this.following && this.subject && this.tracking.suspended(this.subject.item, this.binding)) return null;
        const sample = this.tracking.read(this.subject?.item ?? '');
        return typeof sample === 'string' ? sample : null;
    }

    /** Begin at the displayed angle and distance, leaving the last manual bookmark intact. */
    public toggle_follow(): void {
        if (!this.fit || !this.subject) return;
        if (this.following) { this.back(); return; }
        const sample = this.tracking.read(this.subject.item);
        if (typeof sample === 'string') { this.host.note?.(sample); return; }
        this.flush();
        const was_auto = this.auto && this.auto_goal() !== null;
        this.interrupt();
        const { camera } = this.host.eye;
        const close = TOOL_FIELD_HALF_M / Math.tan(camera.fov * Math.PI / 360) / Math.min(1, this.fit.width / this.fit.height);
        this.follow_ratio = was_auto ? Math.min(this.orbit.ratio, this.limit(close)) : null;
        this.auto_suspended = false;
        this.binding = sample.identity;
        this.last_frame = this.host.now();
        this.following = true;
        this.host.wake();
    }

    /** Dead band and exponential easing operate in the uncovered rectangle. */
    private track(): boolean {
        if (!this.fit || !this.subject) return false;
        if (this.tracking.suspended(this.subject.item, this.binding)) return false;
        const sample = this.tracking.read(this.subject.item);
        const reason = typeof sample === 'string' ? sample : sample.identity !== this.binding ? 'Tool or simulation changed' : null;
        if (reason || typeof sample === 'string') {
            this.interrupt();
            this.host.note?.('Tool follow stopped — ' + reason);
            return true;
        }
        const { eye, stage } = this.host;
        const now = this.host.now();
        const dt = THREE.MathUtils.clamp((now - this.last_frame) / 1000, 0, 0.05);
        this.last_frame = now;
        const tip = sample.position();
        if (!tip.toArray().every(Number.isFinite)) {
            this.tracking.drop(this.subject.item, 'Invalid tool position');
            this.interrupt();
            this.host.note?.('Tool follow stopped — Invalid tool position');
            return true;
        }
        const projected = tip.clone().project(eye.camera);
        const insets = this.insets();
        const x = ((projected.x + 1) * (this.fit.width + eye.covered_px) / this.fit.width - 1);
        const offset = Math.max(Math.abs(x - insets.left / this.fit.width), Math.abs(projected.y + insets.top / this.fit.height));
        const outside = !Number.isFinite(offset) || offset > 1 || Math.abs(projected.z) > 1;
        const ease = eye.is_reduced_motion ? 1 : 1 - Math.exp(-dt / 0.09);
        const zooming = this.follow_ratio !== null && Math.abs(this.orbit.ratio - this.follow_ratio) > this.follow_ratio * 0.002;
        if (zooming) this.orbit.ratio = THREE.MathUtils.lerp(this.orbit.ratio, this.follow_ratio!, ease);
        if (!zooming && (sample.paused || (!outside && !eye.is_reduced_motion && offset <= 0.04))) return false;
        const target = new THREE.Vector3().copy(eye.displayed().target);
        const right = new THREE.Vector3(1, 0, 0).applyQuaternion(eye.camera.quaternion);
        const up = new THREE.Vector3(0, 1, 0).applyQuaternion(eye.camera.quaternion);
        const wanted = tip.clone().add(inset_shift({ insets, distance: this.fit.distance * this.orbit.ratio, fov_deg: eye.camera.fov, height: this.fit.height, right, up }));
        if (!zooming && target.distanceToSquared(wanted) < 1e-20) return false;
        target.lerp(wanted, outside ? 1 : ease);
        this.orbit.pivot = local_point(stage.root, target);
        this.apply();
        return true;
    }
    public get mode(): 'detail' | 'free' | 'follow' { return this.following ? 'follow' : this.before ? 'detail' : 'free'; }
    public get active(): boolean { return !!this.subject; }

    /** Use a scene clock so tests can interrupt at exact instants. */
    public constructor(private readonly host: Host) { this.tracking = new ToolTracking(host.now); }

    /** Warm the cache without allowing an earlier visit to reclaim the camera. */
    public preload(workshop: string, item: string): void {
        const key = machine_key(workshop, item);
        if (!this.host.storage || this.cache.has(key)) return;
        this.cache.set(key, null);
        this.loading.add(key);
        const serial = this.serial;
        void this.host.storage.read_machine_view(key).then(row => {
            if (!this.loading.delete(key) || !row || this.cache.get(key) || (this.key === key && this.touched)) return;
            this.cache.set(key, row);
            if (this.key === key && this.ready && (serial === this.serial || serial + 1 === this.serial) && this.restore()) this.correct();
        }).catch(() => { this.loading.delete(key); });
    }

    /** Capture the displayed pose before any new fit is applied. */
    public enter(subject: Subject, previous?: string): void {
        this.subject = subject;
        this.key = machine_key(subject.workshop, subject.item);
        this.orbit = front();
        this.ready = this.touched = this.dirty = this.auto_suspended = false;
        this.start(320, previous !== undefined && previous !== subject.bench);
        this.preload(subject.workshop, subject.item);
    }

    /** Invalidate pending input, storage hydration and all motion on exit. */
    public leave(): void {
        if (!this.subject) return;
        this.flush();
        this.loading.delete(this.key);
        this.serial++;
        this.subject = this.flight = this.fit = this.before = null;
        this.following = false;
        this.key = '';
        this.moving_focus = undefined;
        this.ring_start = -Infinity;
        this.host.eye.end_machine();
    }

    /** Use memory only on an untouched, fully measured model. */
    private restore(): boolean {
        const row = this.cache.get(this.key);
        if (this.touched || !row || !this.subject) return false;
        const orbit = restored(row, this.subject, this.host.stage);
        if (orbit) this.orbit = orbit;
        return !!orbit;
    }

    /** Keep automatic pullback and live tracking out of the stored manual pose. */
    public flush(): void {
        clearTimeout(this.wheel_timer);
        const { stage } = this.host;
        if (!this.dirty || !this.ready || !this.fit || !this.subject || this.flight || this.following || !stage.diagonal) return;
        const { yaw, pitch } = this.orbit;
        // The auto camera's distance and aim are not the player's: keep only the angle.
        const { ratio, pivot } = this.auto && this.host.frame ? { ratio: 1, pivot: null } : this.orbit;
        const point = pivot ?? local_point(stage.root, new THREE.Vector3().copy(this.fit.pose.target));
        if (!point) return;
        const { workshop, item, definition } = this.subject;
        this.write({ schema: 1, workshop, item, definition, yaw, pitch, ratio, pivot_kind: pivot ? 'explicit' : 'fit', pivot: point.toArray(), diagonal: stage.diagonal });
    }

    /** Cache first so a failed disk write cannot lose an inspection in this room. */
    private write(row: MachineBookmark | null): void {
        this.dirty = false;
        this.loading.delete(this.key);
        this.cache.set(this.key, row);
        void this.host.storage?.save_machine_view(this.key, row).catch(() => { /* Session memory remains authoritative. */ });
    }

    /** Refit after a layout change without restarting the current flight. */
    public layout(width: number, height: number, ready: boolean): void {
        if (!this.subject || !width || !height) return;
        const old = this.fit;
        if (old && old.width === width && old.height === height && old.revision === this.host.stage.revision && ready === this.ready) return;
        const arrived = ready && !!old && (!this.ready || (old.revision !== this.host.stage.revision && Math.abs(old.diagonal - this.host.stage.diagonal) > 1e-6));
        if (ready && !this.ready) this.restore();
        this.ready = ready;
        this.measure(width, height);
        if (old && arrived && this.touched) {
            this.orbit.pivot ??= local_point(this.host.stage.root, new THREE.Vector3().copy(this.host.eye.displayed().target));
            this.orbit.ratio = this.limit(old.distance * this.orbit.ratio);
        } else if (arrived) { this.correct(); return; }
        this.orbit.ratio = this.limit(this.fit!.distance * this.orbit.ratio);
        this.apply();
        if (arrived) this.flush();
    }

    /** Ease the correction for a placeholder or late saved pose. */
    private correct(): void {
        this.start(Math.max(160, this.flight ? this.flight.start + this.flight.duration - this.host.now() : 0));
        this.measure();
        if (this.fit) this.orbit.ratio = this.limit(this.fit.distance * this.orbit.ratio);
        this.apply();
    }

    /** Reuse assembled corners for each orientation or free aspect. */
    private measure(width = this.fit?.width, height = this.fit?.height): void {
        if (!width || !height) return;
        const { stage, eye } = this.host;
        const pose = stage.pose(eye.camera.fov, width / height, this.orbit);
        const back = new THREE.Vector3().copy(pose.eye).sub(pose.target);
        const right = new THREE.Vector3(back.z, 0, -back.x).normalize();
        this.fit = { pose, distance: back.length(), right, up: back.cross(right).normalize(), width, height, revision: stage.revision, diagonal: stage.diagonal };
    }

    /** Convert a radius to the legal manual ratio at the current aspect. */
    private limit(radius: number): number {
        return THREE.MathUtils.clamp(radius / this.fit!.distance, closest(this.host.eye.camera.fov) / this.fit!.distance, 1.4);
    }

    /** A new action replaces the previous flight. No completion timers are scheduled. */
    private start(duration: number, cross = false): void {
        this.moving_focus = undefined;
        this.ring_start = -Infinity;
        const from = this.host.eye.displayed();
        this.flight = { from, goal: from, duration, cross, start: this.host.now(), serial: ++this.serial };
        this.host.wake();
    }

    /** Publish the exact current projection, including the last frame of motion. */
    private apply(): void {
        if (!this.fit) return;
        const { eye, stage } = this.host;
        const framed = this.auto_goal();
        if (framed) this.adopt(framed);
        const goal = framed ?? compose_machine_pose(this.fit, this.orbit, stage.root);
        const flight = this.flight;
        if (flight) flight.goal = goal;
        else eye.machine(goal, this.orbit.ratio);
        if (flight) this.step();
        this.host.wake();
    }

    /** Sample the short arc and add a temporary rise between benches. */
    public step(): boolean {
        if (this.following) return this.track();
        const f = this.flight;
        if (!f) return this.settle();
        if (f.serial !== this.serial || !this.fit) return false;
        const t = this.host.eye.is_reduced_motion ? 1 : THREE.MathUtils.clamp((this.host.now() - f.start) / f.duration, 0, 1);
        if (this.moving_focus) {
            const pivot = local_point(this.host.stage.root, this.moving_focus());
            if (pivot) this.orbit.pivot = pivot;
            f.goal = compose_machine_pose(this.fit, this.orbit, this.host.stage.root);
        }
        const framed = this.auto_goal();
        if (framed) { this.adopt(framed); f.goal = framed; }
        const pose = blend(f.from, f.goal, t);
        if (f.cross && t > 0 && t < 1) {
            const a = f.from.target, b = f.goal.target;
            const rise = Math.min(0.35, 0.08 * Math.hypot(a.x - b.x, a.z - b.z)) * 4 * t * (1 - t);
            pose.target.y += rise;
            pose.eye.y += rise;
        }
        this.host.eye.machine(pose, this.orbit.ratio);
        if (t === 1) { this.flight = null; this.moving_focus = undefined; this.flush(); }
        return true;
    }

    /** Rebase an interruption on what was actually drawn, even before frame one. */
    private interrupt(): void {
        this.moving_focus = undefined;
        this.ring_start = -Infinity;
        this.touched = true;
        this.serial++;
        if (!this.flight && !this.following) return;
        this.following = false;
        this.flight = null;
        const pose = this.host.eye.displayed();
        const { yaw, pitch, distance } = orbit_of(pose);
        if (distance * Math.cos(pitch) > 1e-9) this.orbit.yaw = wrap(yaw - this.host.stage.front_rad);
        this.orbit.pitch = pitch;
        this.orbit.pivot = local_point(this.host.stage.root, new THREE.Vector3().copy(pose.target));
        this.measure();
        this.orbit.ratio = distance / this.fit!.distance;
    }

    /** Turn around a selected point or recompute the projected fit centre. */
    public drag(dx: number, dy: number): void {
        if (!this.fit) return;
        this.interrupt();
        this.orbit.yaw = wrap(this.orbit.yaw - dx * 0.008);
        this.orbit.pitch = elevation(this.orbit.pitch + dy * 0.008);
        this.measure();
        this.dirty = true;
        this.apply();
    }

    /** Differential form of the fixed aim-plane intersection, rebased at each sample. */
    public pan(dx: number, dy: number): void {
        if (!this.fit || (!dx && !dy)) return;
        this.interrupt();
        this.auto_suspended = true;
        const pixel = 2 * this.fit.distance * this.orbit.ratio * Math.tan(this.host.eye.camera.fov * Math.PI / 360) / this.fit.height;
        this.translate(this.fit.right.clone().multiplyScalar(-dx * pixel).addScaledVector(this.fit.up, dy * pixel));
    }

    /** Translate in the image plane and clamp in assembly space. */
    private translate(delta: THREE.Vector3, origin?: THREE.Vector3): void {
        const { stage, eye } = this.host;
        const point = local_point(stage.root, (origin ?? new THREE.Vector3().copy(eye.displayed().target)).add(delta));
        if (!point) return;
        const limits = stage.bounds.clone().expandByScalar(stage.diagonal / 2);
        // Interrupting an entry can start outside the new assembly. Allow a smooth return.
        if (this.orbit.pivot) limits.expandByPoint(this.orbit.pivot);
        this.orbit.pivot = limits.clampPoint(point, point);
        this.dirty = true;
        this.apply();
    }

    /** Parallel view planes differ by the radius change along the cursor ray. */
    public wheel(delta: number, mode: number, ray: THREE.Ray, hit?: THREE.Vector3): void {
        if (!this.fit) return;
        if (!this.following) { this.interrupt(); this.auto_suspended = true; }
        this.follow_ratio = null;
        const pixels = delta * (mode === 1 ? 16 : mode === 2 ? this.fit.height : 1);
        const forward = this.host.eye.camera.getWorldDirection(new THREE.Vector3());
        const depth = hit?.clone().sub(ray.origin).dot(forward);
        const use_hit = !this.following && depth !== undefined && Number.isFinite(depth) && depth > 0;
        const radius = use_hit ? depth : this.fit.distance * this.orbit.ratio;
        const desired = radius * Math.exp(0.0015 * THREE.MathUtils.clamp(pixels, -240, 240));
        this.orbit.ratio = !use_hit && this.orbit.ratio > 1.4 && desired > this.fit.distance * 1.4
            ? Math.min(radius, desired) / this.fit.distance : this.limit(desired);
        if (this.following) {
            const sample = this.tracking.read(this.subject!.item);
            if (typeof sample !== 'string' && sample.identity === this.binding) this.orbit.pivot = local_point(this.host.stage.root, sample.position());
            this.apply();
            return;
        }
        const cosine = ray.direction.dot(forward);
        const shift = new THREE.Vector3();
        if (Number.isFinite(cosine) && cosine > 1e-8) shift.copy(ray.direction).divideScalar(cosine).sub(forward).multiplyScalar(radius - this.fit.distance * this.orbit.ratio);
        this.translate(shift, use_hit ? ray.origin.clone().addScaledVector(forward, radius) : undefined);
        clearTimeout(this.wheel_timer);
        this.wheel_timer = setTimeout(() => this.flush(), 250);
    }

    /** Keyboard zoom uses the centre of the uncovered image. */
    public zoom_step(delta: number): void {
        const camera = this.host.eye.camera;
        this.wheel(delta, 0, new THREE.Ray(camera.position.clone(), camera.getWorldDirection(new THREE.Vector3())), this.host.centre_hit?.());
    }

    /** Focus the projected component, preserving the displayed direction and one return pose. */
    public detail(points: THREE.Vector3[], contact: THREE.Vector3, moving?: () => THREE.Vector3): void {
        if (!this.fit || !contact.toArray().every(Number.isFinite)) return;
        this.interrupt();
        this.before ??= { ...this.orbit };
        this.auto_suspended = true;
        const { stage, eye } = this.host;
        const { width, height } = this.fit;
        const patch = !points.length || new THREE.Box3().setFromPoints(points).getSize(new THREE.Vector3()).length() < 1e-7;
        const pose = machine_pose(points, eye.camera.fov, width / height, stage.front_rad + this.orbit.yaw, this.orbit.pitch, [], 0.7);
        this.orbit.pivot = local_point(stage.root, patch ? contact : new THREE.Vector3().copy(pose.target));
        this.orbit.ratio = this.limit(patch ? 5 * closest(eye.camera.fov) / (0.7 * Math.min(1, width / height)) : orbit_of(pose).distance);
        this.dirty = true;
        this.start(200);
        this.moving_focus = moving;
        this.ring_start = this.host.now() + 200;
        this.apply();
    }

    /** Escape unwinds tracking before a single level of inspection. */
    public back(): boolean {
        if (this.following) { this.interrupt(); return true; }
        if (!this.before) return false;
        this.orbit = this.before;
        this.before = null;
        this.auto_suspended = false;
        this.measure();
        this.dirty = true;
        this.start(200);
        this.apply();
        return true;
    }

    /** Show the whole machine and clear even a pending bookmark read. */
    public home(): void {
        if (!this.fit) return;
        this.auto_suspended = true;
        const settled = !this.flight && !this.following && !this.before && !this.orbit.pivot && this.orbit.ratio === 1
            && this.orbit.yaw === 0 && this.orbit.pitch === MACHINE_PITCH_RAD;
        if (settled && this.touched && !this.cache.get(this.key) && !this.dirty) return;
        this.touched = true;
        this.write(null);
        if (settled) return;
        this.following = false;
        this.before = null;
        this.orbit = front();
        this.measure();
        this.start(220);
        this.apply();
    }
}
