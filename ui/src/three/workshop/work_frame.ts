// External
import * as THREE from 'three';

// Ours
import type { Item } from '@shared-types/generated';
import { mounted_on } from '../../workshop/links';
import { framed_points } from './auto_camera';
import { vertices_of } from './machine_view';
import type { RoomParts } from './room_parts';
import type { ToolTracking } from './tool_tracking';

interface WorkFrameRequest {
    id: string;
    parts: Pick<RoomParts, 'bounds'>;
    items: Readonly<Record<string, Item | undefined>>;
    groups: ReadonlyMap<string, THREE.Group>;
    tracking: Pick<ToolTracking, 'read'>;
}

/** A blank still to be held, or a clamp or collet still loose: the rail is needed, so the view must show it. */
function needs_hands(id: string, items: WorkFrameRequest['items']): boolean {
    return Object.values(items).some(item => {
        if (!item || mounted_on(item) !== id) return false;
        const { hold, tight } = item.state;
        if (item.kind === 'stock') return hold === 'resting' || ((hold === 'clamped' || hold === 'vised') && !tight);
        return typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.mount === 'tool_mount' && !tight;
    });
}

/**
 * The live workpiece, else the blank mounted on the machine, with the tool: what the auto camera frames.
 * Null asks for the whole machine: nothing to work on yet, or the setup still needs the player's hands.
 */
export function work_frame({ id, parts, items, groups, tracking }: WorkFrameRequest): THREE.Vector3[] | null {
    // A machine that is off does no work to follow: the whole machine stays in view, with its buttons.
    if (items[id]?.state.powered === false || needs_hands(id, items)) return null;
    let work = parts.bounds(id);
    if (!work) {
        work = [];
        for (const [item_id, group] of groups) {
            const item = items[item_id];
            if (item?.kind === 'stock' && mounted_on(item) === id) work.push(...vertices_of(group));
        }
    }
    if (!work.length) return null;
    const sample = tracking.read(id);
    const tip = typeof sample === 'string'
        ? groups.get(id)?.getObjectByProperty('name', 'tool_tip:spindle')?.getWorldPosition(new THREE.Vector3()) ?? null
        : sample.position();
    return framed_points(work, tip);
}
