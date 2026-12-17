// External
import * as THREE from 'three';

// Ours
import type { ShopEntry } from '@shared-types/generated';
import { build_machine_placeholder } from './machine_placeholder';
import { build_model } from './models/registry';
import { ModelTemplates } from './model_templates';
import { batch_static } from './static_batch';

const MM = 0.001;

/** Shop-item models built once per page and copied for every later room rebuild. */
export const MODEL_TEMPLATES = new ModelTemplates();

/** What the visual builder needs from a catalogue entry (so tests need no full entry). */
export type VisualSource = Pick<ShopEntry, 'size_mm' | 'visual'> & Partial<Pick<ShopEntry, 'bore_mm' | 'id' | 'name' | 'kind'>>;

function colour(hex: string): THREE.Color {
    return new THREE.Color(hex);
}

function part(geometry: THREE.BufferGeometry, material: THREE.Material, x = 0, y = 0, z = 0, name = 'part'): THREE.Mesh {
    const mesh = new THREE.Mesh(geometry, material);
    mesh.position.set(x, y, z);
    mesh.name = name;
    return mesh;
}

/**
 * The 3D look of a catalogue entry: a small group of primitives that fits inside its size box (w, d, h in mm),
 * centred on the box centre, with +y up. Everything is generic and generated here; no outside asset (plan 22.1).
 */
