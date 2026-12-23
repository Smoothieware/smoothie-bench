// External
import { Group, LoadingManager, Mesh, Texture } from 'three';
import type { Material, Object3D } from 'three';

// Ours
import type { ApiService } from '../services/ApiService';

interface Placement {
    fallback: Mesh;
    scale: number;
}

/** Release resources once per decoded scene, including textures shared between its occurrences. */
function release(root: Group): void {
    const disposed = new Set<{ dispose(): void }>();
    root.traverse(node => {
        if (!(node instanceof Mesh)) return;
        disposed.add(node.geometry);
        const materials: Material[] = Array.isArray(node.material) ? node.material : [node.material];
        for (const material of materials) {
            disposed.add(material);
            for (const value of Object.values(material)) if (value instanceof Texture) disposed.add(value);
        }
    });
    for (const asset of disposed) asset.dispose();
}

/** Resolve one stored upload through the same board-independent route as the mesh library. */
async function decode(options: { api: ApiService; path: string; signal: AbortSignal }): Promise<Group> {
    const { api, path, signal } = options;
    const match = /^([a-z0-9_]+)\/([a-fA-F0-9]+)\.glb$/.exec(path);
    if (!match) throw new Error('Unsupported machine mesh path');
    const result = await api.request_bytes(`/machines/${match[1]}/meshes/${match[2]}`, signal);
    if (!result.is_ok) throw new Error(result.error.message);
    const data = result.value.bytes;
    if (data.byteLength > 50 * 1024 * 1024 || new DataView(data).getUint32(0, true) !== 0x46546c67) {
        throw new Error('Invalid or oversized machine mesh');
    }
    const manager = new LoadingManager();
    manager.setURLModifier(url => {
        if (!url.startsWith('blob:')) throw new Error('Machine meshes must embed their resources');
        return url;
    });
    const { GLTFLoader } = await import('three/examples/jsm/loaders/GLTFLoader.js');
    const model = await new GLTFLoader(manager).parseAsync(data, '');
    if (model.animations.length || !model.scene.getObjectByProperty('isMesh', true)) {
        release(model.scene);
        throw new Error('Expected a rigid machine part');
    }
    return model.scene;
}

/** One machine revision owns its loads. Copies share buffers until that revision leaves the view. */
export class MachineMeshes {
    private readonly pending = new Map<string, Placement[]>();
    private readonly decoded: Group[] = [];
    private readonly lifetime = new AbortController();
    private loading: Promise<string[]> | null = null;

    /** Collect occurrences before fetching any files. */
    public add(fallback: Mesh, file: { path: string; scale: number }): void {
        const entries = this.pending.get(file.path) ?? [];
        entries.push({ fallback, scale: file.scale });
        this.pending.set(file.path, entries);
    }

    /** Count unresolved occurrences, including failed loads. */
    public get count(): number {
        let total = 0;
        for (const list of this.pending.values()) total += list.length;
        return total;
    }

    /** Share in-flight requests and retry only failed resources on the next call. */
    public load(api: ApiService): Promise<string[]> {
        this.loading ??= this.resolve(api).finally(() => { this.loading = null; });
        return this.loading;
    }

    /** Sequential decoding bounds peak memory when machines have many large parts. */
    private async resolve(api: ApiService): Promise<string[]> {
        const failures: string[] = [];
        const { signal } = this.lifetime;
        for (const [path, occurrences] of this.pending) {
            if (signal.aborted) break;
            try {
                const asset = await decode({ api, path, signal });
                if (this.lifetime.signal.aborted) {
                    release(asset);
                    break;
                }
                this.decoded.push(asset);
                for (const placement of occurrences) this.attach(placement, asset);
                this.pending.delete(path);
            } catch (error: unknown) {
                if (!this.lifetime.signal.aborted) failures.push(`${path}: ${String(error)}`);
            }
        }
        return failures;
    }

    /** Preserve legacy mesh coordinate units and per-part scale, matching bench_render. */
    private attach({ fallback, scale }: Placement, asset: Object3D): void {
        const holder = new Group();
        holder.matrixAutoUpdate = false;
        holder.matrix.copy(fallback.matrix);
        holder.name = fallback.name;
        holder.userData = { ...fallback.userData };
        const instance = asset.clone();
        instance.scale.multiplyScalar(scale);
        holder.add(instance);
        fallback.parent?.add(holder);
        fallback.removeFromParent();
    }

    /** Cancel unfinished reads and free each original exactly once. */
    public dispose(): void {
        this.lifetime.abort();
        this.pending.clear();
        for (const asset of this.decoded) release(asset);
        this.decoded.length = 0;
    }
}
