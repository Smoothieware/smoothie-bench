// Exports every catalogue entry that has a detailed model as a .glb, using the very builders the room uses.
// Usage (from ui/): bun run scripts/export_shop_models.ts ENTRIES.json OUT_DIR [ID_SUBSTRING]
// Prints one JSON line per entry: {type, id, bytes} and a summary; ids without a model go to OUT_DIR/_bare.json.
import { Mechanisms } from '../src/three/workshop/mechanisms';
import { Group } from 'three';
import { MachineView, type ViewDefinition } from '../src/three/MachineView';
import { GLTFExporter } from 'three/examples/jsm/exporters/GLTFExporter.js';
import { build_model } from '../src/three/workshop/models/registry';
import type { ModelSource } from '../src/three/workshop/models/types';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';

type PhotoMachine = ViewDefinition & { photo_joints: number[] };

/** Photograph the real link tree in its room coordinate frame. */
function machine_model(definition: PhotoMachine): Group {
    const view = new MachineView(definition, false);
    view.update(definition.photo_joints);
    view.link_group('wall_equipment')?.removeFromParent();
    const model = new Group();
    model.name = 'visual:machine';
    model.userData.pose = { az: -32, el: 24 };
    model.scale.setScalar(0.001);
    model.rotation.x = -Math.PI / 2;
    model.add(view.root);
    return model;
}

class ExportFileReader {
    public result: unknown;
    public onloadend: (() => void) | undefined;
    public async readAsArrayBuffer(b: Blob): Promise<void> { this.result = await b.arrayBuffer(); this.onloadend?.(); }
    public async readAsDataURL(b: Blob): Promise<void> { this.result = 'data:application/octet-stream;base64,' + Buffer.from(await b.arrayBuffer()).toString('base64'); this.onloadend?.(); }
}
Object.assign(globalThis, { FileReader: ExportFileReader });

const [entries_path, out_dir, filter] = process.argv.slice(2);
mkdirSync(out_dir!, { recursive: true });
const entries = JSON.parse(readFileSync(entries_path!, 'utf8')) as Array<ModelSource & { machine?: PhotoMachine; for_sale: boolean; shape: string; color: string; accent: string }>;
let made = 0;
const bare: string[] = [];
for (const e of entries) {
    if (!e.for_sale || (filter !== undefined && !new RegExp(filter).test(e.id))) continue;
    const source: ModelSource = { id: e.id, name: e.name, size_mm: e.size_mm, bore_mm: e.bore_mm ?? null, kind: e.kind, visual: { shape: e.shape, color: e.color, accent: e.accent } };
    if (e.kind === 'machine' && !e.machine) throw new Error('Refresh the shop catalogue with expand_catalogue.py before exporting machines');
    const model = e.machine ? machine_model(e.machine) : build_model(source);
    if (model === null) { bare.push(e.id); continue; }
    if (model.name === 'visual:model:small_gauges') {
        const controls = new Mechanisms();
        controls.pose(e.id, model);
        model.traverse(part => {
            if (part.name.startsWith('leaf_')) controls.activate(e.id, part.name);
        });
        controls.step(new Map([[e.id, model]]), true);
    }
    if (model.name === 'visual:model:storage' && e.id.includes('drawer')) {
        const drawer = model.getObjectByName('drawer_0');
        if (drawer) drawer.position.z += drawer.userData.mech.travel*0.55;
    }
    if (model.name === 'visual:model:pen_set') {
        const controls = new Mechanisms();
        controls.pose(e.id, model);
        controls.activate(e.id, 'cover');
        controls.step(new Map([[e.id, model]]), true);
    }
    if (model.name === 'visual:model:pliers') {
        const controls = new Mechanisms();
        controls.pose(e.id, model);
        controls.activate(e.id, 'upper_jaw');
        // Catch the first part of the opening stroke so the contact faces are visible.
        controls.step(new Map([[e.id, model]]), false);
    }
    if (model.name === 'visual:model:calipers') {
        const controls = new Mechanisms();
        controls.pose(e.id, model);
        controls.turn(e.id, 'thumb_wheel', 35);
        controls.step(new Map([[e.id, model]]), true);
    }
    // thumbnails show folding lids a little open and screens lit
    model.traverse(n => { if (n.name === 'lid' && Math.abs(n.rotation.x - Math.PI / 2) < 1e-6) n.rotation.x = -0.28; });
    const glb = (await new GLTFExporter().parseAsync(model, { binary: true })) as ArrayBuffer;
    writeFileSync(`${out_dir}/${e.id}.glb`, Buffer.from(glb));
    made++;
    console.log(JSON.stringify({ type: 'progress', id: e.id, bytes: glb.byteLength }));
}
writeFileSync(`${out_dir}/_bare.json`, JSON.stringify(bare));
console.log(JSON.stringify({ type: 'summary', made, bare: bare.length }));