export function build_item_visual(source: VisualSource): THREE.Group {
    // A machine is drawn from its definition (`MachineModels`); until that arrives only its size box shows.
    if (source.kind === 'machine') return build_machine_placeholder(source.size_mm);
    if (source.id !== undefined && source.name !== undefined) {
        const model_source = { id: source.id, name: source.name, size_mm: source.size_mm, bore_mm: source.bore_mm ?? null, kind: source.kind, visual: source.visual };
        const model = MODEL_TEMPLATES.copy(JSON.stringify(model_source), () => {
            const built = build_model(model_source);
            if (built !== null) batch_static(built); // Repeated parts (keys, graduations) become one draw call per material.
            return built;
        });
        if (model !== null) return model;
    }
    const [w, d, h] = source.size_mm.map(v => v * MM) as [number, number, number];
    const main = new THREE.MeshStandardMaterial({ color: colour(source.visual.color), roughness: 0.55, metalness: 0.1 });
    const accent = new THREE.MeshStandardMaterial({ color: colour(source.visual.accent), roughness: 0.45, metalness: 0.2 });
    const dark = new THREE.MeshStandardMaterial({ color: 0x20242a, roughness: 0.7 });
    const group = new THREE.Group();
    group.name = `visual:${source.visual.shape}`;
    const add = (mesh: THREE.Mesh): void => { group.add(mesh); };
    switch (source.visual.shape) {
        case 'cylinder': {
            const r = Math.min(w, d) / 2;
            add(part(new THREE.CylinderGeometry(r, r, h, 20), main, 0, 0, 0, 'body'));
            break;
        }
        case 'tube': {
            const outer = Math.min(w, d) / 2;
            const bore = Math.min(outer * 0.9, ((source.bore_mm ?? 0) * MM) / 2);
            const ring = new THREE.Shape();
            ring.absarc(0, 0, outer, 0, Math.PI * 2, false);
            const hole = new THREE.Path();
            hole.absarc(0, 0, bore, 0, Math.PI * 2, true);
            ring.holes.push(hole);
            const body = part(new THREE.ExtrudeGeometry(ring, { depth: h, bevelEnabled: false, curveSegments: 20 }), main, 0, 0, 0, 'body');
            body.rotation.x = -Math.PI / 2;
            body.position.y = -h / 2;
            add(body);
            break;
        }
        case 'rod': {
            const r = Math.min(d, h) / 2;
            const body = part(new THREE.CylinderGeometry(r, r, w, 14), main, 0, 0, 0, 'body');
            body.rotation.z = Math.PI / 2;
            add(body);
            break;
        }
        case 'sheet':
            add(part(new THREE.BoxGeometry(w, h, d), main, 0, 0, 0, 'body'));
            add(part(new THREE.BoxGeometry(w * 0.98, h * 0.2, d * 0.98), accent, 0, h * 0.41, 0, 'face'));
            break;
        case 'cone': {
            const r = Math.min(w, d) / 2;
            add(part(new THREE.ConeGeometry(r, h, 18), main, 0, 0, 0, 'body'));
            break;
        }
        case 'sphere':
            add(part(new THREE.SphereGeometry(Math.min(w, d, h) / 2, 16, 12), main, 0, 0, 0, 'body'));
            break;
        case 'laptop': {
            const base_h = Math.max(h * 0.12, 0.012);
            add(part(new THREE.BoxGeometry(w, base_h, d), main, 0, -h / 2 + base_h / 2, 0, 'base'));
            // A laptop's size box is its shut size: its lid is as deep as the base, built shut, and opens past the box.
            // The same shape with a tall box (all-in-one, wall screen) is a screen that always stands.
            const is_folding = h < d / 2;
            const tall = is_folding ? d - 0.012 : h - base_h - 0.011;
            const lid = new THREE.Group();
            lid.name = 'lid';
            lid.position.set(0, -h / 2 + base_h + 0.011, -d / 2);
            lid.add(part(new THREE.BoxGeometry(w, tall, 0.01), dark, 0, tall / 2, 0.005, 'screen'));
            lid.add(part(new THREE.BoxGeometry(w * 0.9, tall - 0.02, 0.004), accent, 0, tall / 2, 0.012, 'display'));
            if (is_folding) lid.rotation.x = Math.PI / 2;
            group.add(lid);
            break;
        }
        case 'machine': {
            const base_h = h * 0.12;
            add(part(new THREE.BoxGeometry(w, base_h, d), dark, 0, -h / 2 + base_h / 2, 0, 'base'));
            add(part(new THREE.BoxGeometry(w * 0.7, h * 0.05, d * 0.7), accent, 0, -h / 2 + base_h + h * 0.025, 0, 'bed'));
            const post = Math.min(w, d) * 0.06;
            for (const sx of [-1, 1]) add(part(new THREE.BoxGeometry(post, h * 0.8, post), main, sx * (w / 2 - post), -h / 2 + base_h + h * 0.4, -d / 2 + post, 'column'));
            add(part(new THREE.BoxGeometry(w - post * 2, post, post), main, 0, h / 2 - post, -d / 2 + post, 'gantry'));
            add(part(new THREE.BoxGeometry(post * 1.6, h * 0.22, post * 1.6), accent, 0, h / 2 - post * 3.4, -d / 2 + post * 2, 'head'));
            break;
        }
        case 'spool': {
            const r = Math.min(w, h) / 2;
            const flange = part(new THREE.CylinderGeometry(r, r, d * 0.08, 24), main, 0, 0, d * 0.46, 'flange');
            flange.rotation.x = Math.PI / 2;
            const flange2 = flange.clone();
            flange2.position.z = -d * 0.46;
            const core = part(new THREE.CylinderGeometry(r * 0.55, r * 0.55, d * 0.84, 20), accent, 0, 0, 0, 'core');
            core.rotation.x = Math.PI / 2;
            add(flange); add(flange2); add(core);
            break;
        }
        case 'vise': {
            add(part(new THREE.BoxGeometry(w, h * 0.5, d), main, 0, -h * 0.25, 0, 'body'));
            add(part(new THREE.BoxGeometry(w * 0.12, h * 0.5, d), accent, -w * 0.12, h * 0.25, 0, 'fixed_jaw'));
            add(part(new THREE.BoxGeometry(w * 0.12, h * 0.5, d), accent, w * 0.12, h * 0.25, 0, 'moving_jaw'));
            const screw = part(new THREE.CylinderGeometry(d * 0.08, d * 0.08, w * 0.4, 10), dark, w * 0.3, -h * 0.1, 0, 'screw');
            screw.rotation.z = Math.PI / 2;
            add(screw);
            break;
        }
        case 'pendant': {
            add(part(new THREE.BoxGeometry(w, h, d), main, 0, 0, 0, 'body'));
            add(part(new THREE.BoxGeometry(w * 0.8, h * 0.22, 0.004), accent, 0, h * 0.3, d / 2 + 0.002, 'display'));
            const wr = Math.min(w, h) * 0.3;
            const wheel = part(new THREE.CylinderGeometry(wr, wr, d * 0.4, 20), dark, 0, -h * 0.15, d * 0.3, 'wheel');
            wheel.rotation.x = Math.PI / 2;
            add(wheel);
            break;
        }
        case 'parcel': {
            add(part(new THREE.BoxGeometry(w, h, d), main, 0, 0, 0, 'body'));
            add(part(new THREE.BoxGeometry(w * 0.12, h * 1.01, d * 1.01), accent, 0, 0, 0, 'tape'));
            break;
        }
        case 'handle': {
            const grip = Math.min(h, d) * 0.9;
            add(part(new THREE.BoxGeometry(w * 0.6, grip, grip), main, -w * 0.2, 0, 0, 'grip'));
            add(part(new THREE.BoxGeometry(w * 0.4, grip * 0.35, grip * 0.35), accent, w * 0.3, 0, 0, 'blade'));
            break;
        }
        case 'box':
        default:
            add(part(new THREE.BoxGeometry(w, h, d), main, 0, 0, 0, 'body'));
            break;
    }
    return group;
}

/** Frees the GPU buffers of a built visual. */
export function dispose_visual(group: THREE.Object3D): void {
    group.traverse(node => {
        // Textures and materials marked shared (parcel cardboard, kept between rebuilds) stay alive.
        if (node instanceof THREE.Mesh || node instanceof THREE.Sprite) {
            for (const material of [node.material].flat()) {
                const map = (material as THREE.Material & { map?: THREE.Texture | null }).map;
                if (map && !map.userData.shared) map.dispose();
            }
        }
        if (node instanceof THREE.Mesh) {
            if (!node.geometry.userData.shared) node.geometry.dispose(); // Shared: a model template's, kept for the next copy.
            for (const material of [node.material as THREE.Material | THREE.Material[]].flat()) if (!material.userData.shared) material.dispose();
        }
    });
}
