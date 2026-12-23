// External
import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { IdleWork } from '../three/workshop/idle_work';
import type { IdleBudget } from '../three/workshop/idle_work';
import { LampLightCache, lamp_picture_key } from '../three/workshop/lamp_light_cache';
import { ModelTemplates, clone_sharing_geometry, is_templatable } from '../three/workshop/model_templates';
import { ResolutionScaler } from '../three/workshop/resolution_scaler';
import { batch_static } from '../three/workshop/static_batch';
import { desk_occluders, trace_desk } from '../three/workshop/task_lamp_light';
import { dispose_visual } from '../three/workshop/item_visual';
import { MachineDefinitionLoader } from '../workshop/machine_definitions';
import type { MachineDefinitionStore } from '../persistence/machine_definition_store';
import type { ServiceResult } from '../services/result';

/** A tiny model: one box mesh with its own material. */
function tiny_model(): THREE.Group {
    const group = new THREE.Group();
    group.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial({ color: 0x336699 })));
    return group;
}

describe('workshop lamp light: culling and cache', () => {
    const desk = { x0: -0.5, x1: 0.5, z0: -0.5, z1: 0.5, y: 0 };
    const source = { bulb: new THREE.Vector3(0, 0.4, 0), axis: new THREE.Vector3(0, -1, 0), cutoff: 0.75, radius: 0.02 };
    const wall = new THREE.Box3(new THREE.Vector3(-0.05, 0, -0.05), new THREE.Vector3(0.05, 0.3, 0.05));
    const far = new THREE.Box3(new THREE.Vector3(3, 0, 3), new THREE.Vector3(4, 2, 4));

    it('keeps only boxes that can shade the desk, so far boxes change nothing', () => {
        expect(desk_occluders(source, desk, [wall, far])).toEqual([wall]);
        expect(trace_desk(source, desk, [wall, far], 30, 30)).toEqual(trace_desk(source, desk, [wall], 30, 30));
    });
    it('keys a picture by everything it depends on', () => {
        const a = lamp_picture_key(source, desk, [wall], 30, 30);
        expect(lamp_picture_key(source, desk, [wall], 30, 30)).toBe(a);
        expect(lamp_picture_key(source, desk, [], 30, 30)).not.toBe(a);
        expect(lamp_picture_key({ ...source, bulb: new THREE.Vector3(0.01, 0.4, 0) }, desk, [wall], 30, 30)).not.toBe(a);
        expect(lamp_picture_key(source, desk, [wall], 31, 30)).not.toBe(a);
    });
    it('drops the least recently used picture past its capacity', () => {
        const cache = new LampLightCache();
        const picture = { nx: 1, ny: 1, pixels: new Uint8Array(4) };
        for (let i = 0; i < 33; i++) {
            cache.set(`k${i}`, picture);
            if (i === 10) expect(cache.get('k0')).toBe(picture); // k0 becomes recent, k1 is now the oldest.
        }
        expect(cache.size).toBe(32);
        expect(cache.get('k0')).toBe(picture);
        expect(cache.get('k1')).toBeUndefined();
    });
});

describe('workshop idle work', () => {
    it('runs keyed jobs when idle, newest request per key, and stops when disposed', () => {
        const callbacks: ((budget: IdleBudget) => void)[] = [];
        const idle = new IdleWork(callback => callbacks.push(callback), () => undefined);
        const ran: string[] = [];
        idle.schedule('a', () => ran.push('a1'));
        idle.schedule('b', () => ran.push('b'));
        idle.schedule('a', () => ran.push('a2'));
        expect(idle.pending).toBe(2);
        callbacks.shift()!({ timeRemaining: () => 0 }); // No time left: still one job, the oldest key first.
        expect(ran).toEqual(['b']);
        callbacks.shift()!({ timeRemaining: () => 50 });
        expect(ran).toEqual(['b', 'a2']);
        idle.schedule('c', () => ran.push('c'));
        idle.dispose();
        expect(idle.pending).toBe(0);
    });
});

