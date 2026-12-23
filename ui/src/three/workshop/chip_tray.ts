// External
import * as THREE from 'three';

const MOVING = 48;
const SETTLED = 512;
const SAVED = 128;
const MAX_AGE_S = 0.5;
const FALL = 9.81;
const BRISTLE_RADIUS_M = 0.025;

export interface Chip {
    x: number;
    z: number;
    angle: number;
    color: number;
}

interface Flight extends Chip {
    y: number;
    vx: number;
    vy: number;
    vz: number;
    started_ms: number;
}

/** One bounded visual chip store and draw. Coordinates in the catcher are metres. */
export class ChipTray {
    public readonly root = new THREE.Group();
    private readonly instances = new THREE.InstancedMesh(
        new THREE.BoxGeometry(0.0023, 0.0007, 0.001),
        new THREE.MeshStandardMaterial({ roughness: 0.47, metalness: 0.36 }),
        MOVING + SETTLED,
    );
    private readonly flying: Array<Flight | undefined> = Array.from({ length: MOVING });
    private readonly settled: Chip[] = [];
    private packed_settled = 0;
    private readonly transform = new THREE.Object3D();
    private readonly tint = new THREE.Color();
    private recent: number[] = [];
    private dirty = false;
    public omitted = 0;

    public constructor(private readonly half_x: number, private readonly half_z: number) {
        this.instances.count = 0;
        this.instances.frustumCulled = false;
        this.instances.raycast = () => undefined;
        this.root.name = 'milling-residue';
        this.root.add(this.instances);
    }

    /** Whether the rail's brush can clear visible material. */
    public get has_chips(): boolean { return this.settled.length > 0 || this.flying.some(Boolean); }

    /** Bind accepted volume to a repeatable, rate-limited burst. */
    public burst({ at, amount, seed, color, now, reduced, blocked }: {
        at: THREE.Vector3; amount: number; seed: string; color: number; now: number; reduced: boolean;
        blocked(x: number, z: number): boolean;
    }): void {
        if (!Number.isFinite(amount) || amount <= 0 || ![at.x, at.y, at.z].every(Number.isFinite) || at.y < 0) return;
        this.recent = this.recent.filter(time => now - time < 1000);
        const wanted = Math.min(12, Math.ceil(2 * Math.sqrt(amount)), reduced ? 3 : Infinity);
        const count = Math.min(wanted, 40 - this.recent.length);
        const random = random_from(seed);
        this.omitted += wanted - count;
        for (let i = 0; i < count; i++) {
            const angle = random() * Math.PI * 2;
            const speed = 0.10 + random() * 0.22;
            const chip = { x: at.x, y: at.y + 0.002, z: at.z, angle, color,
                vx: Math.cos(angle) * speed, vz: Math.sin(angle) * speed, vy: 0.05 + random() * 0.16, started_ms: now };
            this.recent.push(now);
            if (reduced) this.land(chip, blocked);
            else {
                const slot = this.flying.indexOf(undefined);
                if (slot < 0) this.omitted++;
                else this.flying[slot] = chip;
            }
        }
        this.dirty ||= count > 0;
    }

    /** Advance only while a fleck flies or settlement changed the instance list. */
    public step(now: number, reduced: boolean, blocked: (x: number, z: number) => boolean): { drew: boolean; settled: boolean } {
        if (!this.dirty && this.flying.every(chip => !chip)) return { drew: false, settled: false };
        let landed = false;
        for (const [slot, chip] of this.flying.entries()) {
            if (!chip) continue;
            const age = Math.max(0, (now - chip.started_ms) * 0.001);
            const ground = (chip.vy + Math.sqrt(chip.vy ** 2 + 2 * FALL * chip.y)) / FALL;
            if (reduced || age >= ground || age >= MAX_AGE_S) {
                this.flying[slot] = undefined;
                if (reduced || ground <= MAX_AGE_S) landed = this.land(chip, blocked) || landed;
            }
        }
        // Keep settled transforms at the front. Only flights and newly landed chips move in the draw buffer.
        for (let index = this.packed_settled; index < this.settled.length; index++) {
            const chip = this.settled[index]!;
            this.instance(index, chip, chip.x, 0.001, chip.z);
        }
        this.packed_settled = this.settled.length;
        let draw = this.packed_settled;
        for (const chip of this.flying) {
            if (!chip) continue;
            const age = Math.max(0, (now - chip.started_ms) * 0.001);
            this.instance(draw++, chip, chip.x + chip.vx * age, chip.y + chip.vy * age - FALL * age ** 2 / 2, chip.z + chip.vz * age);
        }
        this.instances.count = draw;
        this.instances.instanceMatrix.needsUpdate = true;
        if (this.instances.instanceColor) this.instances.instanceColor.needsUpdate = true;
        this.dirty = false;
        return { drew: true, settled: landed };
    }

