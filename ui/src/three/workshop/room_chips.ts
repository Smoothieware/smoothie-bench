// External
import * as THREE from 'three';

// Ours
import { bench_sound } from '../../sound';
import { read_chip_residue, save_chip_residue } from '../../persistence/ui_preferences';
import { ChipTray } from './chip_tray';
import type { BedQuad } from './work_beds';

interface Catcher {
    tray: ChipTray;
    parent: THREE.Object3D;
    geometry: string;
    storage_key: string;
    blocked: (x: number, z: number) => boolean;
    timer: ReturnType<typeof setTimeout> | null;
    loaded: boolean;
    changed: boolean;
}

interface Removal {
    session: string;
    counter: number;
    version: number;
    tip: readonly [number, number, number] | null;
    origin: readonly [number, number, number];
    color: number;
    bounds: { min: readonly [number, number, number]; max: readonly [number, number, number] };
}

interface ChipHost {
    parent(item: string): THREE.Object3D | undefined;
    bed(item: string): BedQuad | null;
    obstacles(item: string): readonly THREE.Box3[];
    workshop(): string;
    wake(): void;
    rail_changed(): void;
    reduced(): boolean;
}

/** Owns residue and removal baselines for a single workshop scene. */
export class RoomChips {
    private readonly catchers = new Map<string, Catcher>();
    private readonly readings = new Map<string, Removal>();
    private brush: { item: string; last: THREE.Vector3 | null } | null = null;
    private last_brush = -Infinity;

    public constructor(private readonly host: ChipHost) {}

    /** Use one baseline per source identity, including workpiece and epoch. */
    public observe(item: string, reading: Removal, focused: boolean): void {
        const previous = this.readings.get(item);
        if (previous?.session === reading.session && previous.version > reading.version) return;
        this.readings.set(item, reading);
        const first = !previous || previous.session !== reading.session;
        const catcher = this.catcher(item);
        if (!catcher || first || !focused || !reading.tip || globalThis.document?.hidden || reading.version <= previous.version) return;
        const delta = reading.counter - previous.counter;
        if (!(delta > 0) || !Number.isFinite(delta)) return;
        const fixtures = this.host.obstacles(item);
        const point = new THREE.Vector3();
        const { bounds, origin } = reading;
        catcher.blocked = (x, z) => {
            point.set(x, 0, z).applyMatrix4(catcher.tray.root.matrix);
            if (point.x >= bounds.min[0] + origin[0] && point.x <= bounds.max[0] + origin[0]
                && point.y >= bounds.min[1] + origin[1] && point.y <= bounds.max[1] + origin[1]) return true;
            point.set(x, 0, z).applyMatrix4(catcher.tray.root.matrixWorld);
            return fixtures.some(box => point.x >= box.min.x && point.x <= box.max.x && point.z >= box.min.z && point.z <= box.max.z);
        };
        const local = new THREE.Vector3(
            reading.tip[0] + reading.origin[0], reading.tip[1] + reading.origin[1], reading.tip[2] + reading.origin[2],
        );
        const drop = catcher.tray.root.worldToLocal(catcher.parent.localToWorld(local));
        const empty = !catcher.tray.has_chips;
        catcher.tray.burst({
            at: drop, amount: delta, seed: JSON.stringify([item, reading.session, reading.version]), color: reading.color,
            now: performance.now(), reduced: this.host.reduced(), blocked: catcher.blocked,
        });
        if (empty && catcher.tray.has_chips) this.host.rail_changed();
        if (this.host.reduced() && catcher.tray.has_chips) this.defer_save(catcher);
        this.host.wake();
    }

    /** Update only while occupied instances change. */
    public step(now: number): boolean {
        let moving = false;
        for (const catcher of this.catchers.values()) {
            const changed = catcher.tray.step(now, this.host.reduced(), catcher.blocked);
            if (changed.settled) this.defer_save(catcher);
            moving ||= changed.drew;
        }
        return moving;
    }

    /** Whether residue is visible on the machine. */
    public has(item: string): boolean { return this.catcher(item)?.tray.has_chips ?? false; }

    /** Disconnect retires old telemetry and flights without discarding settled residue. */
    public forget_reading(item: string): void {
        this.readings.delete(item);
        this.catchers.get(item)?.tray.quiet();
    }

    /** Tab hide discards queued flights and forces a quiet baseline on return. */
    public quiet(): void {
        this.readings.clear();
        this.brush = null;
        for (const catcher of this.catchers.values()) catcher.tray.quiet();
    }

