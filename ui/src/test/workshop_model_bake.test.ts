// External
import 'fake-indexeddb/auto';
import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';

// Ours
import { bake_tree, revive_tree, same_bake, is_baked_tree, text_key, type BakedTree } from '../three/workshop/model_bake';
import { ModelTemplates, type TemplateBakes } from '../three/workshop/model_templates';
import { build_model } from '../three/workshop/models/registry';
import { batch_static } from '../three/workshop/static_batch';
import { build_stack_light } from '../three/workshop/stack_light';
import { build_operator_panel } from '../three/workshop/operator_panel';
import { connect_mount_bakes, mount_controls, TOWER } from '../three/workshop/control_mount';
import { DexieModelBakeStore } from '../persistence/model_bake_store';
import { connect_model_bakes } from '../three/workshop/model_bakes';
import { MODEL_TEMPLATES } from '../three/workshop/item_visual';
import type { ModelSource } from '../three/workshop/models/types';

/** Representative shop entries: the heaviest templates and one model that cannot be baked (calipers carry a texture). */
const ENTRIES: ModelSource[] = [
    { id: 'laptop', name: 'Laptop', size_mm: [330, 230, 25], bore_mm: null, kind: 'computer', visual: { accent: '#4a90d9', color: '#2b2f36', shape: 'laptop' } },
    { id: 'stock_wood_100', name: 'Wood block 100 x 100 x 20', size_mm: [100, 100, 20], bore_mm: null, kind: 'stock', visual: { accent: '#8a6639', color: '#b9894d', shape: 'box' } },
    { id: 'pendant_wired_pendant_whb04b_style', name: 'Wired pendant (WHB04B style)', size_mm: [95, 190, 45], bore_mm: null, kind: 'pendant', visual: { accent: '#d9a441', color: '#2d3138', shape: 'pendant' } },
    { id: 'measure_tool_digital_calipers_200_mm', name: 'Digital calipers 200 mm', size_mm: [275, 72, 18], bore_mm: null, kind: 'tool', visual: { accent: '#685f9c', color: '#8b7fd1', shape: 'handle' } },
];

/** Every shop entry when `BAKE_CATALOGUE` names a saved `/shop/catalogue` answer (a full sweep, run by hand). */
function catalogue(): ModelSource[] {
    const path = process.env.BAKE_CATALOGUE;
    if (path === undefined) return ENTRIES;
    const page = JSON.parse(readFileSync(path, 'utf8')) as { items: (ModelSource & { kind: string })[] };
    return page.items.filter(entry => entry.kind !== 'machine').map(({ id, name, size_mm, bore_mm, kind, visual }) => ({ id, name, size_mm, bore_mm: bore_mm ?? null, kind, visual }));
}

/** An entry's model as the room builds it. */
function built(source: ModelSource): THREE.Group | null {
    const group = build_model(source);
    if (group !== null) batch_static(group);
    return group;
}

/** The world matrix, name and draw state of every node, in tree order. */
function scene_of(root: THREE.Object3D): unknown[] {
    root.updateMatrixWorld(true);
    const out: unknown[] = [];
    root.traverse(node => out.push([node.type, node.name, node.matrixWorld.elements.map(v => Math.round(v * 1e7)), node.visible, node.castShadow, node.userData]));
    return out;
}

describe('baked models come back identical', () => {
    let baked_count = 0;
    for (const source of catalogue()) {
        it(`${source.id}`, () => {
            const model = built(source);
            if (model === null) return;
            const baked = bake_tree(model);
            if (baked === null) return;
            baked_count += 1;
            // Through IndexedDB's own copy rules, then back to a model.
            const stored = structuredClone(baked);
            expect(is_baked_tree(stored)).toBe(true);
            const revived = revive_tree(stored);
            expect(same_bake(bake_tree(revived)!, baked)).toBe(true);
            expect(scene_of(revived)).toEqual(scene_of(model));
        });
    }
    it('bakes the heavy models and refuses the textured one', () => {
        expect(bake_tree(built(ENTRIES[2]!)!)).not.toBeNull();
        expect(bake_tree(built(ENTRIES[3]!)!)).toBeNull();
        if (process.env.BAKE_CATALOGUE === undefined) expect(baked_count).toBe(3);
    });
    it('notices a single changed byte, name or colour', () => {
        const baked = bake_tree(built(ENTRIES[0]!)!)!;
        const moved = structuredClone(baked);
        (moved.geometries[0]!.attributes[0]!.array as Float32Array)[0]! += 1e-6;
        expect(same_bake(moved, baked)).toBe(false);
        const renamed = structuredClone(baked);
        renamed.nodes[1]!.name += 'x';
        expect(same_bake(renamed, baked)).toBe(false);
        const repainted = structuredClone(baked);
        repainted.materials[0]!.color = 1;
        expect(same_bake(repainted, baked)).toBe(false);
        expect(same_bake(structuredClone(baked), baked)).toBe(true);
    });
    it('gives long texts short distinct keys', () => {
        expect(text_key('a'.repeat(5000))).toBe(text_key('a'.repeat(5000)));
        expect(text_key('{"id":"a"}')).not.toBe(text_key('{"id":"b"}'));
    });
});

