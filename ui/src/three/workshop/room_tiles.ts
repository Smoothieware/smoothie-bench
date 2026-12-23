// External
import * as THREE from 'three';

// Ours
import type { InspectionClassification, InspectionClassifyRequest, InspectionSection, MaterialView, PrecisionWindowView, WorkpieceSummary } from '@shared-types/generated';
import { WorkpieceView } from '../WorkpieceView';
import { material_color } from '../stock_color';
import { DepositSamples } from './deposit_samples';
import { DosePoints } from '../DosePoints';
import type { Heightfield } from '../../format/heightfield';
import { PlotterStrokes } from '../PlotterStrokes';
import type { PlotterSheet } from '../../services/plotter_guards';
import type { ColumnUpdates, PartCamera } from '../WorkpieceView';
import { SurfaceCalipers } from './surface_calipers';
import { PartInspectionOverlay } from './part_inspection';
import type { InspectionPresentation } from '../../workshop/use_part_inspection';
import type { PartInspection } from '../../workshop/room_inspection';
import { STAGE_LAYER } from './stage_focus';
import { make_probe } from './caliper_probe';
import type { CaliperProbe, ProbeScene } from './caliper_probe';
import { capture_change_samples, change_surfaces, classify_surface } from './surface_changes';
import type { ServiceResult } from '../../services/result';

/** The room owns one incremental view. The simulation tab has its own update cursor. */
export interface TileFeed {
    revision: () => number;
    updates: () => ColumnUpdates;
    materials: () => readonly MaterialView[];
    camera: (root: THREE.Object3D) => PartCamera;
    reduced_motion: () => boolean;
    stop: () => void;
    display_version: () => number | null;
    comparison_identity: (piece: WorkpieceSummary, signal: AbortSignal) => Promise<ServiceResult<InspectionSection>>;
    classify: (piece: WorkpieceSummary, body: InspectionClassifyRequest, signal: AbortSignal) => Promise<ServiceResult<InspectionClassification>>;
    wake: () => void;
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
    private readonly deposits = new DepositSamples(this.view.root);
    public readonly calipers = new SurfaceCalipers(this.view);
    private readonly pending: ColumnUpdates['columns'] = new Map();
    private replacing = false;
    private regrouping = false;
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
    private overlay: PartInspectionOverlay | null = null;
    /** The read-only inspection of this stock (set by the room workpiece composable). */
    public inspection: PartInspection | null = null;
    /** The presentation drawn now (read by the development probe). */
    public presented: InspectionPresentation | null = null;
    /** Closed contour in the same part frame. The room owns and replaces the mesh. */
    public turned: { mesh: THREE.Mesh; piece: WorkpieceSummary } | null = null;
    private enabled = false;
    private comparison_serial = 0;
    private comparison_key = '';
    private comparison_request: AbortController | null = null;
    private changes: THREE.Mesh | null = null;
    /** The stock or the section changed: re-check caliper jaws once the new tiles are in. */
    private recheck = false;
    private readonly burn = new DosePoints(true);
    private readonly ink = new PlotterStrokes();
    private blank: THREE.Mesh<THREE.BoxGeometry, THREE.MeshStandardMaterial> | null = null;

    /** Probing can refine just one corner. Keep a complete blank until inspection or the first cut. */
    public use_blank(piece: WorkpieceSummary): boolean {
        if (this.gauging || this.presented || !this.stock || piece.removed_mm3 !== 0 || piece.added_mm3 !== 0
            || piece.materials_present.length !== 1) return false;
        if (this.blank) return true;
        const low = new THREE.Vector3(...piece.bounds_min_mm);
        const high = new THREE.Vector3(...piece.bounds_max_mm);
        const size = high.clone().sub(low);
        const id = piece.materials_present[0];
        const color = id === 'paper' ? 0xfffcf4 : id === 'cardboard' ? 0xc49970 : material_color(piece.materials_present);
        this.blank = new THREE.Mesh(new THREE.BoxGeometry(size.x, size.y, size.z), new THREE.MeshStandardMaterial({ color }));
        this.blank.position.addVectors(low, high).multiplyScalar(0.5);
        this.view.root.add(this.blank);
        this.dirty = true;
        return true;
    }

    /** Release the blank when solid tiles take over or the stock is removed. */
    public release_blank(): void {
        if (!this.blank) return;
        this.blank.removeFromParent();
        this.blank.geometry.dispose();
        this.blank.material.dispose();
        this.blank = null;
        this.dirty = true;
    }
    private marks_version = -1;
    private reading_marks = false;
    private next_marks_read = 0;
    private disposed = false;

