// External
import * as THREE from 'three';

// Ours
import type { HangerKind, ShopEntry } from '@shared-types/generated';

/** Which hanger a thing is hung on: spools on a peg, cables in a loop, loose consumables in a bin, hand tools in a clip. */
export function hanger_for(entry: Pick<ShopEntry, 'kind' | 'tags'>): HangerKind {
    const tags = entry.tags as readonly string[];
    if (tags.includes('spool') || tags.includes('filament')) return 'spool_peg';
    if (tags.includes('cable')) return 'cable_loop';
    if (entry.kind === 'consumable') return 'bin';
    if (entry.kind === 'tool') return 'tool_clip';
    return 'hook';
}

const MATERIAL = new THREE.MeshStandardMaterial({ color: 0x2a2f36, roughness: 0.6, metalness: 0.4 });

/** A small hanger drawn behind an item hung on the pegboard: `height_m` and `depth_m` are the item's. */
export function build_hanger(kind: HangerKind, height_m: number, depth_m: number): THREE.Object3D {
    const group = new THREE.Group();
    group.name = 'hanger';
    const behind = -depth_m / 2 - 0.01;
    const bar = (w: number, h: number, d: number, x: number, y: number, z: number): void => {
        const mesh = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), MATERIAL);
        mesh.position.set(x, y, z);
        group.add(mesh);
    };
    const top = height_m / 2;
    switch (kind) {
        case 'double_hook': bar(0.012, 0.012, 0.03, -0.03, top, behind); bar(0.012, 0.012, 0.03, 0.03, top, behind); break;
        case 'shelf_bracket': bar(0.06, 0.008, 0.05, 0, -top, behind); break;
        case 'tool_clip': bar(0.05, 0.012, 0.02, 0, top - 0.01, behind); bar(0.012, 0.03, 0.02, -0.02, top - 0.02, behind); break;
        case 'bin': bar(0.08, 0.008, 0.04, 0, -top, behind); bar(0.08, 0.04, 0.006, 0, -top + 0.02, behind + 0.02); break;
        case 'spool_peg': bar(0.014, 0.014, 0.07, 0, 0, behind); break;
        case 'magnetic_strip': bar(0.12, 0.015, 0.008, 0, top, behind); break;
        case 'cable_loop': bar(0.03, 0.03, 0.008, 0, top, behind); break;
        default: bar(0.012, 0.012, 0.03, 0, top, behind);
    }
    return group;
}
