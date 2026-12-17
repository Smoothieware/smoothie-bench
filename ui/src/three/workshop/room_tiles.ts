// External
import type * as THREE from 'three';

// Ours
import type { MaterialView, PrecisionWindowView, WorkpieceSummary } from '@shared-types/generated';
import { WorkpieceView } from '../WorkpieceView';
import type { ColumnUpdates, PartCamera } from '../WorkpieceView';
import { SurfaceCalipers } from './surface_calipers';
import { STAGE_LAYER } from './stage_focus';

/** The room owns one incremental view. The simulation tab has its own update cursor. */
export interface TileFeed {
    revision: () => number;
    updates: () => ColumnUpdates;
    materials: () => readonly MaterialView[];
    camera: (root: THREE.Object3D) => PartCamera;
    reduced_motion: () => boolean;
    stop: () => void;
}

interface TileMount {
    machine: string;
    stock: string | null;
    frame: THREE.Object3D;
    piece: WorkpieceSummary;
    feed: TileFeed;
}

/** A moving table carries one live surface. The root owns the offset, the tiles are local. */
export class RoomTiles {
    private readonly view = new WorkpieceView();
    public readonly calipers = new SurfaceCalipers(this.view);
    private readonly pending: ColumnUpdates['columns'] = new Map();
    private revision = -1;
    private materials: readonly MaterialView[] | null = null;
    private ready = false;
    private dirty = false;
    private gauging = false;
    public piece: WorkpieceSummary;
    public readonly frame: THREE.Object3D;
    private layout_key = '';
    private window_key = '';
    public readonly machine: string;
    public readonly stock: string | null;
    private readonly feed: TileFeed;

    public constructor(options: TileMount) {
        this.machine = options.machine;
        this.frame = options.frame;
        this.piece = options.piece;
        this.stock = options.stock;
        this.feed = options.feed;
        const root = this.view.root;
        root.name = 'real_workpiece';
        if (this.stock) root.userData.item_id = this.stock;
        root.visible = false;
        this.view.set_gpu_budget_bytes(96 * 1024 * 1024);
        this.layout(options.piece, null);
        options.frame.add(root);
    }

    /** Show the pitch actually sampled here, independent of the frame rate and the nominal stock pitch. */
    public inspect(point: THREE.Vector3): string | null {
        if (!this.view.root.visible) return null;
        const sample = this.view.sample_at(point);
        if (!sample) return null;
        const [x, y, z] = sample.position_mm.map(value => Number(value.toFixed(3)));
        const pitch = Number(sample.pitch_mm.toPrecision(4));
        const precision = sample.is_precision ? ' · probe window' : '';
        return `Stock X ${x}  Y ${y}  Z ${z} mm · ${pitch} mm pitch${precision}`;
    }

    /** Reveal the sampling map and committed precision windows with the height gauge. */
    public gauge(on: boolean): void {
        this.gauging = on;
        this.view.set_level_map(on);
        this.dirty = true;
    }

    /** The material palette and bottom can change while streaming a single workpiece. */
    public layout(piece: WorkpieceSummary, window: PrecisionWindowView | null): void {
        this.piece = piece;
        const key = JSON.stringify([piece.origin_in_machine_mm, piece.materials_present, piece.bounds_min_mm[2], piece.bounds_max_mm[2], piece.full_pitch_mm]);
        if (key !== this.layout_key) {
            this.view.set_layout(piece, piece.origin_in_machine_mm);
            this.layout_key = key;
            this.dirty = true;
        }
        const regions = JSON.stringify(window);
        if (regions === this.window_key) return;
        this.window_key = regions;
        this.view.set_precision_window(window);
        if (this.gauging) this.dirty = true;
    }

    /** Retain the plain blank while the first tile batch arrives. */
    public show(enabled: boolean): boolean {
        this.view.root.visible = enabled && this.ready;
        return this.view.root.visible;
    }

    /** Merge by column and stop building geometry after a frame's allowance is spent. */
    public advance(now: number): boolean {
        const revision = this.feed.revision();
        let changed = this.dirty;
        this.dirty = false;
        if (revision !== this.revision) {
            this.revision = revision;
            const update = this.feed.updates();
            if (update.is_cleared) {
                this.pending.clear();
                this.view.clear();
                changed = true;
            }
            for (const [key, column] of update.columns) this.pending.set(key, column);
        }
        const materials = this.feed.materials();
        if (this.materials !== materials) {
            this.materials = materials;
            this.view.set_material_table(materials);
            changed = true;
        }
        this.view.set_reduced_motion(this.feed.reduced_motion());
        const deadline = performance.now() + 4;
        while (this.pending.size > 0) {
            const columns: ColumnUpdates['columns'] = new Map();
            for (const [key, column] of this.pending) {
                columns.set(key, column);
                this.pending.delete(key);
                if (columns.size === 4) break;
            }
            this.view.apply({ is_cleared: false, columns });
            changed = true;
            if (performance.now() >= deadline) break;
        }
        if (this.view.frame(now, () => this.feed.camera(this.view.root)) || changed) {
            this.ready = this.view.tile_count > 0;
            // Decimation and seam changes can replace meshes independently of a tile fetch.
            for (const group of this.view.root.children) {
                if (group.userData.room_tile) continue;
                group.traverse(node => {
                    node.layers.enable(STAGE_LAYER);
                    node.userData.room_tile = true;
                    if (node.type === 'Box3Helper') node.raycast = () => {};
                });
            }
            return true;
        }
        return false;
    }

    /** Stop the subscription before detaching its geometry. */
    public dispose(): void {
        this.feed.stop();
        this.pending.clear();
        this.calipers.clear();
        this.view.dispose();
    }
}
