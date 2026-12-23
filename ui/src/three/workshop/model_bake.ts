/**
 * A built model as plain data that IndexedDB stores directly: the node tree (names, transforms, flags, user data), each
 * shared geometry once as raw typed arrays, and each shared material as its Three.js JSON. Restoring copies no numbers
 * through JSON and generates nothing, so a stored model comes back in a fraction of its build time.
 *
 * Only what is certain to come back identical is baked: groups, plain objects and meshes with one material, plain
 * buffer attributes, materials without textures or shader hooks. Anything else (lines, sprites, instancing, morph
 * targets, textures, custom render callbacks) makes `bake_tree` answer null and the model is simply built as before.
 */

// External
import * as THREE from 'three';

/** One node in tree order; `parent` is the index of an earlier node (-1 for the root). */
export interface BakedNode {
    kind: 'group' | 'object' | 'mesh';
    parent: number;
    name: string;
    /** Position, quaternion and scale (10 numbers), restored exactly; `matrix` too, for nodes that do not recompute it. */
    trs: number[];
    matrix: number[];
    matrix_auto: boolean;
    visible: boolean;
    cast_shadow: boolean;
    receive_shadow: boolean;
    frustum_culled: boolean;
    render_order: number;
    layers: number;
    user_data: unknown;
    geometry: number;
    material: number;
}

type AttributeArray = Float32Array | Uint32Array | Uint16Array | Uint8Array | Int32Array | Int16Array | Int8Array;

/** One geometry: its attributes as typed arrays, index, groups and draw range. */
export interface BakedGeometry {
    attributes: { name: string; array: AttributeArray; item_size: number; normalized: boolean }[];
    index: AttributeArray | null;
    groups: { start: number; count: number; material_index: number }[];
    draw_range: [number, number];
    user_data: unknown;
}

/** A whole baked model. */
export interface BakedTree {
    version: number;
    nodes: BakedNode[];
    geometries: BakedGeometry[];
    materials: Record<string, unknown>[];
}

/** Bumped when the layout above changes, so older entries are ignored. */
export const BAKE_VERSION = 2;

const ARRAY_TYPES = [Float32Array, Uint32Array, Uint16Array, Uint8Array, Int32Array, Int16Array, Int8Array];

/** True for a material property that would need a texture or a GPU-side object to come back. */
function has_texture(material: THREE.Material): boolean {
    return Object.values(material).some(value => value instanceof THREE.Texture);
}

/** The kind of a node this format restores exactly, or null. */
function kind_of(node: THREE.Object3D): BakedNode['kind'] | null {
    if (node.onBeforeRender !== THREE.Object3D.prototype.onBeforeRender || node.onAfterRender !== THREE.Object3D.prototype.onAfterRender) return null;
    if (node.constructor === THREE.Group) return 'group';
    if (node.constructor === THREE.Object3D) return 'object';
    if (node.constructor === THREE.Mesh) return 'mesh';
    return null;
}

/** The plain data of a model, or null when part of it cannot be restored exactly. Arrays are referenced, not copied. */
export function bake_tree(root: THREE.Object3D): BakedTree | null {
    if ((root.constructor as unknown) !== THREE.Group) return null;
    const nodes: BakedNode[] = [];
    const geometries: BakedGeometry[] = [];
    const materials: Record<string, unknown>[] = [];
    const geometry_index = new Map<THREE.BufferGeometry, number>();
    const material_index = new Map<THREE.Material, number>();
    const node_index = new Map<THREE.Object3D, number>();
    let ok = true;
    root.traverse(node => {
        if (!ok) return;
        const kind = kind_of(node);
        if (kind === null) { ok = false; return; }
        let geometry = -1;
        let material = -1;
        if (node instanceof THREE.Mesh) {
            const baked_geometry = geometry_index.get(node.geometry) ?? bake_geometry(node.geometry, geometries, geometry_index);
            const baked_material = Array.isArray(node.material) ? null : material_index.get(node.material) ?? bake_material(node.material, materials, material_index);
            if (baked_geometry === null || baked_material === null) { ok = false; return; }
            geometry = baked_geometry;
            material = baked_material;
        }
        const user_data = plain_copy(node.userData);
        if (user_data === undefined) { ok = false; return; }
        node.updateMatrix();
        node_index.set(node, nodes.length);
        nodes.push({
            kind, parent: node === root ? -1 : node_index.get(node.parent!) ?? -1, name: node.name,
            trs: [...node.position.toArray(), ...node.quaternion.toArray(), ...node.scale.toArray()], matrix: [...node.matrix.elements], matrix_auto: node.matrixAutoUpdate, visible: node.visible,
            cast_shadow: node.castShadow, receive_shadow: node.receiveShadow, frustum_culled: node.frustumCulled,
            render_order: node.renderOrder, layers: node.layers.mask, user_data, geometry, material,
        });
    });
    return ok ? { version: BAKE_VERSION, nodes, geometries, materials } : null;
}