    /** Discard suspended flights without creating a delayed burst on return. */
    public quiet(): void {
        this.dirty ||= this.flying.some(Boolean);
        this.flying.fill(undefined);
        this.recent = [];
    }

    /** Intersect the actual catcher, including its current bed transform. */
    public point(ray: THREE.Ray): THREE.Vector3 | null {
        this.root.updateWorldMatrix(true, false);
        const local = ray.clone().applyMatrix4(this.root.matrixWorld.clone().invert());
        const point = local.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), 0), new THREE.Vector3());
        return point && this.inside(point.x, point.z) ? point : null;
    }

    /** Clear chips within one brush radius of the segment, or the whole catcher on keyboard activation. */
    public sweep(from: THREE.Vector3 | null, to: THREE.Vector3 | null): boolean {
        const before = this.settled.length;
        if (to === null) this.settled.length = 0;
        else {
            const a = from ?? to;
            for (let index = this.settled.length - 1; index >= 0; index--) {
                const chip = this.settled[index]!;
                if (distance_squared(chip, a, to) <= BRISTLE_RADIUS_M ** 2) this.settled.splice(index, 1);
            }
        }
        const changed = before !== this.settled.length;
        if (changed) this.packed_settled = 0;
        this.dirty ||= changed;
        return changed;
    }

    /** Sample the settled history at even ranks, preserving its order. */
    public snapshot(): Chip[] {
        const count = Math.min(SAVED, this.settled.length);
        return Array.from({ length: count }, (_, i) => this.settled[Math.floor(i * this.settled.length / count)]!);
    }

    /** Restore only valid points within the current catcher. */
    public restore(saved: readonly Chip[]): void {
        for (const chip of saved.slice(0, SAVED)) {
            if (chip && Number.isFinite(chip.angle) && Number.isSafeInteger(chip.color) && chip.color >= 0
                && chip.color <= 0xffffff && this.inside(chip.x, chip.z)) this.settled.push(chip);
        }
        this.dirty = true;
    }

    /** Release the sole draw and its instance storage. */
    public dispose(): void {
        this.root.removeFromParent();
        this.instances.dispose();
        this.instances.geometry.dispose();
        this.instances.material.dispose();
    }

    /** Analytic impact on the catcher. Reject fixture and stock footprints. */
    private land(chip: Flight, blocked: (x: number, z: number) => boolean): boolean {
        const time = (chip.vy + Math.sqrt(chip.vy ** 2 + 2 * FALL * chip.y)) / FALL;
        if (time > MAX_AGE_S) return false;
        const x = chip.x + chip.vx * time;
        const z = chip.z + chip.vz * time;
        if (!this.inside(x, z) || blocked(x, z)) return false;
        if (this.settled.length >= SETTLED) {
            this.settled.shift();
            this.packed_settled = 0;
        }
        this.settled.push({ x, z, angle: chip.angle, color: chip.color });
        return true;
    }

    /** Reject malformed saved rows as well as flights that miss the catcher. */
    private inside(x: number, z: number): boolean {
        return Math.abs(x) <= this.half_x && Math.abs(z) <= this.half_z && Number.isFinite(x) && Number.isFinite(z);
    }

    /** Pack the occupied records into a single draw. */
    private instance(index: number, chip: Chip, x: number, y: number, z: number): void {
        this.transform.position.set(x, y, z);
        this.transform.rotation.y = chip.angle;
        this.transform.updateMatrix();
        this.instances.setMatrixAt(index, this.transform.matrix);
        this.instances.setColorAt(index, this.tint.setHex(chip.color));
    }
}

/** Squared distance to a clamped segment, including a stationary pass. */
function distance_squared(chip: Chip, from: THREE.Vector3, to: THREE.Vector3): number {
    const dx = to.x - from.x;
    const dz = to.z - from.z;
    const length_squared = dx ** 2 + dz ** 2;
    const t = length_squared === 0 ? 0 : Math.max(0, Math.min(1, ((chip.x - from.x) * dx + (chip.z - from.z) * dz) / length_squared));
    return (chip.x - from.x - t * dx) ** 2 + (chip.z - from.z - t * dz) ** 2;
}

/** Each accepted removal owns a separate repeatable sequence. */
function random_from(key: string): () => number {
    let seed = 2166136261;
    for (const char of key) seed = Math.imul(seed ^ char.charCodeAt(0), 16777619);
    return () => {
        seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
        return seed / 4294967296;
    };
}
