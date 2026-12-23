// External
import * as THREE from 'three';

// Ours
import { bake_tree, revive_tree, same_bake, type BakedTree } from './model_bake';

/**
 * Prototype pattern for shop-item models: the first build of a model is kept as a template and every later copy is a
 * clone that shares its geometry (the costly part: rounded boxes, lathes, tubes) but has its own materials, so a
 * highlight or a lit lamp on one item never shows on another. Only models without per-copy state are templated: one
 * whose nodes carry functions in `userData` (a dial indicator closing over its needle) or texture maps (a readout drawn
 * at run time) is built fresh each time, exactly as before.
 *
 * Template geometries are marked `userData.shared` so disposing a copy leaves them alive; the template set is bounded
 * by the number of distinct models in the catalogue.
 *
 * Once connected to `TemplateBakes`, templates also last between visits: a stored bake is restored instead of built,
 * then built again in idle time and compared byte for byte, so a model whose code changed is replaced (and the room
 * rebuilt) within a moment; a newly built template is baked and stored in idle time.
 */
export class ModelTemplates {
    private readonly templates = new Map<string, THREE.Group | null>();
    private bakes: TemplateBakes | null = null;
    public hits = 0;
    public misses = 0;
    /** Templates restored from a stored bake (development counter and tests). */
    public restored = 0;

    /** Starts (or, with null, stops) keeping templates between visits. */
    public connect(bakes: TemplateBakes | null): void { this.bakes = bakes; }

    /** Stops keeping templates between visits, unless a newer room has connected its own link since. */
    public release(bakes: TemplateBakes): void { if (this.bakes === bakes) this.bakes = null; }

    /** A copy of the model stored under `key`, building it with `build` the first time (null when `build` gives null). */
    public copy(key: string, build: () => THREE.Group | null): THREE.Group | null {
        const known = this.templates.get(key);
        if (known === null) { this.misses += 1; return build(); } // Not templatable: always fresh.
        if (known !== undefined) { this.hits += 1; return clone_sharing_geometry(known); }
        this.misses += 1;
        const restored = this.restore(key, build);
        const built = restored ?? build();
        if (built === null || !is_templatable(built)) { this.templates.set(key, null); return built; }
        mark_shared(built);
        this.templates.set(key, built);
        const bakes = this.bakes;
        if (restored === null && bakes !== null) bakes.later(`bake:${key}`, () => { const baked = bake_tree(built); if (baked !== null) bakes.save(key, baked); });
        return clone_sharing_geometry(built);
    }

    /** The template a stored bake describes (its check against a fresh build queued), or null. */
    private restore(key: string, build: () => THREE.Group | null): THREE.Group | null {
        const bakes = this.bakes;
        const stored = bakes?.stored(key);
        if (bakes === null || stored === undefined) return null;
        try {
            const template = revive_tree(stored);
            this.restored += 1;
            bakes.later(`check:${key}`, () => this.check(key, build, stored));
            return template;
        } catch (error) {
            console.warn('Warning in model_templates.ts:restore, a stored model was unreadable and is built instead', error);
            return null;
        }
    }

    /** Builds the model again and keeps the stored bake only if it is byte-identical; otherwise swaps the template in. */
    private check(key: string, build: () => THREE.Group | null, stored: BakedTree): void {
        const bakes = this.bakes;
        if (bakes === null || this.templates.get(key) === undefined) return;
        const fresh = build();
        const is_kept = fresh !== null && is_templatable(fresh);
        if (is_kept) mark_shared(fresh);
        const baked = is_kept ? bake_tree(fresh) : null;
        if (baked !== null && same_bake(baked, stored)) return;
        this.templates.set(key, is_kept ? fresh : null);
        bakes.save(key, baked); // Null forgets a stored model that can no longer be baked.
        bakes.stale();
    }
}

/** How templates are kept between visits: stored bakes, saving, idle scheduling and a rebuild request. */
export interface TemplateBakes {
    /** The stored bake of a model key, if any. */
    stored(key: string): BakedTree | undefined;
    /** Stores a bake (in the background); null forgets the stored one. */
    save(key: string, baked: BakedTree | null): void;
    /** Runs a job in idle time; the same key replaces a waiting job. */
    later(key: string, job: () => void): void;
    /** A stored model no longer matched its code and was replaced: the room should be rebuilt. */
    stale(): void;
}

/** Marks a template's geometries as shared by its copies (never disposed with one). */
function mark_shared(template: THREE.Group): void {
    template.traverse(node => { if (node instanceof THREE.Mesh) node.geometry.userData.shared = true; });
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
