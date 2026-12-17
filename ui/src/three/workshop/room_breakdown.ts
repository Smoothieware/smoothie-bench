// External
import * as THREE from 'three';

/** Visible meshes and triangles under one kind of room object. */
export interface BreakdownRow { kind: string; meshes: number; triangles: number; materials: number; geometries: number }

/**
 * Development counter: what the room draws, grouped by the kind of each top-level object (`item:` groups by their
 * catalogue look, benches, cables...). Each visible mesh is at least one draw call (two with shadows), so this shows
 * where merging or instancing would pay.
 */
export function room_breakdown(room: THREE.Object3D): BreakdownRow[] {
    const rows = new Map<string, { meshes: number; triangles: number; materials: Set<THREE.Material>; geometries: Set<THREE.BufferGeometry> }>();
    for (const child of room.children) {
        const visual = child.children.find(node => node.name.startsWith('visual:') || node.name === 'model');
        const kind = child.name.startsWith('item:') ? `item ${visual?.name ?? '?'}` : child.name.split(':')[0] || child.type;
        const row = rows.get(kind) ?? { meshes: 0, triangles: 0, materials: new Set(), geometries: new Set() };
        child.traverseVisible(node => {
            if (!(node instanceof THREE.Mesh)) return;
            row.meshes += 1;
            const geometry = node.geometry as THREE.BufferGeometry;
            row.triangles += (geometry.index?.count ?? geometry.attributes.position?.count ?? 0) / 3;
            row.geometries.add(geometry);
            for (const material of [node.material as THREE.Material | THREE.Material[]].flat()) row.materials.add(material);
        });
        rows.set(kind, row);
    }
    return [...rows].map(([kind, row]) => ({ kind, meshes: row.meshes, triangles: Math.round(row.triangles), materials: row.materials.size, geometries: row.geometries.size }))
        .sort((a, b) => b.meshes - a.meshes);
}