    /** Release removed machines and their per-item residue. */
    public keep(keep: (id: string) => boolean): void {
        for (const [id, catcher] of this.catchers) {
            if (keep(id)) continue;
            this.finish(catcher);
            void save_chip_residue(catcher.storage_key, null);
            this.catchers.delete(id);
            this.readings.delete(id);
        }
    }

    /** Start a brush stroke at the bed and keep subsequent samples on the same catcher. */
    public press(item: string, ray: THREE.Ray): boolean {
        const catcher = this.catcher(item);
        if (!catcher || !catcher.tray.point(ray)) return false;
        this.brush = { item, last: null };
        return this.drag(ray);
    }

    /** A pointer outside the catcher breaks the swept segment. */
    public drag(ray: THREE.Ray): boolean {
        const brush = this.brush;
        if (!brush) return false;
        const catcher = this.catchers.get(brush.item);
        const point = catcher?.tray.point(ray) ?? null;
        if (point && catcher?.tray.sweep(brush.last, point)) { catcher.changed = true; this.cleared(); }
        brush.last = point;
        return true;
    }

    /** A completed stroke persists immediately. */
    public release(): boolean {
        const brush = this.brush;
        this.brush = null;
        if (!brush) return false;
        const catcher = this.catchers.get(brush.item);
        if (catcher) this.persist(catcher);
        return true;
    }

    /** Keyboard activation clears the same decorative buffer as a brush stroke. */
    public clear(item: string): void {
        const catcher = this.catchers.get(item);
        if (!catcher || !catcher.tray.sweep(null, null)) return;
        catcher.changed = true;
        this.cleared();
        this.persist(catcher);
    }

    /** Flush settled chips and stop callbacks before the host scene disposes its meshes. */
    public dispose(): void {
        this.release();
        for (const catcher of this.catchers.values()) this.finish(catcher);
        this.catchers.clear();
        this.readings.clear();
    }

    /** Attach a metre-coordinate catcher as a child of the machine's moving millimetre frame. */
    private catcher(item: string): Catcher | null {
        const parent = this.host.parent(item);
        const bed = this.host.bed(item);
        if (!parent || !bed || !parent.parent) return null;
        const geometry = JSON.stringify([bed.half_x_m, bed.half_z_m]);
        const old = this.catchers.get(item);
        if (old?.parent === parent && old.geometry === geometry) return old;
        if (old) this.finish(old);
        const storage_key = JSON.stringify([this.host.workshop(), item, 'chip_residue']);
        const tray = new ChipTray(bed.half_x_m, bed.half_z_m);
        tray.root.position.set(bed.x, bed.y, bed.z);
        tray.root.rotation.y = bed.turn;
        parent.attach(tray.root);
        const made: Catcher = { tray, storage_key, parent, geometry, blocked: () => false, timer: null, loaded: false, changed: false };
        this.catchers.set(item, made);
        void read_chip_residue(storage_key).then(saved => {
            if (this.catchers.get(item) !== made || made.changed) return;
            made.loaded = true;
            if (saved?.geometry !== geometry) {
                if (saved) void save_chip_residue(storage_key, null);
                return;
            }
            tray.restore(saved.chips);
            this.host.rail_changed();
            this.host.wake();
        });
        return made;
    }

    /** A brush sound can repeat only when the stroke actually clears chips. */
    private cleared(): void {
        const now = performance.now();
        if (now - this.last_brush >= 250) {
            this.last_brush = now;
            bench_sound.play('chip_brush');
        }
        this.host.wake();
    }

    /** Coalesce settled residue into one save after two seconds quiet. */
    private defer_save(catcher: Catcher): void {
        catcher.changed = true;
        if (catcher.timer !== null) clearTimeout(catcher.timer);
        catcher.timer = setTimeout(() => this.persist(catcher), 2000);
    }

    /** Save exactly what remains, including an empty catcher. */
    private persist(catcher: Catcher): void {
        if (catcher.timer !== null) clearTimeout(catcher.timer);
        catcher.timer = null;
        if (catcher.loaded || catcher.changed) {
            void save_chip_residue(catcher.storage_key, { geometry: catcher.geometry, chips: catcher.tray.snapshot() });
        }
    }

    /** Stop a catcher's callback before freeing its mesh. */
    private finish(catcher: Catcher): void {
        this.persist(catcher);
        catcher.tray.dispose();
    }
}
