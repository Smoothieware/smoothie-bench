// External
import type * as THREE from 'three';

// Ours
import type { HangerKind, Location } from '@shared-types/generated';
import { drawer_at, surface_position_mm, wall_cell_at, DRAWER_TRAY_M } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';

/** The place a drop would put an item, from what the pointer ray crosses (items excluded), or null for nowhere. */
export function drop_target(parts: readonly THREE.Intersection[], frames: readonly BenchFrame[], is_grid_on: boolean, yaw_deg: number, hanger: HangerKind = 'hook'): Location | null {
    const hit = parts.find(candidate => candidate.object.name === 'top' || candidate.object.name === 'wall' || candidate.object.name.startsWith('drawer:'));
    if (hit === undefined) return null;
    const bench = hit.object.parent?.name.replace('bench:', '') ?? '';
    const frame = frames.find(candidate => candidate.slot_id === bench);
    if (frame === undefined) return null;
    if (hit.object.name === 'top') {
        const at = surface_position_mm(frame, hit.point.x, hit.point.z, is_grid_on ? 50 : 1);
        return { surface: { slot: frame.slot_id, x_mm: at.x_mm, y_mm: at.y_mm, yaw_deg, stacked_on: null } };
    }
    if (hit.object.name === 'wall') {
        const cell = wall_cell_at(frame, hit.point.x, hit.point.y);
        return cell === null ? null : { wall: { slot: frame.slot_id, column: cell.column, row: cell.row, hanger } };
    }
    const drawer = drawer_at(frame, hit.point.y);
    if (drawer === null) return null;
    const x_mm = Math.max(40, Math.round((hit.point.x - frame.left_x) * 1000));
    const y_mm = Math.max(40, Math.min(DRAWER_TRAY_M * 1000 - 40, Math.round((hit.point.z - frame.depth / 2 - 0.02) * 1000)));
    return { drawer: { slot: frame.slot_id, drawer, x_mm, y_mm, yaw_deg } };
}
