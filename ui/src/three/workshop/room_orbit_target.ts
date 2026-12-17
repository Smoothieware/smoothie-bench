// External
import * as THREE from 'three';

// Ours
import type { RoomHit } from './room_pick';

/** What a camera orbit in the room turns round. */
export type RoomOrbitTarget = { kind: 'item' | 'table'; id: string; pivot: THREE.Vector3 };

/** What the decision needs from the scene; nothing here touches the scene itself. */
export interface RoomOrbitInput {
    event: Pick<PointerEvent, 'shiftKey' | 'ctrlKey' | 'metaKey'>;
    hit: RoomHit | null;
    /** The bench frame under the pointer, if any. */
    table: { slot_id: string; left_x: number; width: number; height: number } | undefined;
    selected: string | null;
    /** The pointer is over a part of a bench (a drawer or a top). */
    is_over_bench: boolean;
    group_size: number;
    /** The machine a hit belongs to, so a thing lying on it orbits the machine only with a modifier. */
    zone_id: string | null;
    subject: (id: string) => THREE.Object3D | undefined;
}

/** The pivot of an orbit that a press starts, or null when the press belongs to the hand (carries, drawers, marquee). */
export function room_orbit_target(input: RoomOrbitInput): RoomOrbitTarget | null {
    const { event, hit, table, selected } = input;
    if (!hit) {
        if (table) return { kind: 'table', id: table.slot_id, pivot: new THREE.Vector3(table.left_x + table.width / 2, table.height / 2, 0) };
        if (!selected || input.is_over_bench) return null;
    }
    if (event.shiftKey || input.group_size > 1) return null;
    if (hit && !event.ctrlKey && !event.metaKey && input.zone_id !== hit.id) return null;
    const id = hit?.id ?? selected;
    if (!id) return null;
    const subject = input.subject(id);
    if (!subject) return null;
    return { kind: 'item', id, pivot: new THREE.Box3().setFromObject(subject).getCenter(new THREE.Vector3()) };
}
