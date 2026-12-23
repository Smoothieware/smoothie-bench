// Ours
import type { MachineMount, Item, Location, Slot, Workshop } from '@shared-types/generated';
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { bed_top_m } from './work_area';

/** A point in world space, metres, y up, the front of the benches facing +z. */
export interface Vec3 { x: number; y: number; z: number }

/** Where one bench stands and how big it is. */
export interface BenchFrame {
    slot_id: string;
    /** World x of the left edge of the top. */
    left_x: number;
    width: number;
    depth: number;
    height: number;
    /** Pegboard columns and rows. */
    wall_columns: number;
    wall_rows: number;
    drawer_count: number;
    /** Inner size of each drawer, top to bottom, millimetres (x across the bench, y front to back, z height). */
    drawer_inner_mm: readonly { x: number; y: number; z: number }[];
    /** Side of the table's square aluminium legs in metres; 0 for a bench. */
    leg_m: number;
}

const MM = 0.001;

/** The frame of every bench, left to right with a gap between them, centred on x = 0. */
export function bench_frames(slots: readonly Slot[]): BenchFrame[] {
    const frames: BenchFrame[] = [];
    let cursor = 0;
    for (const slot of slots) {
        // A machine table has no pegboard and no drawers: its top is the stand's top, sized to the machine.
        const kind = slot.kind;
        const table = 'machine_stand' in kind ? kind.machine_stand.stand : null;
        const spec = 'workbench' in kind ? kind.workbench : null;
        const width = (spec?.width_mm ?? table?.top_mm[0] ?? 0) * MM;
        frames.push({
            slot_id: slot.slot_id, left_x: cursor, width,
            depth: (spec?.depth_mm ?? table?.top_mm[1] ?? 0) * MM, height: (spec?.height_mm ?? table?.top_height_mm ?? 0) * MM,
            wall_columns: spec?.wall_columns ?? 0, wall_rows: spec?.wall_rows ?? 0, drawer_count: spec?.drawers.length ?? 0,
            drawer_inner_mm: (spec?.drawers ?? []).map(drawer => ({ x: drawer.inner_x_mm, y: drawer.inner_y_mm, z: drawer.inner_z_mm })),
            leg_m: (table?.profile_mm ?? 0) * MM,
        });
        cursor += width + WORKSHOP_TUNING.bench_gap_m;
    }
    const total = cursor - WORKSHOP_TUNING.bench_gap_m;
    return frames.map(frame => ({ ...frame, left_x: frame.left_x - total / 2 }));
}

/** World height of the top edge of the pegboard rows (row 0). */
/** Thickness of a bench side panel: a drawer's inside starts this far in from the left edge of the bench. */
export const DRAWER_SIDE_M = 0.02;

/** Gap between the cabinet front and the first thing in a pulled-out drawer, metres (items rest from here). */
export const DRAWER_LIP_M = 0.02;

/** How far a drawer slides out of the cabinet, metres: its inner depth plus a front panel and a lip. */
export function drawer_travel_m(frame: BenchFrame, drawer: number): number {
    return (frame.drawer_inner_mm[drawer]?.y ?? 450) * MM + 0.04;
}

/** World x of the inside left edge of the drawers: item x positions in a drawer count from here. */
export function drawer_left_x(frame: BenchFrame): number { return frame.left_x + DRAWER_SIDE_M; }

/** The bench a bench part belongs to: the slot id on the nearest `bench:` ancestor, or null. */
export function bench_slot_of(part: { name: string; parent: unknown } | null): string | null {
    let node = part;
    while (node !== null && !node.name.startsWith('bench:')) node = node.parent as { name: string; parent: unknown } | null;
    return node === null ? null : node.name.slice('bench:'.length);
}

/** Room above a machine table for the machine standing on it (estimate: most desktop-to-floor machines are under 1.3 m). */
export const TABLE_HEADROOM_M = 1.3;

export function wall_top_y(frame: BenchFrame): number {
    if (frame.leg_m > 0) return frame.height + TABLE_HEADROOM_M;
    return frame.height + WORKSHOP_TUNING.wall_gap_m + frame.wall_rows * WORKSHOP_TUNING.wall_pitch_m;
}

/** Where an item fitted to a machine sits, given the machine's world centre and size. The work area is the machine's top third
 * (an estimate shared with the table design); the spindle sits at the top middle; a spool beside the machine. */
export function on_machine_centre(host_centre: Vec3, host_size_mm: readonly [number, number, number], mount: MachineMount, size_mm: readonly [number, number, number]): Vec3 {
    const [hw, hd, hh] = host_size_mm.map(v => v * MM) as [number, number, number];
    const [, , h] = size_mm.map(v => v * MM) as [number, number, number];
    const bottom = host_centre.y - hh / 2;
    if (typeof mount === 'object' && 'work_area' in mount) {
        return { x: host_centre.x - hw / 2 + mount.work_area.x_mm * MM, y: bottom + bed_top_m(host_size_mm) + h / 2, z: host_centre.z + hd / 2 - mount.work_area.y_mm * MM };
    }
    if (mount === 'tool_mount') return { x: host_centre.x, y: bottom + hh * 0.35 + 0.1 + h / 2, z: host_centre.z };
    if (mount === 'spool') return { x: host_centre.x + hw / 2 + size_mm[0] * MM / 2 + 0.02, y: bottom + h / 2 + 0.015, z: host_centre.z };
    return { x: host_centre.x, y: bottom + hh + h / 2, z: host_centre.z };
}