/** Adds one geometry; null when it has interleaved, morph or unusual attributes. */
function bake_geometry(geometry: THREE.BufferGeometry, out: BakedGeometry[], index: Map<THREE.BufferGeometry, number>): number | null {
    if (Object.keys(geometry.morphAttributes).length > 0) return null;
    const attributes: BakedGeometry['attributes'] = [];
    for (const [name, attribute] of Object.entries(geometry.attributes)) {
        if (!(attribute instanceof THREE.BufferAttribute) || !ARRAY_TYPES.some(type => attribute.array instanceof type)) return null;
        attributes.push({ name, array: attribute.array as AttributeArray, item_size: attribute.itemSize, normalized: attribute.normalized });
    }
    const user_data = plain_copy(geometry.userData);
    if (user_data === undefined) return null;
    const index_array = geometry.index?.array ?? null;
    if (index_array !== null && !(index_array instanceof Uint16Array || index_array instanceof Uint32Array)) return null;
    out.push({
        attributes, index: index_array,
        groups: geometry.groups.map(group => ({ start: group.start, count: group.count, material_index: group.materialIndex ?? 0 })),
        draw_range: [geometry.drawRange.start, geometry.drawRange.count], user_data,
    });
    index.set(geometry, out.length - 1);
    return out.length - 1;
}

/** A copy of user data that survives storage unchanged (plain JSON values only), or undefined (functions, objects with classes). */
function plain_copy(data: Record<string, unknown>): unknown {
    try {
        const text = JSON.stringify(data, (_key, value: unknown) => {
            if (value === undefined || typeof value === 'function' || typeof value === 'symbol' || typeof value === 'bigint') throw new Error('not plain');
            if (typeof value === 'number' && (!Number.isFinite(value) || Object.is(value, -0))) throw new Error('not exact in JSON');
            if (typeof value === 'object' && value !== null && !Array.isArray(value) && Object.getPrototypeOf(value) !== Object.prototype) throw new Error('not plain');
            return value;
        });
        return JSON.parse(text) as unknown;
    } catch {
        return undefined;
    }
}

/** Adds one material as its JSON (no uuid, so two bakes of the same model compare equal); null when it cannot come back. */
function bake_material(material: THREE.Material, out: Record<string, unknown>[], index: Map<THREE.Material, number>): number | null {
    if (material instanceof THREE.ShaderMaterial || has_texture(material) || material.onBeforeCompile !== THREE.Material.prototype.onBeforeCompile) return null;
    const json = material.toJSON() as unknown as Record<string, unknown>;
    delete json.uuid;
    delete json.metadata;
    out.push(json);
    index.set(material, out.length - 1);
    return out.length - 1;
}

