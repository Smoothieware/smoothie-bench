// External
import * as THREE from 'three';

/** One running animation: `at` goes from 0 to 1; returns nothing. */
interface Tween { start: number; ms: number; at: (t: number) => void }
export type LandingProfile = 'metal_contact' | 'wood_contact' | 'parcel_contact';

const LANDINGS = {
    metal_contact: { ms: 75, height: 0.001, compression: 0 },
    wood_contact: { ms: 100, height: 0.002, compression: 0 },
    parcel_contact: { ms: 120, height: 0, compression: 0.02 },
} satisfies Record<LandingProfile, { ms: number; height: number; compression: number }>;

/** Falling with two shrinking bounces: 1 at the start, 0 at rest. */
export function bounce_height(t: number): number {
    if (t >= 1) return 0;
    if (t < 0.5) return 1 - (t / 0.5) ** 2;
    if (t < 0.8) { const k = (t - 0.5) / 0.15 - 1; return 0.18 * (1 - k * k); }
    const k = (t - 0.8) / 0.1 - 1;
    return 0.05 * (1 - k * k);
}

/** The squash after a landing: scale of height and width for time `t` in 0..1, volume kept roughly the same. */
export function squash(t: number, strength: number): { y: number; xz: number } {
    const wave = Math.sin(t * Math.PI * 3) * (1 - t) ** 2 * strength;
    return { y: 1 - wave, xz: 1 + wave / 2 };
}

const DUST_COUNT = 14;

/**
 * The physical feel of the room: things fall in and bounce, squash when set down, throw dust, and press like buttons.
 * Purely visual: positions the server knows are always where an animation ends.
 */
export class Juice {
    private tweens: Tween[] = [];
    private readonly drops = new Map<THREE.Object3D, { tween: Tween; rest: number }>();
    private readonly puffs = new Set<THREE.Points>();
    private readonly landings = new Map<THREE.Object3D, { parent: THREE.Object3D; profile: LandingProfile; at: number }>();
    private reduced = false;

    public get is_reduced_motion(): boolean { return this.reduced; }

    /** Settle current presentation transforms and retire any decorative dust. */
    public set is_reduced_motion(value: boolean) {
        this.reduced = value;
        if (!value) return;
        for (const tween of this.tweens) tween.at(1);
        this.dispose();
    }

    public constructor(private readonly scene: THREE.Scene, private readonly clock: () => number = () => performance.now()) {}

    /** Advances every animation; true while any is running. */
    public step(): boolean {
        const now = this.clock();
        for (const [body, landing] of this.landings) {
            if (body.parent !== landing.parent || now >= landing.at + LANDINGS[landing.profile].ms) this.landings.delete(body);
        }
        if (this.tweens.length === 0) return this.landings.size > 0;
        const running: Tween[] = [];
        for (const tween of this.tweens) {
            const t = Math.min(1, Math.max(0, (now - tween.start) / tween.ms));
            tween.at(t);
            if (t < 1) running.push(tween);
        }
        this.tweens = running;
        return true;
    }

    /** Start a brief presentation movement at an accepted landing. */
    public land(body: THREE.Object3D, profile: LandingProfile): void {
        if (!this.reduced && body.parent) this.landings.set(body, { parent: body.parent, profile, at: this.clock() });
    }

    /** Apply rebounds only during rendering, then restore the matrices used for picking and placement. */
    public draw(render: () => void): void {
        if (this.landings.size === 0) { render(); return; }
        const now = this.clock();
        const restore: { body: THREE.Object3D; y: number; sy: number }[] = [];
        for (const [body, landing] of this.landings) {
            if (body.parent !== landing.parent) continue;
            const profile = LANDINGS[landing.profile];
            const t = Math.min(1, (now - landing.at) / profile.ms);
            const response = Math.sin(Math.PI * t);
            restore.push({ body, y: body.position.y, sy: body.scale.y });
            body.position.y += response * profile.height;
            body.scale.y *= 1 - response * profile.compression;
        }
        try { render(); } finally {
            for (const { body, y, sy } of restore) {
                body.position.y = y;
                body.scale.y = sy;
                body.updateWorldMatrix(true, true);
            }
        }
    }