/** World centre of an item, given its size in millimetres `[w, d, h]`, or null for the trash. */
export function item_centre(frames: readonly BenchFrame[], location: Location, size_mm: readonly [number, number, number]): Vec3 | null {
    const [w, d, h] = size_mm.map(v => v * MM) as [number, number, number];
    if (typeof location === 'string') return null;
    const frame_of = (slot: string): BenchFrame | undefined => frames.find(f => f.slot_id === slot);
    if ('surface' in location) {
        const frame = frame_of(location.surface.slot);
        if (frame === undefined) return null;
        return { x: frame.left_x + location.surface.x_mm * MM, y: frame.height + h / 2, z: frame.depth / 2 - location.surface.y_mm * MM };
    }
    if ('wall' in location) {
        const frame = frame_of(location.wall.slot);
        if (frame === undefined) return null;
        const pitch = WORKSHOP_TUNING.wall_pitch_m;
        return {
            x: frame.left_x + location.wall.column * pitch + w / 2,
            y: wall_top_y(frame) - location.wall.row * pitch - h / 2,
            z: -frame.depth / 2 + 0.03 + d / 2,
        };
    }
    if ('drawer' in location) {
        const frame = frame_of(location.drawer.slot);
        if (frame === undefined) return null;
        const rows = drawer_rows(frame)[location.drawer.drawer];
        if (rows === undefined) return null;
        // Items rest on the floor of the drawer that slides out of the cabinet (bench_cabinet.ts); x_mm and y_mm count from its inside left and front.
        const floor = rows.bottom + 0.01;
        return { x: drawer_left_x(frame) + location.drawer.x_mm * MM, y: floor + h / 2, z: frame.depth / 2 + DRAWER_LIP_M + location.drawer.y_mm * MM };
    }
    if ('floor' in location) {
        return { x: location.floor.x_mm * MM, y: h / 2, z: 0.9 };
    }
    return null;
}

/** The pegboard cell under a world point on a bench's wall plane, or null outside the board. */
export function wall_cell_at(frame: BenchFrame, x: number, y: number): { column: number; row: number } | null {
    const pitch = WORKSHOP_TUNING.wall_pitch_m;
    const column = Math.floor((x - frame.left_x) / pitch);
    const row = Math.floor((wall_top_y(frame) - y) / pitch);
    if (column < 0 || row < 0 || column >= frame.wall_columns || row >= frame.wall_rows) return null;
    return { column, row };
}

/** The bench-top position (millimetres from the left and front edges) under a world point. */
export function surface_position_mm(frame: BenchFrame, x: number, z: number, step_mm = 1): { x_mm: number; y_mm: number } {
    const snap = (value: number): number => Math.round(value / step_mm) * step_mm;
    return { x_mm: snap((x - frame.left_x) / MM), y_mm: snap((frame.depth / 2 - z) / MM) };
}

/** Height of the plinth under the lowest drawer, metres. */
const PLINTH_M = 0.03;

/**
 * The height range of every drawer front, top to bottom: the fronts fill the whole cabinet front, thin at the top and
 * growing taller towards the bottom (a flat tool drawer up high, deep ones for big things low down).
 */
export function drawer_rows(frame: BenchFrame): { top: number; bottom: number }[] {
    const count = frame.drawer_count;
    const weights = Array.from({ length: count }, (_, i) => (frame.drawer_inner_mm[i]?.z ?? 120) * (1 + 2 * (count > 1 ? (i / (count - 1)) ** 2 : 0)));
    const total = weights.reduce((sum, weight) => sum + weight, 0);
    const body_top = frame.height - WORKSHOP_TUNING.top_thickness_m;
    let cursor = body_top;
    return weights.map(weight => {
        const row = { top: cursor, bottom: cursor - ((body_top - PLINTH_M) * weight) / total };
        cursor = row.bottom;
        return row;
    });
}

/** The drawer under a world height on the drawer fronts, or null. */
export function drawer_at(frame: BenchFrame, y: number): number | null {
    const index = drawer_rows(frame).findIndex(row => y <= row.top && y > row.bottom);
    return index >= 0 ? index : null;
}

/** The items of a workshop that are not in the trash. */
export function visible_items(workshop: Workshop): Item[] {
    return Object.values(workshop.items).filter((item): item is Item => item !== undefined && item.location !== 'trash');
}

/**
 * Points of a hanging cable between two ends: a parabola whose sag follows from the cable length (arc length of a shallow parabola:
 * length ~ span + 8 sag^2 / (3 span)). The curve never goes below the floor. A cable shorter than the span is drawn straight.
 */
export function cable_points(from: Vec3, to: Vec3, length_m: number, segments = 24, floor_y = 0.01): Vec3[] {
    const span = Math.hypot(to.x - from.x, to.y - from.y, to.z - from.z);
    const extra = Math.max(0, length_m - span);
    const sag = span < 1e-6 ? 0 : Math.sqrt((3 * span * extra) / 8);
    const points: Vec3[] = [];
    for (let i = 0; i <= segments; i += 1) {
        const t = i / segments;
        points.push({
            x: from.x + (to.x - from.x) * t,
            y: Math.max(floor_y, from.y + (to.y - from.y) * t - 4 * sag * t * (1 - t)),
            // Slack that cannot hang (it rests on a bench) bows sideways instead.
            z: from.z + (to.z - from.z) * t + 0.4 * sag * Math.sin(Math.PI * t),
        });
    }
    return points;
}