/** The model a bake describes, with fresh geometries and materials (throws on malformed data). */
export function revive_tree(baked: BakedTree): THREE.Group {
    const loader = new THREE.MaterialLoader();
    const materials = baked.materials.map(json => loader.parse(json));
    const geometries = baked.geometries.map(data => {
        const geometry = new THREE.BufferGeometry();
        for (const attribute of data.attributes) geometry.setAttribute(attribute.name, new THREE.BufferAttribute(attribute.array, attribute.item_size, attribute.normalized));
        if (data.index !== null) geometry.setIndex(new THREE.BufferAttribute(data.index, 1));
        for (const group of data.groups) geometry.addGroup(group.start, group.count, group.material_index);
        geometry.setDrawRange(data.draw_range[0], data.draw_range[1]);
        geometry.userData = structuredClone(data.user_data) as Record<string, unknown>;
        return geometry;
    });
    const built: THREE.Object3D[] = [];
    for (const node of baked.nodes) {
        const object = node.kind === 'mesh' ? new THREE.Mesh(geometries[node.geometry], materials[node.material])
            : node.kind === 'group' ? new THREE.Group() : new THREE.Object3D();
        object.name = node.name;
        object.position.fromArray(node.trs, 0);
        object.quaternion.fromArray(node.trs, 3);
        object.scale.fromArray(node.trs, 7);
        object.matrix.fromArray(node.matrix);
        object.matrixAutoUpdate = node.matrix_auto;
        object.visible = node.visible;
        object.castShadow = node.cast_shadow;
        object.receiveShadow = node.receive_shadow;
        object.frustumCulled = node.frustum_culled;
        object.renderOrder = node.render_order;
        object.layers.mask = node.layers;
        object.userData = structuredClone(node.user_data) as Record<string, unknown>;
        if (node.parent >= 0) built[node.parent]!.add(object);
        built.push(object);
    }
    const root = built[0];
    if (!(root instanceof THREE.Group)) throw new Error('A baked model must start with a group');
    return root;
}

/** True when two bakes describe the same model to the byte (the check that a stored model still matches the code). */
export function same_bake(a: BakedTree, b: BakedTree): boolean {
    if (a.version !== b.version || a.geometries.length !== b.geometries.length) return false;
    if (JSON.stringify([a.nodes, a.materials]) !== JSON.stringify([b.nodes, b.materials])) return false;
    return a.geometries.every((geometry, i) => {
        const other = b.geometries[i]!;
        if (JSON.stringify([geometry.groups, geometry.draw_range, geometry.user_data]) !== JSON.stringify([other.groups, other.draw_range, other.user_data])) return false;
        if (!same_array(geometry.index, other.index) || geometry.attributes.length !== other.attributes.length) return false;
        return geometry.attributes.every((attribute, j) => {
            const twin = other.attributes[j]!;
            return attribute.name === twin.name && attribute.item_size === twin.item_size && attribute.normalized === twin.normalized && same_array(attribute.array, twin.array);
        });
    });
}

/** Byte equality of two typed arrays of the same type (or both null). */
function same_array(a: AttributeArray | null, b: AttributeArray | null): boolean {
    if (a === null || b === null) return a === b;
    if (a.constructor !== b.constructor || a.byteLength !== b.byteLength) return false;
    const x = new Uint8Array(a.buffer, a.byteOffset, a.byteLength);
    const y = new Uint8Array(b.buffer, b.byteOffset, b.byteLength);
    for (let i = 0; i < x.length; i += 1) if (x[i] !== y[i]) return false;
    return true;
}

/** True when stored data has the shape of this version's bake (checked before restoring anything). */
export function is_baked_tree(data: unknown): data is BakedTree {
    if (typeof data !== 'object' || data === null) return false;
    const tree = data as Partial<BakedTree>;
    return tree.version === BAKE_VERSION && Array.isArray(tree.nodes) && tree.nodes.length > 0 && Array.isArray(tree.geometries) && Array.isArray(tree.materials);
}

/** A short key for a long text (53-bit cyrb53 hash plus length); a collision only costs one wrong restore until the idle check. */
export function text_key(text: string): string {
    let h1 = 0xdeadbeef;
    let h2 = 0x41c6ce57;
    for (let i = 0; i < text.length; i += 1) {
        const code = text.charCodeAt(i);
        h1 = Math.imul(h1 ^ code, 2654435761);
        h2 = Math.imul(h2 ^ code, 1597334677);
    }
    h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909);
    h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909);
    return `${(4294967296 * (2097151 & h2) + (h1 >>> 0)).toString(36)}-${text.length.toString(36)}`;
}