/** A fake bake link: an in-memory store, a job queue run by hand and a stale counter. */
function fake_link(): TemplateBakes & { data: Map<string, BakedTree>; jobs: Map<string, () => void>; stales: number; run(): void } {
    const link = {
        data: new Map<string, BakedTree>(), jobs: new Map<string, () => void>(), stales: 0,
        stored: (key: string) => link.data.get(key),
        save: (key: string, baked: BakedTree | null) => { if (baked === null) link.data.delete(key); else link.data.set(key, baked); },
        later: (key: string, job: () => void) => { link.jobs.set(key, job); },
        stale: () => { link.stales += 1; },
        run: () => { const jobs = [...link.jobs.values()]; link.jobs.clear(); jobs.forEach(job => job()); },
    };
    return link;
}

describe('templates last between visits', () => {
    it('saves a new template in idle time, then restores it without building on the next visit', () => {
        const link = fake_link();
        const first = new ModelTemplates();
        first.connect(link);
        first.copy('laptop', () => built(ENTRIES[0]!));
        expect(link.data.size).toBe(0);
        link.run();
        expect(link.data.has('laptop')).toBe(true);
        const next = new ModelTemplates();
        next.connect(link);
        let builds = 0;
        const copy = next.copy('laptop', () => { builds += 1; return built(ENTRIES[0]!); });
        expect(builds).toBe(0);
        expect(next.restored).toBe(1);
        expect(scene_of(copy!)).toEqual(scene_of(built(ENTRIES[0]!)!));
        link.run(); // The check builds it once and finds it unchanged.
        expect(builds).toBe(1);
        expect(link.stales).toBe(0);
    });
    it('replaces a stored model whose code changed and asks for a rebuild', () => {
        const link = fake_link();
        link.data.set('laptop', bake_tree(built(ENTRIES[0]!)!)!);
        const templates = new ModelTemplates();
        templates.connect(link);
        templates.copy('laptop', () => built(ENTRIES[1]!));
        link.run();
        expect(link.stales).toBe(1);
        const stock = built(ENTRIES[1]!)!;
        stock.traverse(node => { if (node instanceof THREE.Mesh) node.geometry.userData.shared = true; }); // As templates mark theirs.
        expect(same_bake(link.data.get('laptop')!, bake_tree(stock)!)).toBe(true);
        expect(scene_of(templates.copy('laptop', () => null)!)).toEqual(scene_of(built(ENTRIES[1]!)!));
    });
});

describe('a stored model that can no longer be baked', () => {
    it('is forgotten, so later visits build it instead of restoring the old one', () => {
        const link = fake_link();
        link.data.set('laptop', bake_tree(built(ENTRIES[0]!)!)!);
        const templates = new ModelTemplates();
        templates.connect(link);
        templates.copy('laptop', () => { const group = built(ENTRIES[1]!)!; group.userData.indicate = () => undefined; return group; });
        link.run();
        expect(link.stales).toBe(1);
        expect(link.data.has('laptop')).toBe(false);
    });
    it('leaves a newer room\'s link connected when an older room goes away', () => {
        const templates = new ModelTemplates();
        const older = fake_link();
        const newer = fake_link();
        templates.connect(older);
        templates.connect(newer);
        templates.release(older);
        newer.data.set('laptop', bake_tree(built(ENTRIES[0]!)!)!);
        templates.copy('laptop', () => null);
        expect(templates.restored).toBe(1);
    });
});

