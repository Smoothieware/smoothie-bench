// External
import * as THREE from 'three';
import { onBeforeUnmount, shallowRef, watch } from 'vue';

// Ours
import type { Snapshot, WorkpieceSummary } from '@shared-types/generated';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import { RoomTiles } from '../three/workshop/room_tiles';
import { create_workpiece_tracker } from '../stores/workpiece';
import { material_color } from '../three/stock_color';
import type { use_workshop_store } from '../stores/workshop';
import type { MachineAccess } from './machine_contents';
import { printed_shape, requires_mounted_stock, workpiece_id_of } from './machine_work';
import { room_probes } from './room_probes';
import { room_view_hint } from './room_view_hint';
import { held_text, live_pace } from './held_simulation';
import { mounted_on } from './links';
import { inspection_readout, room_inspection } from './room_inspection';

/** A room export is only a display approximation. Keep the simulator's authoritative pitch unchanged. */
export function surface_level(piece: WorkpieceSummary, focused: boolean): number {
    const span = Math.max(...piece.bounds_max_mm.map((high, axis) => high - piece.bounds_min_mm[axis]));
    const cells = span / piece.full_pitch_mm;
    return Number.isFinite(cells) ? Math.min(6, Math.max(0, Math.ceil(Math.log2(cells / (focused ? 480 : 200))))) : 0;
}

interface Display {
    session: string;
    key: string;
    frame: THREE.Object3D;
    version: number;
    level: number;
    next_read: number;
    pending: AbortController | null;
    problem: string | null;
    tracker?: ReturnType<typeof create_workpiece_tracker>;
    streaming?: boolean;
    tiles?: RoomTiles;
    inspected_version?: number;
    turning?: boolean;
    contour_candidate?: number;
    contour_due?: number;
}


interface Observation {
    machine: string;
    session: string;
    snapshot: Snapshot;
}