describe('workshop model templates', () => {
    it('builds a model once and gives copies shared geometry but their own materials', () => {
        const templates = new ModelTemplates();
        const build = vi.fn(tiny_model);
        const a = templates.copy('box', build)!;
        const b = templates.copy('box', build)!;
        expect(build).toHaveBeenCalledTimes(1);
        const [mesh_a, mesh_b] = [a.children[0] as THREE.Mesh, b.children[0] as THREE.Mesh];
        expect(mesh_a.geometry).toBe(mesh_b.geometry);
        expect(mesh_a.material).not.toBe(mesh_b.material);
        (mesh_a.material as THREE.MeshStandardMaterial).emissive.setHex(0xff0000);
        expect((mesh_b.material as THREE.MeshStandardMaterial).emissive.getHex()).toBe(0);
        // Disposing a copy keeps the template's geometry for the next copy.
        const dispose = vi.spyOn(mesh_a.geometry, 'dispose');
        dispose_visual(a);
        expect(dispose).not.toHaveBeenCalled();
    });
    it('builds models with per-copy state fresh every time', () => {
        const live = tiny_model();
        live.children[0]!.userData.indicate = (): void => undefined;
        expect(is_templatable(live)).toBe(false);
        const textured = tiny_model();
        (textured.children[0] as THREE.Mesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>).material.map = new THREE.Texture();
        expect(is_templatable(textured)).toBe(false);
        const templates = new ModelTemplates();
        const build = vi.fn(() => { const model = tiny_model(); model.userData.indicate = (): void => undefined; return model; });
        templates.copy('dial', build);
        templates.copy('dial', build);
        expect(build).toHaveBeenCalledTimes(2);
    });
    it('keeps meshes that shared a material sharing one in the copy', () => {
        const group = tiny_model();
        const first = group.children[0] as THREE.Mesh;
        group.add(new THREE.Mesh(first.geometry, first.material));
        const copy = clone_sharing_geometry(group);
        expect((copy.children[0] as THREE.Mesh).material).toBe((copy.children[1] as THREE.Mesh).material);
        expect((copy.children[0] as THREE.Mesh).material).not.toBe(first.material);
    });
});

describe('workshop dynamic resolution', () => {
    it('lowers the ratio while slow frames move, stops at the floor, and is sharp again at rest', () => {
        const scaler = new ResolutionScaler(2, 1);
        let now = 0;
        let ratio = 2;
        for (let i = 0; i < 400; i++) { now += 40; ratio = scaler.step(40, true, now); }
        expect(ratio).toBe(1);
        expect(scaler.step(16, false, now + 100)).toBe(1); // A short pause is not a rest.
        expect(scaler.step(16, false, now + 400)).toBe(2);
    });
    it('keeps full resolution when frames keep pace', () => {
        const scaler = new ResolutionScaler(2, 1);
        let now = 0;
        for (let i = 0; i < 400; i++) { now += 16.7; expect(scaler.step(16.7, true, now)).toBe(2); }
    });
    it('raises the ratio again, slowly, once frames keep pace', () => {
        const scaler = new ResolutionScaler(2, 1);
        let now = 0;
        for (let i = 0; i < 100; i++) { now += 40; scaler.step(40, true, now); }
        const low = scaler.step(40, true, now);
        for (let i = 0; i < 600; i++) { now += 16.7; scaler.step(16.7, true, now); }
        expect(scaler.step(16.7, true, now)).toBeGreaterThan(low);
    });
});

