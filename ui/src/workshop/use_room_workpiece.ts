// External
import * as THREE from 'three';
import { onBeforeUnmount, shallowRef } from 'vue';

// Ours
import type { Snapshot, WorkpieceSummary } from '@shared-types/generated';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import { RoomTiles } from '../three/workshop/room_tiles';
import { create_workpiece_tracker } from '../stores/workpiece';
import { material_color } from '../three/stock_color';
import type { use_workshop_store } from '../stores/workshop';
import type { MachineAccess } from './machine_contents';
import { workpiece_id_of } from './machine_work';
import { room_probes } from './room_probes';
import { room_view_hint } from './room_view_hint';
import { held_text, live_pace } from './held_simulation';
import { mounted_on } from './links';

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
    removed: number;
    tracker?: ReturnType<typeof create_workpiece_tracker>;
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
            const tracker = create_workpiece_tracker();
            services.ws.connect();
            tracker.start(services, session, piece);
            entry.tracker = tracker;
            room.parts.focus(new RoomTiles({
                machine, stock, frame: entry.frame, piece,
                feed: {
                    revision: () => tracker.revision.value,
                    updates: tracker.take_updates,
                    materials: () => tracker.materials.value,
                    camera: root => room.eye.in_frame(root, room.canvas),
                    reduced_motion: () => room.eye.is_reduced_motion,
                    stop: () => { tracker.stop(); entry.tracker = undefined; },
                },
            }));
            room.sync_parts();
        } else entry.tracker?.apply_summary(piece, 'snapshot');
        const resolution = snapshot.resolution;
        room.parts.layout(piece, resolution?.workpiece_id === piece.id ? resolution.precision_window : null);
    }

    /** Never let a departed board or a replaced part finish an old request into the room. */
    function drop(machine: string): void {
        if (feedback.value?.id === machine) feedback.value = null;
        const entry = shown.get(machine);
        if (!entry) return;
        shown.delete(machine);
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
            const result = await services.workpieces.surface(session, piece.id, { level, signal: request.signal });
            if (disposed || entry !== shown.get(machine) || scene() !== room || entry.frame !== room.models.part_frame(machine)) return;
            if (!result.is_ok) { entry.problem = result.error.message; return; }
            const stock = store.items.find(item => item.kind === 'stock' && mounted_on(item) === machine && workpiece_id_of(item.item_id) === piece.id);
            if (piece.id.startsWith('wk_') && !stock) { drop(machine); return; }
            if (!room.parts.install({ machine, stock: stock?.item_id ?? null, frame: entry.frame, piece, bytes: result.value.bytes })) {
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
            entry.next_read = performance.now() + (entry.problem ? 30_000 : 10_000);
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
        const stock = piece?.id.startsWith('wk_') ? store.items.find(item => item.kind === 'stock'
            && mounted_on(item) === machine && workpiece_id_of(item.item_id) === piece.id) : null;
        if (!piece || !frame || stock === undefined || (piece.volume_mm3 <= 0 && !stock)) {
            drop(machine);
            if (focused && held) feedback.value = { id: machine, text: held };
            return;
        }
        const key = JSON.stringify([session, snapshot.generation, piece.id, piece.epoch, piece.origin_in_machine_mm, piece.volume_mm3 <= 0]);
        let entry = shown.get(machine);
        if (!entry || entry.key !== key || entry.frame !== frame) {
            drop(machine);
            entry = { session, key, frame, removed: piece.removed_mm3, version: -1, level: -1, next_read: 0, pending: null, problem: null };
            shown.set(machine, entry);
        }
        if (piece.volume_mm3 <= 0 && stock) {
            room.parts.empty(machine, stock.item_id);
            if (focused) feedback.value = { id: machine, text: held ?? 'No solid material remains.' };
            return;
        }
        const tip = snapshot.machine?.tool.tip_part_mm;
        if (tip && entry.removed < piece.removed_mm3 && !room.eye.is_reduced_motion) {
            room.world.juice.dust(frame.localToWorld(new THREE.Vector3(...tip)), material_color(piece.materials_present), 0.09);
            room.wake();
        }
        entry.removed = piece.removed_mm3;
        if (focused) {
            focus(room, observation, entry, stock?.item_id ?? null);
            const error = entry.tracker?.last_problem.value?.message;
            const text = held ?? (error ? `Live surface delayed. ${error}` : null);
            if (feedback.value?.id !== machine || feedback.value?.text !== text) feedback.value = text ? { id: machine, text } : null;
            // Keep a surface fallback for failed tile reads, without competing with a healthy stream.
            if (!error) return;
        }
        if (held || active_export || (room.view && !focused)) return;
        const level = surface_level(piece, focused);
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
