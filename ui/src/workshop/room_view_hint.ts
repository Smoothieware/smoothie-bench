// External
import * as THREE from 'three';

// Ours
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import { ViewService, type ViewHintSink } from '../services/ViewService';

/**
 * The room camera, told to the simulator of the machine being looked at, so it refines the part where the player is
 * looking (spec 12). Machine coordinates are the model's own millimetres.
 */
export function room_view_hint(sink: ViewHintSink): (scene: WorkshopScene, item_id: string, session_id: string) => void {
    const service = new ViewService({
        sink,
        client_id: `room_${Math.random().toString(36).slice(2, 10)}`,
        timers: {
            set_timeout: (callback, ms) => setTimeout(callback, ms),
            clear_timeout: handle => clearTimeout(handle as ReturnType<typeof setTimeout>),
            now: () => performance.now(),
            random: () => Math.random(),
        },
    });
    return (scene, item_id, session_id) => {
        const frame = scene.view?.kind === 'machine' && scene.view.item_id === item_id ? scene.models.part_frame(item_id) : undefined;
        let root: THREE.Object3D | null = frame ?? null;
        // The model's root: its own coordinates are the machine's millimetres, whatever scales it in the room.
        while (root !== null && !root.name.startsWith('machine:')) root = root.parent;
        if (frame === undefined || root === null) return;
        const camera = scene.eye.camera;
        const local = (world: THREE.Vector3): [number, number, number] => root.worldToLocal(world).toArray();
        const position = local(camera.getWorldPosition(new THREE.Vector3()));
        const target = local(frame.getWorldPosition(new THREE.Vector3()));
        const ahead = local(camera.getWorldPosition(new THREE.Vector3()).add(new THREE.Vector3(0, 1, 0).applyQuaternion(camera.quaternion)));
        const up: [number, number, number] = [ahead[0] - position[0], ahead[1] - position[1], ahead[2] - position[2]];
        service.submit_camera(session_id, { kind: 'perspective', fov_y_deg: camera.fov, position, target, up }, { width: scene.canvas.clientWidth, height: scene.canvas.clientHeight }, 'machine');
    };
}
