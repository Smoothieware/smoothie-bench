// Exports every catalogue entry that has a detailed model as a .glb, using the very builders the room uses.
// Usage (from ui/): bun run ../tools/shop_thumbs/export_models.ts ENTRIES.json OUT_DIR [ID_SUBSTRING]
// Prints one JSON line per entry: {type, id, bytes} and a summary; ids without a model go to OUT_DIR/_bare.json.
import { GLTFExporter } from 'three/examples/jsm/exporters/GLTFExporter.js';
import { build_model } from '../src/three/workshop/models/registry';
import type { ModelSource } from '../src/three/workshop/models/types';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';

(globalThis as any).FileReader = class {
    public result: unknown;
    public onloadend: (() => void) | undefined;
    public async readAsArrayBuffer(b: Blob): Promise<void> { this.result = await b.arrayBuffer(); this.onloadend?.(); }
    public async readAsDataURL(b: Blob): Promise<void> { this.result = 'data:application/octet-stream;base64,' + Buffer.from(await b.arrayBuffer()).toString('base64'); this.onloadend?.(); }
};

const [entries_path, out_dir, filter] = process.argv.slice(2);
mkdirSync(out_dir!, { recursive: true });
const entries = JSON.parse(readFileSync(entries_path!, 'utf8')) as Array<ModelSource & { for_sale: boolean; shape: string; color: string; accent: string }>;
let made = 0;
const bare: string[] = [];
for (const e of entries) {
    if (!e.for_sale || (filter !== undefined && !new RegExp(filter).test(e.id))) continue;
    const source: ModelSource = { id: e.id, name: e.name, size_mm: e.size_mm, bore_mm: e.bore_mm ?? null, kind: e.kind, visual: { shape: e.shape, color: e.color, accent: e.accent } };
    const model = build_model(source);
    if (model === null) { bare.push(e.id); continue; }
    // thumbnails show folding lids a little open and screens lit
    model.traverse(n => { if (n.name === 'lid' && Math.abs(n.rotation.x - Math.PI / 2) < 1e-6) n.rotation.x = -0.28; });
    const glb = (await new GLTFExporter().parseAsync(model, { binary: true })) as ArrayBuffer;
    writeFileSync(`${out_dir}/${e.id}.glb`, Buffer.from(glb));
    made++;
    console.log(JSON.stringify({ type: 'progress', id: e.id, bytes: glb.byteLength }));
}
writeFileSync(`${out_dir}/_bare.json`, JSON.stringify(bare));
console.log(JSON.stringify({ type: 'summary', made, bare: bare.length }));