describe('workshop machine definitions loader', () => {
    const definition = { name: 'mill' } as unknown as MachineDefinition;
    const ok = (value: MachineDefinition): ServiceResult<MachineDefinition> => ({ is_ok: true, value }) as ServiceResult<MachineDefinition>;

    it('reads each machine once, in parallel, and publishes the stored copy before the server one', async () => {
        const stored = { name: 'mill (stored)' } as unknown as MachineDefinition;
        const store: MachineDefinitionStore = { load: vi.fn(async () => ({ definition: stored, text: JSON.stringify(stored) })), load_all: vi.fn(async () => []), save: vi.fn(async () => true) };
        const read = vi.fn(async () => ok(definition));
        const loader = new MachineDefinitionLoader({ read_server: read, store, now: () => 0 });
        const heard: string[] = [];
        loader.subscribe((_id, known) => heard.push(`${known.source}:${(known.definition as unknown as { name: string }).name}`));
        loader.request_all(['m1', 'm1']);
        await loader.request('m1');
        await loader.request('m1');
        expect(read).toHaveBeenCalledTimes(1);
        expect(heard).toEqual(['stored:mill (stored)', 'server:mill']);
        expect(store.save).toHaveBeenCalledWith('m1', JSON.stringify(definition));
        expect(loader.peek('m1')?.source).toBe('server');
    });
    it('publishes every stored copy at once, without machine ids, and never over a known copy', async () => {
        const stored = { name: 'mill (stored)' } as unknown as MachineDefinition;
        const rows = [{ machine_id: 'm1', definition: stored, text: JSON.stringify(stored) }, { machine_id: 'm2', definition: stored, text: JSON.stringify(stored) }];
        const store: MachineDefinitionStore = { load: vi.fn(async () => null), load_all: vi.fn(async () => rows), save: vi.fn(async () => true) };
        const loader = new MachineDefinitionLoader({ read_server: async () => ok(definition), store, now: () => 0 });
        await loader.request('m2');
        const heard: string[] = [];
        loader.subscribe(id => heard.push(id));
        await loader.preload_stored();
        expect(heard).toEqual(['m1']);
        expect(loader.peek('m1')?.source).toBe('stored');
        expect(loader.peek('m2')?.source).toBe('server');
        await loader.request('m1');
        expect(store.load).not.toHaveBeenCalledWith('m1');
    });
    it('does not publish again when the server sends what was stored', async () => {
        const store: MachineDefinitionStore = { load: vi.fn(async () => ({ definition, text: JSON.stringify(definition) })), load_all: vi.fn(async () => []), save: vi.fn(async () => true) };
        const loader = new MachineDefinitionLoader({ read_server: async () => ok(definition), store, now: () => 0 });
        const heard = vi.fn();
        loader.subscribe(heard);
        await loader.request('m1');
        expect(heard).toHaveBeenCalledTimes(1);
        expect(store.save).not.toHaveBeenCalled();
    });
    it('waits before asking again after a failure, and reads again after invalidate', async () => {
        let now = 0;
        const failure = { is_ok: false, error: { code: 'x', message: 'down', is_retryable: true } } as unknown as ServiceResult<MachineDefinition>;
        const read = vi.fn(async () => failure);
        const on_failure = vi.fn();
        const loader = new MachineDefinitionLoader({ read_server: read, store: null, now: () => now, on_failure });
        await loader.request('m1');
        await loader.request('m1');
        expect(read).toHaveBeenCalledTimes(1);
        expect(on_failure).toHaveBeenCalledWith('m1', 'down');
        expect(loader.failure('m1')).toBe('down');
        now = 6000;
        read.mockImplementation(async () => ok(definition));
        await loader.request('m1');
        expect(loader.peek('m1')?.source).toBe('server');
        loader.invalidate('m1');
        expect(loader.peek('m1')).toBeUndefined();
        await loader.request('m1');
        expect(read).toHaveBeenCalledTimes(3);
    });
});

describe('workshop static batching', () => {
    it('merges same-named sibling parts with one material into one mesh and keeps their world positions', () => {
        const root = new THREE.Group();
        const steel = new THREE.MeshStandardMaterial();
        for (let i = 0; i < 5; i++) root.add(Object.assign(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), steel), { name: 'mark' }));
        root.children.forEach((mesh, i) => mesh.position.set(i * 2, 0, 0));
        root.add(Object.assign(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), steel), { name: 'body' }));
        const result = batch_static(root);
        expect(result).toEqual({ before: 5, after: 1 });
        expect(root.children.map(child => child.name)).toEqual(['mark', 'body']);
        const merged = root.children[0] as THREE.Mesh;
        expect(merged.material).toBe(steel);
        merged.geometry.computeBoundingBox();
        expect(merged.geometry.boundingBox!.min.x).toBeCloseTo(-0.5);
        expect(merged.geometry.boundingBox!.max.x).toBeCloseTo(8.5);
    });

    it('leaves parts with user data, children or different materials alone', () => {
        const root = new THREE.Group();
        const a = new THREE.MeshStandardMaterial();
        const b = new THREE.MeshStandardMaterial();
        const tagged = Object.assign(new THREE.Mesh(new THREE.BoxGeometry(), a), { name: 'key' });
        tagged.userData.panel_tag = 'start';
        const pivot = Object.assign(new THREE.Mesh(new THREE.BoxGeometry(), a), { name: 'key' });
        pivot.add(new THREE.Mesh(new THREE.BoxGeometry(), a));
        const other = Object.assign(new THREE.Mesh(new THREE.BoxGeometry(), b), { name: 'key' });
        const plain = Object.assign(new THREE.Mesh(new THREE.BoxGeometry(), a), { name: 'key' });
        root.add(tagged, pivot, other, plain);
        expect(batch_static(root)).toEqual({ before: 0, after: 0 });
        expect(root.children).toEqual([tagged, pivot, other, plain]);
    });
});
