// External
import * as THREE from 'three';

/**
 * Prototype pattern for shop-item models: the first build of a model is kept as a template and every later copy is a
 * clone that shares its geometry (the costly part: rounded boxes, lathes, tubes) but has its own materials, so a
 * highlight or a lit lamp on one item never shows on another. Only models without per-copy state are templated: one
 * whose nodes carry functions in `userData` (a dial indicator closing over its needle) or texture maps (a readout drawn
 * at run time) is built fresh each time, exactly as before.
 *
 * Template geometries are marked `userData.shared` so disposing a copy leaves them alive; the template set is bounded
 * by the number of distinct models in the catalogue.
 */
export class ModelTemplates {
    private readonly templates = new Map<string, THREE.Group | null>();
    public hits = 0;
    public misses = 0;

    /** A copy of the model stored under `key`, building it with `build` the first time (null when `build` gives null). */
    public copy(key: string, build: () => THREE.Group | null): THREE.Group | null {
        const known = this.templates.get(key);
        if (known === null) { this.misses += 1; return build(); } // Not templatable: always fresh.
        if (known !== undefined) { this.hits += 1; return clone_sharing_geometry(known); }
        this.misses += 1;
        const built = build();
        if (built === null || !is_templatable(built)) { this.templates.set(key, null); return built; }
        built.traverse(node => { if (node instanceof THREE.Mesh) node.geometry.userData.shared = true; });
        this.templates.set(key, built);
        return clone_sharing_geometry(built);
    }
}

/** True when every node's user data is plain data and no material draws a texture. */
export function is_templatable(root: THREE.Object3D): boolean {
    let ok = true;
    root.traverse(node => {
        if (!ok) return;
        if (!is_plain(node.userData)) ok = false;
        if (node instanceof THREE.Mesh || node instanceof THREE.Sprite || node instanceof THREE.Line || node instanceof THREE.Points) {
            for (const material of [node.material as THREE.Material | THREE.Material[]].flat()) {
                if ((material as THREE.Material & { map?: THREE.Texture | null }).map) ok = false;
            }
            if (node instanceof THREE.Sprite) ok = false;
        }
    });
    return ok;
}

/** True for values `Object3D.clone` copies faithfully (it copies user data through JSON). */
function is_plain(value: unknown): boolean {
    if (value === null || ['string', 'number', 'boolean'].includes(typeof value)) return true;
    if (Array.isArray(value)) return value.every(is_plain);
    if (typeof value !== 'object' || Object.getPrototypeOf(value) !== Object.prototype) return false;
    return Object.values(value as Record<string, unknown>).every(is_plain);
}

/**
 * Deep copy of the object tree that shares geometry and gives the copy its own materials (one clone per template
 * material, so meshes sharing a material in the template still share one in the copy). User data is copied as a
 * structured clone of plain values, as `Object3D.clone` does.
 */
export function clone_sharing_geometry(template: THREE.Group): THREE.Group {
    const copy = template.clone(true);
    const materials = new Map<THREE.Material, THREE.Material>();
    const own = (material: THREE.Material): THREE.Material => {
        if (material.userData.shared) return material;
        let found = materials.get(material);
        if (found === undefined) { found = material.clone(); materials.set(material, found); }
        return found;
    };
    copy.traverse(node => {
        if (node instanceof THREE.Mesh || node instanceof THREE.Line || node instanceof THREE.Points) node.material = Array.isArray(node.material) ? node.material.map(own) : own(node.material as THREE.Material);
    });
    return copy;
}
