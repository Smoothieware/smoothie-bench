// External
import type * as THREE from 'three';

// Ours
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { WebSocketService } from '../services/WebSocketService';
import { ViewService } from '../services/ViewService';

/**
 * The room camera, told to the simulator of the machine being looked at, so it refines the part where the player is
 * looking (spec 12). Machine coordinates are the model's own millimetres.
 */
export function room_view_hint(sink: Pick<WebSocketService, 'send_view_hint' | 'forget_view_hint'>) {
    const client_id = `room_${Math.random().toString(36).slice(2, 10)}`;
    let last: string | null = null;
    const service = new ViewService({
        sink,
        client_id,
        timers: {
            set_timeout: (callback, ms) => setTimeout(callback, ms),
            clear_timeout: handle => clearTimeout(handle as ReturnType<typeof setTimeout>),
            now: () => performance.now(),
            random: () => Math.random(),
        },
    });
    function clear(): void {
        service.dispose();
        if (last !== null) sink.forget_view_hint(last, client_id);
        last = null;
    }
    function look(scene: WorkshopScene, item_id: string, session_id: string): void {
        const frame = scene.view?.kind === 'machine' && scene.view.item_id === item_id ? scene.models.part_frame(item_id) : undefined;
        let root: THREE.Object3D | null = frame ?? null;
        // The model's root: its own coordinates are the machine's millimetres, whatever scales it in the room.
        while (root !== null && !root.name.startsWith('machine:')) root = root.parent;
        if (!frame || !root) { clear(); return; }
        if (last !== session_id) clear();
        last = session_id;
        const { camera, viewport_px } = scene.eye.in_frame(root, scene.canvas);
        const cursor = scene.parts.focus_point;
        const focus = cursor ? root.worldToLocal(cursor).toArray() : undefined;
        service.submit_camera(session_id, camera, viewport_px, 'machine', focus);
    }
    return { look, clear };
}
