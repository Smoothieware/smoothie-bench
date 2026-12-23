import * as THREE from 'three';
import { read_work_light, save_work_light } from '../../persistence/ui_preferences';
import { lamp_picture_key } from './lamp_light_cache';
import { desk_occluders, trace_desk, warm_pixels } from './task_lamp_light';
import type { BedQuad } from './work_beds';

interface WorkLightHost {
    workshop(): string;
    group(id: string): THREE.Group | undefined;
    frame(id: string): THREE.Object3D | undefined;
    bed(id: string): BedQuad | null;
    boxes(id: string): THREE.Box3[];
    wake(): void;
}

interface Fixture {
    group: THREE.Group;
    frame: THREE.Object3D;
    lens: THREE.Mesh<THREE.BoxGeometry, THREE.MeshBasicMaterial>;
    pool: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
    bed: BedQuad;
    key: string;
    candidate: string;
    changed: number;
    job: number;
    revision: number;
    quality: 'coarse' | 'fine' | 'unshadowed' | null;
}

/** Machine lights own their lens, receiver mesh, texture and one refinement wake. */
export class WorkLights {
    private readonly fixtures = new Map<string, Fixture>();
    private readonly preferences = new Map<string, { enabled: boolean }>();
    private timer: ReturnType<typeof setTimeout> | null = null;
    private next_sample = 0;
    private workshop = '';
    private revision = 0;
    public jobs = 0;
    public on_preference: (() => void) | undefined;

    public constructor(private readonly host: WorkLightHost) {}

    public get(id: string): boolean {
        const workshop = this.host.workshop();
        const key = JSON.stringify([workshop, id, 'work_light']);
        const cached = this.preferences.get(key);
        if (cached) return cached.enabled;
        const loading = { enabled: false };
        this.preferences.set(key, loading);
        void read_work_light(key).then(enabled => {
            if (this.preferences.get(key) !== loading) return;
            loading.enabled = enabled;
            if (enabled && this.host.workshop() === workshop) {
                this.next_sample = 0;
                this.on_preference?.();
                this.host.wake();
            }
        });
        return false;
    }

    public set(id: string, enabled: boolean): void {
        const key = JSON.stringify([this.host.workshop(), id, 'work_light']);
        this.preferences.set(key, { enabled });
        void save_work_light(key, enabled);
        const fixture = this.fixtures.get(id);
        if (fixture && !enabled) this.remove(id, fixture);
        if (this.fixtures.size === 0) this.cancel_refinement();
        this.next_sample = 0;
        this.host.wake();
    }

    public step(now: number, powered: readonly string[], focus: string | null, camera: THREE.Camera, geometry_changed = true): boolean {
        if (geometry_changed) this.revision++;
        if (this.workshop !== this.host.workshop()) {
            this.clear_fixtures();
            this.workshop = this.host.workshop();
        }
        const allowed = new Set(powered);
        for (const [id, fixture] of this.fixtures) {
            if (!allowed.has(id) || this.host.group(id) !== fixture.group || this.host.frame(id) !== fixture.frame) this.remove(id, fixture);
        }
        if (this.fixtures.size && now < this.next_sample) return false;
        const visible = powered.filter(id => this.get(id));
        if (visible.length === 0) {
            this.cancel_refinement();
            return false;
        }
        this.next_sample = now + 120;
        const viewer = camera.getWorldPosition(new THREE.Vector3());
        const queue = visible.map(id => ({ id, fixture: this.fixture(id) }))
            .filter((entry): entry is { id: string; fixture: Fixture } => entry.fixture !== null)
            .map(entry => ({ ...entry, distance: entry.fixture.group.getWorldPosition(new THREE.Vector3()).distanceToSquared(viewer) }))
            .sort((a, b) => Number(b.id === focus) - Number(a.id === focus) || a.distance - b.distance || a.id.localeCompare(b.id));
        for (const { fixture } of queue.slice(2)) {
            if (fixture.quality === 'fine' || fixture.quality === 'coarse') this.drop_pool(fixture);
        }
        let changed = false;
        let due = Infinity;
        for (const [index, { id, fixture }] of queue.entries()) {
            const shadows = index < 2;
            const settled_quality = shadows ? 'fine' : 'unshadowed';
            if (fixture.revision === this.revision && fixture.quality === settled_quality) continue;
            fixture.lens.visible = true;
            const { pool, lens, bed } = fixture;
            pool.updateWorldMatrix(true, false);
            const inverse = pool.matrixWorld.clone().invert();
            const bulb = lens.getWorldPosition(new THREE.Vector3()).applyMatrix4(inverse);
            const axis = new THREE.Vector3(0, -1, 0).transformDirection(lens.matrixWorld).transformDirection(inverse);
            const source = { bulb, axis, cutoff: 0.96, radius: 0.018 };
            const desk = { x0: -bed.half_x_m, z0: -bed.half_z_m, y: 0, x1: bed.half_x_m, z1: bed.half_z_m };
            const local_boxes = shadows ? this.host.boxes(id).map(box => box.clone().applyMatrix4(inverse)) : [];
            const boxes = desk_occluders(source, desk, local_boxes);
            const candidate = lamp_picture_key(source, desk, boxes, 0, 0);
            if (candidate !== fixture.candidate) {
                fixture.changed = now;
                fixture.candidate = candidate;
            }
            const fine = shadows && now >= fixture.changed + 120;
            const longest = Math.max(bed.half_x_m, bed.half_z_m);
            const nx = fine ? Math.max(32, Math.round(256 * bed.half_x_m / longest)) : 64;
            const ny = fine ? Math.max(32, Math.round(256 * bed.half_z_m / longest)) : 64;
            const key = `${candidate}:${nx}:${ny}:${shadows}`;
            const quality = !shadows ? 'unshadowed' : fine ? 'fine' : 'coarse';
            if (shadows && !fine) due = Math.min(due, fixture.changed + 120);
            if (key === fixture.key) {
                fixture.revision = this.revision;
                fixture.quality = quality;
                continue;
            }
            if (changed || now < fixture.job + 120) {
                due = Math.min(due, Math.max(now + 16, fixture.job + 120));
                continue;
            }
            this.draw(fixture, warm_pixels(trace_desk(source, desk, boxes, nx, ny)), nx, ny);
            fixture.key = key;
            fixture.revision = this.revision;
            fixture.quality = quality;
            fixture.job = now;
            this.jobs++;
            changed = true;
        }
        this.cancel_refinement();
        this.timer = Number.isFinite(due) ? setTimeout(() => {
            this.timer = null;
            this.next_sample = 0;
            this.host.wake();
        }, Math.max(0, due - now)) : null;
        return changed;
    }

