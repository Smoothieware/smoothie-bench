// External
import { BufferAttribute, BufferGeometry, InstancedMesh, InterleavedBufferAttribute } from 'three';
import type { Object3D } from 'three';

/** Counts unique geometry buffers under a viewport root, excluding textures and driver overhead. */
export function geometry_buffer_bytes(root: Object3D): number {
    const buffers = new Set<ArrayBufferLike>();
    let bytes = 0;
    root.traverse(object => {
        if (!('geometry' in object) || !(object.geometry instanceof BufferGeometry)) return;
        const { attributes, index } = object.geometry;
        const entries = Object.values(attributes);
        if (index !== null) entries.push(index);
        if (object instanceof InstancedMesh) {
            entries.push(object.instanceMatrix);
            if (object.instanceColor !== null) entries.push(object.instanceColor);
        }
        for (const attribute of entries) {
            const array = attribute instanceof BufferAttribute ? attribute.array
                : attribute instanceof InterleavedBufferAttribute ? attribute.data.array : null;
            if (array === null || buffers.has(array.buffer)) continue;
            buffers.add(array.buffer);
            bytes += array.buffer.byteLength;
        }
    });
    return bytes;
}