/** Use the motion snapshot, not another list request per machine. Never block movement on a surface export. */
export function use_room_workpiece(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, services: MachineAccess['services']) {
    const shown = new Map<string, Display>();
    const camera = room_view_hint(services.ws);
    const probes = room_probes(services.ws);
    const feedback = shallowRef<{ id: string; text: string } | null>(null);
    let active_export: AbortController | null = null;
    let disposed = false;

    /** The room is a separate consumer from the developer canvas. Never drain its pending updates. */
    function focus(room: WorkshopScene, observation: Observation, entry: Display, stock: string | null): void {
        const { machine, session, snapshot } = observation;
        const piece = snapshot.workpiece;
        if (!piece || !room.view || room.view.item_id !== machine) return;
        if (room.parts.focused !== machine) {
            const tracker = create_workpiece_tracker(true);
            // Tile workers may finish after the last motion snapshot, while the room is asleep.
            const stop_waking = watch([tracker.revision, tracker.in_flight_count, tracker.materials], () => room.wake());
            services.ws.connect();
            entry.streaming = false;
            entry.tracker = tracker;
            const tiles = new RoomTiles({
                machine, stock, frame: entry.frame, piece,
                feed: {
                    revision: () => tracker.revision.value,
                    display_version: tracker.display_version,
                    comparison_identity: (shown, signal) => services.workpieces.inspection_section(session, shown.id, {
                        axis: 'z', coordinate_mm: shown.bounds_min_mm[2] + shown.origin_in_machine_mm[2], source: 'current', quality: 'preview', epoch: shown.epoch,
                    }, signal),
                    classify: (shown, body, signal) => services.workpieces.inspection_classify(session, shown.id, body, signal),
                    wake: () => room.wake(),
                    updates: tracker.take_updates,
                    materials: () => tracker.materials.value,
                    camera: root => room.eye.in_frame(root, room.canvas),
                    reduced_motion: () => room.eye.is_reduced_motion,
                    stop: () => {
                        stop_waking();
                        tracker.stop();
                        room.rail.show_gauge_reading(null);
                        entry.tracker = undefined;
                        entry.tiles = undefined;
                    },
                },
            });
            tiles.inspection = room_inspection(services, state => {
                tiles.present(state.section || state.comparing || state.trace || state.collisions.length > 0 ? state : null);
                const plane = state.section;
                const measured = state.section_image?.section.coordinate_mm;
                room.rail.show_gauge_reading(plane ? `${plane.axis.toUpperCase()} ${(measured ?? plane.coordinate_mm).toFixed(2)} mm` : null);
                room.wake();
            });
            entry.tiles = tiles;
            room.parts.focus(tiles);
            room.sync_parts();
        }
        const plotting = room.models.has_process(machine, 'plotting');
        const laser = room.models.has_process(machine, 'laser');
        if (entry.streaming) entry.tracker?.apply_summary(piece, 'snapshot');
        else {
            // Warm solid tiles before the first tool contact. Paper only needs the ink layer.
            const blank = is_rectangular_stock(stock) && entry.tiles?.use_blank(piece);
            if (!blank || !plotting) {
                entry.tracker?.start(services, session, piece);
                entry.streaming = true;
            }
        }
        if (plotting) {
            entry.tiles?.refresh_marks(piece.version, () => services.workpieces.plotter_strokes(session, piece.id));
        } else if (laser && piece.version > 0) {
            entry.tiles?.refresh_marks(piece.version, () => services.workpieces.dose_map(session, piece.id, 'mark'));
        }
        const inspection = entry.tiles?.inspection;
        if (inspection) {
            inspection.target({
                session, piece, generation: snapshot.generation,
                paused: snapshot.session.is_paused, time_us: snapshot.sim_time_us,
            });
            if (piece.version !== entry.inspected_version) inspection.stock_changed();
            entry.inspected_version = piece.version;
        }
        const resolution = snapshot.resolution;
        room.parts.layout(piece, resolution?.workpiece_id === piece.id ? resolution.precision_window : null);
    }

    /** A coarse volume estimate can differ from a flat sheet's nominal volume. Use the actual stock shape. */
    function is_rectangular_stock(stock: string | null): boolean {
        const item = store.items.find(candidate => candidate.item_id === stock);
        return !!item && !printed_shape(item) && store.catalogue.some(product => product.id === item.catalogue_id && (product.visual?.shape === 'sheet' || product.visual?.shape === 'box'));
    }

    /** Never let a departed board or a replaced part finish an old request into the room. */
    function drop(machine: string): void {
        if (feedback.value?.id === machine) feedback.value = null;
        const entry = shown.get(machine);
        if (!entry) return;
        shown.delete(machine);
        scene()?.chips.forget_reading(machine);
        entry.pending?.abort();
        scene()?.parts.drop(machine);
        scene()?.wake();
    }

    /** At most one export in flight for the entire room. A new snapshot can supersede an in-flight version. */
    async function read(observation: Observation, entry: Display, level: number): Promise<void> {
        const { session, machine, snapshot } = observation;
        const piece = snapshot.workpiece;
        const room = scene();
        if (!piece || !room || active_export) return;
        const request = new AbortController();
        active_export = entry.pending = request;
        try {
            const result = entry.turning
                ? await services.workpieces.contour(session, piece, request.signal)
                : await services.workpieces.surface(session, piece.id, { level, signal: request.signal });
            if (disposed || entry !== shown.get(machine) || scene() !== room || entry.frame !== room.models.part_frame(machine)) return;
            if (!result.is_ok) { entry.problem = result.error.message; return; }
            const stock = store.items.find(item => item.kind === 'stock' && mounted_on(item) === machine && workpiece_id_of(item.item_id) === piece.id);
            if (requires_mounted_stock(piece.id, machine) && !stock) { drop(machine); return; }
            if (!room.parts.install({ machine, stock: stock?.item_id ?? null, frame: entry.frame, piece, turning: entry.turning, bytes: result.value.bytes })) {
                entry.problem = 'No surface at this display pitch.';
                return;
            }
            entry.problem = null;
            entry.version = piece.version;
            entry.level = level;
            room.sync_parts();
            room.wake();
        } catch (error) {
            if (!request.signal.aborted) entry.problem = error instanceof Error ? error.message : 'Cannot display the part.';
        } finally {
            entry.pending = active_export = null;
            entry.next_read = performance.now() + (entry.turning ? 1000 : entry.problem ? 30_000 : 10_000);
        }
    }

    /** Identity includes the origin because a translation need not change the edit version. */
    function update(observation: Observation): void {
        const { machine, session, snapshot } = observation;
        const room = scene();
        if (disposed || !room) return;
        const focused = room.view?.kind === 'machine' && room.view.item_id === machine;
        const piece = snapshot.workpiece;
        const frame = room.models.part_frame(machine);
        const held = held_text(live_pace(snapshot));
        if (focused) {
            probes.look(room, observation);
            camera.look(room, machine, session);
        }
        const stock = piece && requires_mounted_stock(piece.id, machine) ? store.items.find(item => item.kind === 'stock'
            && mounted_on(item) === machine && workpiece_id_of(item.item_id) === piece.id) : null;
        if (!piece || !frame || stock === undefined || (piece.volume_mm3 <= 0 && !stock && !focused)) {
            drop(machine);
            if (focused && held) feedback.value = { id: machine, text: held };
            return;
        }
        const key = JSON.stringify([session, snapshot.generation, piece.id, piece.epoch, piece.origin_in_machine_mm, !!stock && piece.volume_mm3 <= 0]);
        let entry = shown.get(machine);
        if (!entry || entry.key !== key || entry.frame !== frame) {
            drop(machine);
            entry = { session, key, frame, version: -1, level: -1, next_read: 0, pending: null, problem: null };
            const catalogue_id = store.items.find(item => item.item_id === machine)?.catalogue_id;
            entry.turning = !!catalogue_id && store.catalogue.some(product => product.id === catalogue_id && product.tags.includes('lathe'));
            shown.set(machine, entry);
        }
        if (piece.volume_mm3 <= 0 && stock) {
            room.parts.empty(machine, stock.item_id);
            if (focused) feedback.value = { id: machine, text: held ?? 'No solid material remains.' };
            return;
        }
        const counter = piece.milling_removed_mm3;
        if (counter !== null && counter !== undefined && Number.isFinite(counter) && !snapshot.session.is_paused && snapshot.session.state === 'running') {
            room.chips.observe(machine, {
                session: key, counter, version: piece.version, tip: piece.milling_tip_part_mm ?? null,
                origin: piece.origin_in_machine_mm, color: material_color(piece.materials_present),
                bounds: { min: piece.bounds_min_mm, max: piece.bounds_max_mm },
            }, focused);
        } else room.chips.forget_reading(machine);
        if (focused) {
            focus(room, observation, entry, stock?.item_id ?? null);
            const error = entry.tracker?.last_problem.value?.message ?? entry.problem;
            const inspection = entry.tiles?.inspection;
            const readout = inspection && piece ? inspection_readout(inspection.state, piece) : null;
            const text = held ?? (error ? `Live surface delayed. ${error}` : readout);
            if (feedback.value?.id !== machine || feedback.value?.text !== text) feedback.value = text ? { id: machine, text } : null;
            // Keep a surface fallback for failed tile reads, without competing with a healthy stream.
            // A Z heightfield looks along the spindle. It hides grooves behind the next shoulder.
            if (!error && !(entry.turning && piece.removed_mm3 > 0)) return;
            if (entry.turning && !error) {
                // A changing tile store cannot supply a consistent contour. Coalesce rapid cuts and
                // request the closed surface only once the live tiles have reached this revision.
                if (entry.contour_candidate !== piece.version) {
                    entry.contour_candidate = piece.version;
                    entry.contour_due = performance.now() + 250;
                }
                if (entry.tracker?.display_version() !== piece.version || performance.now() < (entry.contour_due ?? 0)) return;
            }
        }
        if (held || active_export || (room.view && !focused)) return;
        const level = entry.turning ? 0 : surface_level(piece, focused);
        if (entry.version === piece.version && entry.level >= 0 && entry.level <= level) return;
        if (performance.now() < entry.next_read && !(focused && entry.level > level && !entry.problem)) return;
        void read(observation, entry, level);
    }

    /** Power off, removal and leaving the close view release their respective state. */
    function reconcile(powered: ReadonlyMap<string, string>): void {
        for (const [id, entry] of shown) if (powered.get(id) !== entry.session) drop(id);
        const view = scene()?.view;
        probes.retain(view?.kind === 'machine' ? view.item_id : null, powered);
        if (view?.kind !== 'machine' || !powered.has(view.item_id)) {
            camera.clear();
            feedback.value = null;
        }
    }

    onBeforeUnmount(() => {
        disposed = true;
        probes.clear();
        camera.clear();
        for (const id of shown.keys()) drop(id);
    });
    return { update, reconcile, drop, feedback };
}
