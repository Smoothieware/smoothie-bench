// Coverage and sanity check of the detailed shop models.
// Usage (from ui/): bun run scripts/check_shop_models.ts ENTRIES.json [--list-bare]
// Fails (exit 1) when a for-sale entry has no detailed model (except allow-listed plain stock), a model leaves its size box,
// a model has more than the triangle budget, or two working parts of one model share a name.
import * as THREE from 'three';
import { readFileSync } from 'node:fs';
import { Mechanisms } from '../src/three/workshop/mechanisms';
import { build_model } from '../src/three/workshop/models/registry';
import type { ModelSource } from '../src/three/workshop/models/types';

const BUDGET_TRIANGLES = 60_000;
const entries = JSON.parse(readFileSync(process.argv[2]!, 'utf8')) as Array<ModelSource & { for_sale: boolean; shape: string; color: string; accent: string }>;
let working = 0, inert = 0, dead = 0;
const inert_ids: string[] = [];
let bare = 0, total = 0, outside = 0, heavy = 0, dupes = 0;
const bare_ids: string[] = [];
for (const e of entries) {
    if (!e.for_sale) continue;
    total++;
    const source: ModelSource = { id: e.id, name: e.name, size_mm: e.size_mm, bore_mm: e.bore_mm ?? null, kind: e.kind, visual: { shape: e.shape, color: e.color, accent: e.accent } };
    const model = build_model(source);
    if (model === null) { bare++; bare_ids.push(e.id); continue; }
    const box = new THREE.Box3().setFromObject(model);
    const size = box.getSize(new THREE.Vector3());
    const [w, d, h] = e.size_mm.map(v => v / 1000) as [number, number, number];
    if (size.x > w * 1.01 + 1e-4 || size.y > h * 1.01 + 1e-4 || size.z > d * 1.01 + 1e-4) { outside++; console.log(`OUTSIDE ${e.id} ${size.toArray().map(v => (v * 1000).toFixed(1))} > ${e.size_mm}`); }
    let tris = 0;
    const names = new Set<string>();
    model.traverse(n => {
        if (n instanceof THREE.Mesh) { const g = n.geometry as THREE.BufferGeometry; tris += (g.index?.count ?? g.getAttribute('position').count) / 3; }
        if (n.userData['mech'] !== undefined) { if (names.has(n.name)) { dupes++; console.log(`DUPLICATE mechanism name ${n.name} in ${e.id}`); } names.add(n.name); }
    });
    // Functional check: every working part must really move when it is worked.
    const holder = new THREE.Group(); holder.add(model);
    const nodes: THREE.Object3D[] = [];
    model.traverse(n => { if (n.userData['mech'] !== undefined) nodes.push(n); });
    if (nodes.length === 0) { inert++; inert_ids.push(e.id); } else {
        working++;
        // Linked handles can operate the next control before its own test. Restore
        // every local rest transform, including driven parts without mechanisms.
        const rest: Array<() => void> = [];
        model.traverse(part => {
            const position = part.position.clone();
            const rotation = part.rotation.clone();
            rest.push(() => { part.position.copy(position); part.rotation.copy(rotation); });
        });
        for (const node of nodes) {
            for (const reset of rest) reset();
            const mech = new Mechanisms();
            mech.pose(e.id, holder);
            const p0 = [node.position.x, node.position.y, node.position.z, node.rotation.x, node.rotation.y, node.rotation.z, node.scale.x];
            mech.activate(e.id, node.name);
            mech.step(new Map([[e.id, holder]]), true);
            const p1 = [node.position.x, node.position.y, node.position.z, node.rotation.x, node.rotation.y, node.rotation.z, node.scale.x];
            if (p0.every((v, i) => Math.abs(v - p1[i]!) < 1e-9)) { dead++; console.log(`DEAD mechanism ${node.name} in ${e.id}`); }
        }
    }
    if (tris > BUDGET_TRIANGLES) { heavy++; console.log(`HEAVY ${e.id} ${tris} triangles`); }
}
console.log(JSON.stringify({ type: 'interaction', with_mechanisms: working, without: inert, dead_mechanisms: dead }));
if (process.argv.includes('--list-inert')) console.log(inert_ids.join('\n'));
console.log(JSON.stringify({ type: 'summary', total, modelled: total - bare, bare, outside, heavy, dupes }));
if (process.argv.includes('--list-bare')) console.log(bare_ids.join('\n'));
process.exit(bare + outside + heavy + dupes + dead > 0 ? 1 : 0);