    public dispose(): void {
        this.preferences.clear();
        this.on_preference = undefined;
        this.clear_fixtures();
    }

    private clear_fixtures(): void {
        this.cancel_refinement();
        for (const [id, fixture] of this.fixtures) this.remove(id, fixture);
    }

    private cancel_refinement(): void {
        if (this.timer !== null) clearTimeout(this.timer);
        this.timer = null;
    }

    private fixture(id: string): Fixture | null {
        const previous = this.fixtures.get(id);
        if (previous) return previous;
        if (!this.get(id)) return null;
        const group = this.host.group(id), frame = this.host.frame(id), bed = this.host.bed(id);
        if (!group || !frame?.parent || !bed || Math.min(bed.half_x_m, bed.half_z_m) <= 0) return null;
        const lens = new THREE.Mesh(new THREE.BoxGeometry(0.095, 0.016, 0.022), new THREE.MeshBasicMaterial({ color: 0xffe6a4, toneMapped: false }));
        const height = Math.max(0.14, Math.min(0.48, bed.half_z_m * 1.7));
        const offset = new THREE.Vector3(0, height, bed.half_z_m * 0.55).applyAxisAngle(new THREE.Vector3(0, 1, 0), bed.turn);
        lens.position.copy(group.worldToLocal(offset.add(new THREE.Vector3(bed.x, bed.y, bed.z))));
        group.add(lens);
        const geometry = new THREE.PlaneGeometry(bed.half_x_m * 2, bed.half_z_m * 2).rotateX(-Math.PI / 2);
        const material = new THREE.MeshBasicMaterial({ transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false });
        const pool = new THREE.Mesh(geometry, material);
        pool.position.set(bed.x, bed.y + 0.002, bed.z);
        pool.rotation.y = bed.turn;
        frame.attach(pool);
        lens.raycast = pool.raycast = () => undefined;
        lens.visible = pool.visible = false;
        pool.renderOrder = 2;
        const result: Fixture = { group, frame, pool, lens, bed, key: '', candidate: '', changed: 0, job: -Infinity, revision: -1, quality: null };
        this.indicator(group, true);
        this.fixtures.set(id, result);
        return result;
    }

    private draw(fixture: Fixture, pixels: Uint8Array<ArrayBuffer>, nx: number, ny: number): void {
        const material = fixture.pool.material;
        const previous = material.map as THREE.DataTexture | null;
        if (previous?.image.width === nx && previous.image.height === ny) {
            previous.image.data = pixels;
            previous.needsUpdate = true;
        } else {
            previous?.dispose();
            material.map = new THREE.DataTexture(pixels, nx, ny, THREE.RGBAFormat);
            material.map.magFilter = THREE.LinearFilter;
            material.map.minFilter = THREE.LinearFilter;
            material.map.needsUpdate = material.needsUpdate = true;
        }
        fixture.pool.visible = true;
    }

    private drop_pool(fixture: Fixture): void {
        fixture.pool.visible = false;
        fixture.pool.material.map?.dispose();
        fixture.pool.material.map = null;
        fixture.pool.material.needsUpdate = true;
        fixture.key = '';
        fixture.quality = null;
    }

    /** Illuminate the panel key only when the physical fixture is present. */
    private indicator(group: THREE.Group, lit: boolean): void {
        group.traverse(part => {
            if ((part.userData.light_cap || part.userData.tag === 'button:light') && part instanceof THREE.Mesh && part.material instanceof THREE.MeshStandardMaterial) {
                part.material.emissive.setHex(lit ? 0xffce53 : 0);
                part.material.emissiveIntensity = lit ? .9 : 0;
            }
        });
    }

    private remove(id: string, fixture: Fixture): void {
        this.indicator(fixture.group, false);
        this.drop_pool(fixture);
        fixture.lens.visible = false;
        for (const mesh of [fixture.pool, fixture.lens]) {
            mesh.removeFromParent();
            mesh.material.dispose();
            mesh.geometry.dispose();
        }
        this.fixtures.delete(id);
    }
}
