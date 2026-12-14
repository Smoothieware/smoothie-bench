// External
import * as THREE from 'three';
import { STLLoader } from 'three/examples/jsm/loaders/STLLoader.js';
import { onBeforeUnmount } from 'vue';

// Ours
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import { use_services } from '../services';
import { room_view_hint } from './room_view_hint';
import { material_color } from '../three/WorkpieceView';
import type { use_workshop_store } from '../stores/workshop';
import { session_of_machine, type MachineAccess } from './machine_contents';

const PERIOD_MS = 2000;
/** A cut changes the version all the time and exporting the shape costs the simulator, so a shown shape is read again no sooner than this. */
const REREAD_MS = 10_000;

/**
 * The real part on the machines of the room: whenever the simulator reports a new version of a workpiece, its current
 * shape is read and shown where the machine holds it, in place of the plain block.
 */
export function use_room_workpiece(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, services: MachineAccess['services']): void {
    const shown = new Map<string, { key: string; mesh: THREE.Mesh; read_at: number }>();
    let is_reading = false;
    const look = room_view_hint(use_services().ws);

    function drop(item_id: string): void {
        const old = shown.get(item_id);
        if (old === undefined) return;
        old.mesh.removeFromParent();
        old.mesh.geometry.dispose();
        (old.mesh.material as THREE.Material).dispose();
        shown.delete(item_id);
    }

    async function read(item_id: string, session_id: string): Promise<void> {
        const list = await services.workpieces.list(session_id);
        const piece = list.is_ok ? list.value.items[0] : undefined;
        const frame = scene()?.models.part_frame(item_id);
        if (piece === undefined || frame === undefined) { drop(item_id); return; }
        const key = `${piece.id}:${piece.epoch}:${piece.version}`;
        const old = shown.get(item_id);
        if (old?.mesh.parent === frame && (old.key === key || performance.now() - old.read_at < REREAD_MS)) return;
        const body = await services.workpieces.surface(session_id, piece.id);
        if (!body.is_ok) return;
        const geometry = new STLLoader().parse(body.value.bytes);
        geometry.computeVertexNormals();
        drop(item_id);
        const material = new THREE.MeshStandardMaterial({ color: material_color(piece.materials_present), metalness: 0.35, roughness: 0.45, flatShading: true });
        const mesh = new THREE.Mesh(geometry, material);
        mesh.name = 'real_workpiece';
        mesh.castShadow = true;
        mesh.raycast = () => undefined; // the block underneath stays the thing the hand picks
        mesh.position.set(...piece.origin_in_machine_mm);
        frame.add(mesh);
        // The block just changed under the cutter or the nozzle: throw chips off it.
        const room = scene();
        if (old !== undefined && room !== null) room.world.juice.dust(frame.localToWorld(new THREE.Vector3(...piece.origin_in_machine_mm)), material_color(piece.materials_present), 0.09);
        shown.set(item_id, { key, mesh, read_at: performance.now() });
        scene()?.wake();
    }

    async function poll(): Promise<void> {
        if (is_reading || document.hidden) return;
        is_reading = true;
        try {
            for (const item of store.items) {
                if (typeof item.kind === 'string' || !('machine' in item.kind)) continue;
                const session_id = item.state.powered ? await session_of_machine(services, item) : null;
                if (session_id === null) drop(item.item_id);
                else await read(item.item_id, session_id);
                const room = scene();
                if (session_id !== null && room !== null) look(room, item.item_id, session_id);
                // The plain block hides while its real shape is there, and comes back when it is not.
                for (const other of store.items) {
                    const on = typeof other.location !== 'string' && 'on_machine' in other.location && other.location.on_machine.machine === item.item_id;
                    if (on && other.kind === 'stock') scene()?.show_plain(other.item_id, !shown.has(item.item_id));
                }
            }
        } finally { is_reading = false; }
    }

    const timer = window.setInterval(() => void poll(), PERIOD_MS);
    onBeforeUnmount(() => { window.clearInterval(timer); for (const item_id of [...shown.keys()]) drop(item_id); });
}