    /** Coalesce motion snapshots while the previous sheet is in flight. Failed reads leave the revision pending. */
    public refresh_marks(version: number, read: () => Promise<ServiceResult<PlotterSheet | Heightfield>>): void {
        if (this.disposed || this.reading_marks || this.marks_version === version || performance.now() < this.next_marks_read) return;
        this.reading_marks = true;
        this.next_marks_read = performance.now() + 80;
        void read().then(result => {
            if (this.disposed || !result.is_ok) return;
            this.marks_version = version;
            if ('strokes' in result.value) {
                this.ink.set(result.value.strokes);
                if (!this.ink.root.parent) this.view.root.add(this.ink.root);
            } else {
                this.burn.set(result.value, this.piece.bounds_max_mm[2] + 0.04, true);
                if (!this.burn.root.parent) this.view.root.add(this.burn.root);
            }
            this.dirty = true;
            this.feed.wake();
        }).catch(() => { this.next_marks_read = performance.now() + 1000; })
            .finally(() => { this.reading_marks = false; });
    }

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
        // One extruded road may be just a few samples wide. Preserve those samples
        // on sparse printer plates even when the camera frames the whole machine.
        if (!this.stock) this.view.set_target_pixels_per_cell(0.08);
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
        if (piece.version !== this.piece.version) this.clear_changes();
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

    /** Retain the plain blank while the first tile batch arrives; the starting stock replaces it while comparing. */
    public show(enabled: boolean): boolean {
        this.enabled = enabled;
        const visible = enabled && this.ready && !(this.overlay?.hides_live ?? false);
        const contour = this.turned !== null && !this.presented && !this.gauging;
        if (this.turned) this.turned.mesh.visible = visible && contour;
        this.view.root.visible = visible && !contour;
        if (this.overlay) this.overlay.group.visible = enabled;
        return enabled && this.ready;
    }

    /** A small, serialisable summary of what inspection shows (development probe for browser checks). */
    public inspection_sample(): Record<string, unknown> | null {
        const s = this.presented, live = { ready: this.ready, enabled: this.enabled, tiles: this.view.tile_count, waiting: this.pending.size, displayed: this.feed.display_version(), version: this.piece.version, contour_version: this.turned?.mesh.visible ? this.turned.piece.version : null, root_visible: this.view.root.visible || !!this.turned?.mesh.visible };
        if (!s) return { live, presented: false };
        const image = s.section_image?.section;
        return {
            live,
            section: s.section, cap: image ? { axis: image.axis, coordinate_mm: image.coordinate_mm, quality: image.quality, version: image.version, cutoff_op: image.cutoff_op, spacing_mm: image.spacing_mm } : null,
            cap_drawn: this.overlay?.cap_visible ?? false, live_hidden: this.overlay?.hides_live ?? false, comparing: s.comparing,
            surface_change_triangles: (this.changes?.geometry.getAttribute('position').count ?? 0) / 3,
            baseline_triangles: s.baseline ? s.baseline.indices.length / 3 : 0, baseline_problem: s.baseline_problem, trace: s.trace,
            trace_records: s.trace_records.length, trace_gap: s.trace_gap, totals: s.totals, collisions: s.collisions.map(c => ({ id: c.warning_id, location: c.evidence?.location ?? null, tool: c.tool_id })),
            busy: s.busy, problem: s.problem, calipers: this.calipers.text,
        };
    }

    /** Draws an inspection presentation on this stock (read-only); `null` removes every inspection drawing. */
    public present(state: InspectionPresentation | null): void {
        this.presented = state;
        if (!state?.comparing) this.clear_changes();
        if (!state) { this.overlay?.dispose(); this.overlay = null; this.recheck = true; this.show(this.enabled); return; }
        this.overlay ??= new PartInspectionOverlay(this.view, this.frame, () => this.materials ?? []);
        this.overlay.show(state, this.piece);
        this.recheck = true;
        this.show(this.enabled);
        this.dirty = true;
    }

    /** A caliper probe around the pointer on this stock and its drawn section (view-local mm). */
    public caliper_probe(scene: ProbeScene): CaliperProbe {
        const origin = new THREE.Vector3(...this.piece.origin_in_machine_mm);
        return make_probe(scene, this.view.root, local => this.view.clip.hides(local), (ray, offset_px) => {
            if (this.overlay?.hides_live || this.presented?.section_image?.section.version !== this.piece.version) return null;
            const found = this.overlay?.section_contact(ray, part => offset_px(part.clone().sub(origin)), this.frame) ?? null;
            return found ? { ...found, point: found.point.sub(origin) } : null;
        });
    }