    private run(ms: number, at: (t: number) => void, delay = 0): Tween | null {
        if (this.is_reduced_motion) return null;
        const tween = { start: this.clock() + delay, ms, at };
        this.tweens.push(tween);
        return tween;
    }

    /** Lets a thing that just appeared fall from above and bounce where it belongs. */
    public drop_in(group: THREE.Object3D, delay = 0, height = 0.45): void {
        if (this.is_reduced_motion) return;
        const rest = group.position.y;
        group.position.y = rest + height;
        let has_landed = false;
        const tween = this.run(700, t => {
            group.position.y = rest + bounce_height(t) * height;
            if (!has_landed && t >= 0.5) { has_landed = true; this.dust(new THREE.Vector3(group.position.x, rest, group.position.z)); }
        }, delay);
        if (tween !== null) this.drops.set(group, { tween, rest });
    }

    /** Ends a thing's fall at once, leaving it at rest: something else is about to move it. */
    public cancel_drop(group: THREE.Object3D): void {
        const drop = this.drops.get(group);
        if (drop === undefined) return;
        this.drops.delete(group);
        if (!this.tweens.includes(drop.tween)) return;
        this.tweens = this.tweens.filter(tween => tween !== drop.tween);
        group.position.y = drop.rest;
    }

    /** A wobble of the shape as something is set down or picked up. */
    public squash(group: THREE.Object3D, strength = 0.18): void {
        this.run(380, t => { const s = squash(t, strength); group.scale.set(s.xz, s.y, s.xz); });
    }

    /** A button or lever going in and coming back along one local axis. */
    public press(part: THREE.Object3D, axis: 'y' | 'z', depth: number): void {
        const rest = part.position[axis];
        this.run(260, t => { part.position[axis] = rest - Math.sin(Math.min(1, t) * Math.PI) * depth; });
    }

    /** A jump in an arc to another place, facing the way it goes. */
    public hop(body: THREE.Object3D, to: THREE.Vector3): void {
        if (this.is_reduced_motion) { body.position.copy(to); return; }
        const from = body.position.clone();
        body.rotation.y = Math.atan2(from.z - to.z, to.x - from.x);
        this.run(650, t => {
            body.position.lerpVectors(from, to, t);
            body.position.y += Math.sin(t * Math.PI) * 0.3;
            if (t >= 1) body.rotation.y = 0;
        });
    }

    /** A small cloud that spreads and fades. */
    public dust(at: THREE.Vector3, color = 0xcfc2a6, spread = 0.16): void {
        if (this.is_reduced_motion) return;
        const positions = new Float32Array(DUST_COUNT * 3);
        const geometry = new THREE.BufferGeometry();
        geometry.setAttribute('position', new THREE.BufferAttribute(positions, 3));
        const material = new THREE.PointsMaterial({ color, size: 0.022, transparent: true, depthWrite: false });
        const points = new THREE.Points(geometry, material);
        points.position.copy(at);
        points.raycast = () => undefined;
        this.scene.add(points);
        this.puffs.add(points);
        this.run(550, t => {
            const out = 1 - (1 - t) ** 3;
            for (let i = 0; i < DUST_COUNT; i += 1) {
                const angle = (i / DUST_COUNT) * Math.PI * 2;
                const reach = spread * (0.6 + (i % 3) * 0.25) * out;
                positions.set([Math.cos(angle) * reach, 0.02 + Math.sin(t * Math.PI) * 0.05 * (i % 4) / 3, Math.sin(angle) * reach], i * 3);
            }
            geometry.attributes.position!.needsUpdate = true;
            material.opacity = 1 - t;
            if (t >= 1) { this.scene.remove(points); this.puffs.delete(points); geometry.dispose(); material.dispose(); }
        });
    }

    public dispose(): void {
        this.tweens = [];
        this.drops.clear();
        this.landings.clear();
        for (const points of this.puffs) { this.scene.remove(points); points.geometry.dispose(); (points.material as THREE.Material).dispose(); }
        this.puffs.clear();
    }
}
