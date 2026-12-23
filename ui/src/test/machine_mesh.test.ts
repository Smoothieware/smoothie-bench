// External
import { Box3 } from 'three';
import { expect, it } from 'vitest';

// Ours
import { ApiService } from '../services/ApiService';
import { MachineView, type ViewDefinition } from '../three/MachineView';

/** One unindexed asymmetric triangle with a translated parent in a binary glTF file. */
function triangle(): ArrayBuffer {
    const json = JSON.stringify({
        asset: { version: '2.0' }, scene: 0, scenes: [{ nodes: [0] }],
        nodes: [{ translation: [5, 0, 0], children: [1] }, { mesh: 0 }],
        meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
        accessors: [{ bufferView: 0, componentType: 5126, count: 3, type: 'VEC3', min: [0, 0, 0], max: [2, 4, 0] }],
        bufferViews: [{ buffer: 0, byteLength: 36 }], buffers: [{ byteLength: 36 }],
    });
    const text = new TextEncoder().encode(json.padEnd(Math.ceil(json.length / 4) * 4));
    const data = new ArrayBuffer(64 + text.length);
    new Uint32Array(data, 0, 5).set([0x46546c67, 2, data.byteLength, text.length, 0x4e4f534a]);
    new Uint8Array(data, 20, text.length).set(text);
    new Uint32Array(data, 20 + text.length, 2).set([36, 0x004e4942]);
    new Float32Array(data, 28 + text.length).set([0, 0, 0, 2, 0, 0, 0, 4, 0]);
    return data;
}

const identity = { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] };
const path = 'mill/0123456789abcdef0123456789abcdef.glb';
const definition = {
    machine_id: 'mill', tree: { root: 'base', joints: [], links: [{
        link_id: 'base', origin: identity, attachments: [], collision: [],
        visual: [{ shape: { mesh_file: { path, scale: 2 } }, color: [1, 0, 0, 1], offset: identity }],
    }] },
} as unknown as ViewDefinition;

it('loads the authored triangles in the moving link frame and frees them on disposal', async () => {
    const api = new ApiService({ base_url: '/api/v1', fetch_impl: async () => new Response(triangle()) });
    const view = new MachineView(definition, false);
    await view.load_meshes(api);
    const bounds = new Box3().setFromObject(view.root);
    expect(bounds.min.toArray()).toEqual([10, 0, 0]);
    expect(bounds.max.toArray()).toEqual([14, 8, 0]);
    expect(view.placeholder_count).toBe(0);
    view.dispose();
    expect(view.root.children).toHaveLength(0);
});