    /** Re-checks committed caliper jaws against the current surface and section (after a change). */
    private revalidate_calipers(): void {
        const ray = new THREE.Raycaster();
        this.view.root.updateWorldMatrix(true, true);
        const scale = this.view.root.matrixWorld.getMaxScaleOnAxis();
        const changed = this.calipers.revalidate((from, direction) => {
            ray.set(this.view.root.localToWorld(from.clone()), direction.clone().transformDirection(this.view.root.matrixWorld));
            const hit = ray.intersectObject(this.view.root, true).find(entry => (entry.object as THREE.Mesh).isMesh && entry.object.visible);
            return hit ? hit.distance / scale : null;
        }, this.overlay?.plane_key ?? null, jaw => {
            if (this.presented?.section_image?.section.version !== this.piece.version) return true;
            return this.overlay?.section_support(
                jaw.point.clone().add(new THREE.Vector3(...this.piece.origin_in_machine_mm)), jaw.kind === 'Section edge',
            ) ?? false;
        });
        if (changed) this.dirty = true;
    }

    /** The drawn live surface along a ray (room metres), ignoring what a section cuts away. */
    public surface_along(ray: THREE.Raycaster): { point: THREE.Vector3; normal: THREE.Vector3; distance: number } | null {
        if (!this.view.root.visible) return null;
        const hit = ray.intersectObject(this.view.root, true).find(entry => {
            if (!entry.object.userData.room_tile || !entry.face) return false;
            for (let at: THREE.Object3D | null = entry.object; at; at = at.parent) if (!at.visible) return false;
            const material = (entry.object as THREE.Mesh).material as THREE.Material | undefined;
            return !material?.clippingPlanes?.some(plane => plane.distanceToPoint(entry.point) < 0);
        });
        return hit?.face ? { point: hit.point, normal: hit.face.normal.clone().transformDirection(hit.object.matrixWorld), distance: hit.distance } : null;
    }

    /** Whether a section cap is drawn (calipers then measure on it too). */
    public get has_section(): boolean { return (this.overlay?.plane_key ?? null) !== null; }

    /** The trace record under a ray, as words. */
    public trace_at(ray: THREE.Raycaster): string | null {
        return this.overlay?.trace_at(ray) ?? null;
    }

    /** The collision ring under a ray, if any. */
    public collision_at(ray: THREE.Raycaster): string | null {
        return this.overlay?.collision_at(ray) ?? null;
    }

    /** A room point in this stock's part frame (the frame the simulator measures in). */
    public to_part(point: THREE.Vector3): [number, number, number] {
        this.frame.updateWorldMatrix(true, false);
        const local = this.frame.worldToLocal(point.clone());
        return [local.x, local.y, local.z];
    }

    /** A room direction in the part frame (a surface normal for the section axis). */
    public normal_to_part(normal: THREE.Vector3): [number, number, number] {
        this.frame.updateWorldMatrix(true, false);
        const inverse = this.frame.matrixWorld.clone().invert();
        const local = normal.clone().transformDirection(inverse);
        return [local.x, local.y, local.z];
    }

    /** Pitch of the stock: one wheel step of the section gauge. */
    public get pitch_mm(): number { return this.piece.full_pitch_mm; }

    /** Merge by column and stop building geometry after a frame's allowance is spent. */
    public advance(now: number): boolean {
        const revision = this.feed.revision();
        let changed = this.dirty;
        this.dirty = false;
        if (revision !== this.revision) {
            this.clear_changes();
            this.revision = revision;
            const update = this.feed.updates();
            if (update.is_cleared) {
                this.pending.clear();
                this.deposits.clear();
                // Keep the last complete surface while a new inventory is arriving.
                this.replacing = true;
            }
            for (const [key, column] of update.columns) {
                this.pending.set(key, column);
                if (!this.stock) this.deposits.update(key, column);
                if (column === null && this.stock) this.regrouping = true;
            }
            this.recheck = true;
        }
        const materials = this.feed.materials();
        if (this.materials !== materials) {
            this.materials = materials;
            this.view.set_material_table(materials);
            changed = true;
        }
        this.view.set_reduced_motion(this.feed.reduced_motion());
        const deadline = performance.now() + 4;
        // Retiring a coarse column before all of its children arrive exposes the table.
        // Commit topology changes together. Ordinary edits still stream on every frame.
        if ((this.replacing || this.regrouping) && this.feed.display_version() !== null) {
            this.view.apply({ is_cleared: this.replacing, columns: this.pending });
            this.pending.clear();
            this.replacing = this.regrouping = false;
            changed = true;
        }
        while (!this.replacing && !this.regrouping && this.pending.size > 0) {
            const columns: ColumnUpdates['columns'] = new Map();
            for (const [key, column] of this.pending) {
                columns.set(key, column);
                this.pending.delete(key);
                if (columns.size === 16) break;
            }
            this.view.apply({ is_cleared: false, columns });
            changed = true;
            if (performance.now() >= deadline) break;
        }
        if (this.recheck && this.pending.size === 0) { this.recheck = false; this.revalidate_calipers(); }
        if (this.blank && this.pending.size === 0 && this.view.tile_count > 0 && this.feed.display_version() !== null) {
            this.release_blank();
            changed = true;
        }
        const view_changed = this.view.frame(now, () => this.feed.camera(this.view.root));
        if (view_changed) this.clear_changes();
        this.update_changes();
        if (view_changed || changed) {
            this.ready = this.blank !== null || this.view.tile_count > 0;
            // Decimation, seam changes and remeshing after a cut add meshes to an existing tile group: mark each new one.
            for (const group of this.view.root.children) {
                group.traverse(node => {
                    if (node.userData.room_tile) return;
                    node.layers.enable(STAGE_LAYER);
                    node.userData.room_tile = true;
                    if (node.type === 'Box3Helper') node.raycast = () => {};
                });
            }
            return true;
        }
        return false;
    }