describe('control placements last between visits', () => {
    const dressed = (): THREE.Group => {
        const item = new THREE.Group();
        new THREE.Group().add(item); // In a room: a check on a group a rebuild replaced is skipped.
        item.add(build_model({ id: 'mill_desktop_3axis', name: 'mill_desktop_3axis', size_mm: [563, 696, 748], visual: { shape: 'machine', color: '#888888', accent: '#444444' } })!, build_stack_light('ready'), build_operator_panel(true));
        return item;
    };
    it('restores a saved placement at once and checks it later', () => {
        const data = new Map<string, unknown>();
        const jobs: (() => void)[] = [];
        let stales = 0;
        connect_mount_bakes({ stored: key => data.get(key), save: (key, value) => data.set(key, value), later: (_key, job) => jobs.push(job), stale: () => { stales += 1; } });
        try {
            const first = dressed();
            const placed = mount_controls(first, 'bake-test:a');
            expect(data.has('bake-test:a')).toBe(true);
            data.set('bake-test:b', structuredClone(data.get('bake-test:a')));
            const second = dressed();
            const restored = mount_controls(second, 'bake-test:b');
            expect(JSON.stringify(restored)).toBe(JSON.stringify(placed));
            first.updateMatrixWorld(true);
            second.updateMatrixWorld(true);
            expect(second.getObjectByName(TOWER)!.matrixWorld.elements).toEqual(first.getObjectByName(TOWER)!.matrixWorld.elements);
            expect(jobs).toHaveLength(1);
            jobs.shift()!();
            expect(stales).toBe(0);
            // A check aimed at a group the room has since replaced decides nothing.
            const gone = dressed();
            data.set('bake-test:d', structuredClone(data.get('bake-test:a')));
            mount_controls(gone, 'bake-test:d');
            gone.removeFromParent();
            jobs.shift()!();
            expect(stales).toBe(0);
            jobs.length = 0;
            // A placement stored by older code is found out and forgotten.
            const old = structuredClone(data.get('bake-test:a')) as { mounting: { tower: { point: { x: number } } } };
            old.mounting.tower.point.x += 0.1;
            data.set('bake-test:c', old);
            mount_controls(dressed(), 'bake-test:c');
            jobs.shift()!();
            expect(stales).toBe(1);
            expect(data.get('bake-test:c')).toBeNull();
        } finally {
            connect_mount_bakes(null);
        }
    });
});

describe('the bake store', () => {
    it('keeps typed arrays binary through IndexedDB', async () => {
        const store = new DexieModelBakeStore('bake-store-test');
        const baked = bake_tree(built(ENTRIES[0]!)!)!;
        expect(await store.save('laptop', baked)).toBe(true);
        const back = (await store.load_all()).get('laptop');
        expect(is_baked_tree(back)).toBe(true);
        expect((back as BakedTree).geometries[0]!.attributes[0]!.array).toBeInstanceOf(Float32Array);
        expect(same_bake(back as BakedTree, baked)).toBe(true);
    });
});

describe('the room connection', () => {
    it('checks restored models only after the load delay, and not while the player is mid-gesture', async () => {
        vi.useFakeTimers();
        try {
            const key = JSON.stringify({ id: 'connection-test' });
            const template = built(ENTRIES[0]!)!;
            template.traverse(node => { if (node instanceof THREE.Mesh) node.geometry.userData.shared = true; }); // As templates mark theirs.
            const rows = new Map<string, unknown>([[`template:${text_key(key)}`, bake_tree(template)!]]);
            const saved: string[] = [];
            const idle: (() => void)[] = [];
            let busy = true;
            const release = connect_model_bakes(
                { later: (_key, job) => idle.push(job), stale: () => undefined, busy: () => busy },
                { load_all: async () => rows, save: async key_saved => { saved.push(key_saved); return true; } },
                Promise.resolve(rows),
            );
            await Promise.resolve();
            let builds = 0;
            MODEL_TEMPLATES.copy(key, () => { builds += 1; return built(ENTRIES[0]!); });
            expect(builds).toBe(0);
            vi.advanceTimersByTime(3999);
            expect(idle).toHaveLength(0);
            vi.advanceTimersByTime(1);
            idle.shift()!(); // Busy: waits again.
            expect(builds).toBe(0);
            busy = false;
            vi.advanceTimersByTime(1000);
            idle.shift()!();
            expect(builds).toBe(1);
            expect(saved).toHaveLength(0); // Unchanged: nothing rewritten.
            release();
            MODEL_TEMPLATES.copy(JSON.stringify({ id: 'connection-test-2' }), () => built(ENTRIES[1]!));
            vi.advanceTimersByTime(10_000);
            expect(idle).toHaveLength(0);
        } finally {
            vi.useRealTimers();
        }
    });
});
