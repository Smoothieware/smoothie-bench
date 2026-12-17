// External
import * as THREE from 'three';

// Ours
import type { BenchFrame } from './workshop_layout';
import type { FocusLevel } from '../../workshop/tuning';
import { bench_part_click, first_bench_part } from './drawer_control';
import { can_turn_at } from '../../workshop/item_actions';
import type { Item } from '@shared-types/generated';
import type { Dwell } from './drag_dwell';

/** The index of the table (bench with legs) the ray points at, or -1. */
export function table_index_at(ray: THREE.Raycaster, room: THREE.Group, frames: readonly BenchFrame[]): number {
    const part = first_bench_part(ray, room, true);
    if (!part) return -1;
    const { slot_id } = bench_part_click(part);
    return frames.findIndex(frame => frame.slot_id === slot_id && frame.leg_m > 0);
}

/** Resting near an edge or on a drawer front, with a thing in the hand, moves the view there. */
export function point_dwell(input: {
    dwell: Dwell; event: PointerEvent; canvas: HTMLCanvasElement; ray: THREE.Raycaster; room: THREE.Group;
    frames: readonly BenchFrame[]; bench_index: number; level: FocusLevel; open_drawer: number;
}): void {
    const rect = input.canvas.getBoundingClientRect();
    const part = first_bench_part(input.ray, input.room); // Only the first bench part counts: a drawer behind the top is not being pointed at.
    const front = part === undefined ? null : bench_part_click(part).drawer;
    input.dwell.point((input.event.clientX - rect.left) / rect.width, (input.event.clientY - rect.top) / rect.height, input.level, front, input.open_drawer);
}

/** The machine the turn gizmo stands round: the one chosen alone, lying where it can turn, and not in the hand. */
export function turn_target_of(input: {
    selected: string | null; items: Record<string, Item | undefined>; is_viewing: boolean; group_size: number;
    carries: (id: string) => boolean; is_machine: (catalogue_id: string) => boolean;
}): string | null {
    const id = input.selected;
    const item = id === null ? undefined : input.items[id];
    if (id === null || item === undefined || input.is_viewing || input.group_size > 1 || input.carries(id)) return null;
    return input.is_machine(item.catalogue_id) && can_turn_at(item.location) ? id : null;
}