    /** Capture only a complete live tile revision and apply only its matching oracle response. */
    private update_changes(): void {
        const baseline = this.overlay?.baseline_surface;
        const state = this.presented;
        if (!state?.comparing || !state.baseline || !baseline || this.pending.size !== 0 || !this.ready) return;
        if (state.busy) {
            if (this.comparison_request) this.clear_changes();
            return;
        }
        const { piece, revision } = this;
        if (this.feed.display_version() !== piece.version) return;
        const key = `${piece.epoch}/${piece.version}/${revision}`;
        if (key === this.comparison_key) {
            if (this.changes) this.clip_changes(this.changes);
            return;
        }
        const baseline_spacing = state.baseline.meta.spacing_mm;
        if (typeof baseline_spacing !== 'number' || baseline_spacing <= 0) return;
        this.clear_changes();
        this.comparison_key = key;
        const request = new AbortController();
        this.comparison_request = request;
        const serial = ++this.comparison_serial;
        const current = state.section_image?.section;
        const identity = current?.version === piece.version ? Promise.resolve({ is_ok: true as const, value: current })
            : this.feed.comparison_identity(piece, request.signal);
        void identity.then(async result => {
            if (request.signal.aborted || !result.is_ok || this.feed.display_version() !== piece.version) return;
            const section = result.value;
            if (section.piece_id !== piece.id || section.epoch !== piece.epoch || section.version !== piece.version
                || section.generation !== state.baseline?.meta.generation || section.reset_op !== state.baseline?.meta.reset_op) return;
            const samples = capture_change_samples(change_surfaces(this.frame, this.view.root, baseline, piece.full_pitch_mm, baseline_spacing));
            const mesh = await classify_surface(samples, section, revision, serial,
                (body, signal) => this.feed.classify(piece, body, signal), request.signal);
            if (!mesh) return;
            if (request.signal.aborted || this.feed.display_version() !== piece.version || this.revision !== revision || !this.overlay) {
                this.dispose_changes_mesh(mesh);
                return;
            }
            this.changes = mesh;
            this.clip_changes(mesh);
            this.overlay.group.add(mesh);
            this.feed.wake();
        }).catch(() => {
            // The uncoloured starting stock remains visible when classification cannot be read.
        }).finally(() => {
            if (this.comparison_request === request) this.comparison_request = null;
        });
    }

    /** Update the world-space cut without rebuilding the classification. */
    private clip_changes(mesh: THREE.Mesh): void {
        const material = mesh.material as THREE.Material;
        const clip = this.view.clip_plane_world;
        const planes = clip ? [clip] : [];
        if ((material.clippingPlanes?.length ?? 0) !== planes.length) material.needsUpdate = true;
        material.clippingPlanes = planes;
    }

    /** Release the previous revision's mesh and cancel any request that could still publish it. */
    private clear_changes(): void {
        this.comparison_key = '';
        this.comparison_request?.abort();
        this.comparison_request = null;
        if (this.changes) this.dispose_changes_mesh(this.changes);
        this.changes = null;
    }

    /** Comparison meshes share neither geometry nor material with the normal stock view. */
    private dispose_changes_mesh(mesh: THREE.Mesh): void {
        mesh.removeFromParent();
        mesh.geometry.dispose();
        (mesh.material as THREE.Material).dispose();
    }

    /** Stop the subscription before detaching its geometry. */
    public dispose(): void {
        this.disposed = true;
        this.release_blank();
        this.ink.dispose();
        this.deposits.dispose();
        this.burn.dispose();
        this.ink.root.removeFromParent();
        this.clear_changes();
        this.feed.stop();
        this.pending.clear();
        this.calipers.clear();
        this.inspection?.dispose();
        this.inspection = null;
        this.overlay?.dispose();
        this.overlay = null;
        this.view.dispose();
    }
}
