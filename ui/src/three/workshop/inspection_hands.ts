// External
import * as THREE from 'three';

// Ours
import type { RoomHit } from './room_pick';
import type { RoomParts } from './room_parts';
import type { InspectInstrument } from './tool_rail';
import { axis_of_normal } from '../../workshop/use_part_inspection';
import type { SectionAxis } from '../../workshop/use_part_inspection';
import { collision_text } from '../../workshop/room_inspection';

interface HandsHost {
    canvas: HTMLCanvasElement;
    parts: RoomParts;
    ray: THREE.Raycaster;
    pick: () => RoomHit | null;
    wake: () => void;
    focus_collision: (world: () => THREE.Vector3) => void;
}

const AXES: readonly SectionAxis[] = ['x', 'y', 'z'];
const INDEX: Readonly<Record<SectionAxis, 0 | 1 | 2>> = { x: 0, y: 1, z: 2 };
/** A wheel or key step settles after this pause (the drag rule: previews while moving, settled at rest). */
const SETTLE_MS = 250;

/** Signed parameter along the line `origin + s·direction` closest to a ray; null when nearly end-on. */
export function closest_on_axis(origin: THREE.Vector3, direction: THREE.Vector3, ray: THREE.Ray): number | null {
    const b = direction.dot(ray.direction);
    const denominator = 1 - b * b;
    if (denominator < 1e-3) return null;
    const w = origin.clone().sub(ray.origin);
    return (b * ray.direction.dot(w) - direction.dot(w)) / denominator;
}

/**
 * The hands for the section gauge, the starting-stock silhouette and the trace coil, on the live stock of the
 * machine in view. Every gesture ends in the same controller command the keys use; nothing here touches the
 * simulation.
 */
export class InspectionHands {
    private drag: { axis: SectionAxis; keep: boolean; start_mm: number; anchor: THREE.Vector3; direction: THREE.Vector3; start_y: number; span_mm: number; world_per_mm: number } | null = null;
    /** Last touched point, part frame: Enter turns the plane around it. */
    private last_point: [number, number, number] | null = null;
    private compare_by: 'key' | 'pointer' | null = null;
    private settle: ReturnType<typeof setTimeout> | null = null;
    private stop_key: (() => void) | null = null;

    public constructor(private readonly host: HandsHost) {}

    private get tiles() { return this.host.parts.live_tiles; }
    private get control() { return this.tiles?.inspection ?? null; }

    /** Part-frame bounds of the live stock along an axis. */
    private limits(axis: SectionAxis): [number, number] {
        const piece = this.tiles?.piece;
        if (!piece) return [-Infinity, Infinity];
        const i = INDEX[axis];
        return [piece.bounds_min_mm[i] + piece.origin_in_machine_mm[i], piece.bounds_max_mm[i] + piece.origin_in_machine_mm[i]];
    }

    private clamp(axis: SectionAxis, value: number): number {
        const [low, high] = this.limits(axis);
        return Math.min(high, Math.max(low, value));
    }

    /** A pick of the tool on the stock; returns the words to show, or null when the press was not for this tool. */
    public press(tool: InspectInstrument, event: PointerEvent, hit: RoomHit): string | null {
        const control = this.control, tiles = this.tiles;
        if (!control || !tiles) return 'Inspection needs the live stock in view';
        const marker = tiles.collision_at(this.host.ray);
        if (marker) {
            if (event.shiftKey) { control.dismiss_collision(marker); return 'Collision marker dismissed'; }
            const point = control.state.collisions.find(item => item.warning_id === marker)?.evidence.part_position_mm;
            if (event.altKey && point) this.host.focus_collision(() => tiles.frame.localToWorld(new THREE.Vector3(...point)));
            return collision_text(control.state, marker) ?? 'Collision';
        }
        if (tool === 'trace') {
            if (event.altKey) return control.earlier_trace() ? 'Reading earlier motion' : 'No earlier motion available';
            if (event.shiftKey) { control.speed_colour(!control.state.speed_colour); if (!control.state.trace) control.show_trace(true); }
            else control.show_trace(!control.state.trace);
            return control.state.trace ? (control.state.speed_colour ? 'Coloured by speed: blue 0, green 500, yellow 2000, red 5000+ mm/min, violet unknown' : 'Coloured by motion: grey rapid, orange cutting, green extruding, red laser, cyan probing') : 'Trace put away';
        }
        if (!hit.surface) return tool === 'section' ? 'Touch a face of the stock' : 'Press and hold on the stock';
        if (tool === 'compare') { this.compare_by = 'pointer'; control.compare(true); return 'Starting stock (release to see the part again)'; }
        const point = tiles.to_part(hit.surface);
        const normal = hit.surface_normal ? tiles.normal_to_part(hit.surface_normal) : [0, 0, 1] as [number, number, number];
        const axis = axis_of_normal(normal);
        const i = INDEX[axis];
        // Cut away the side the touched face looks towards, so the material behind the face is shown.
        const keep = normal[i] < 0;
        const coordinate = this.clamp(axis, point[i]);
        this.last_point = point;
        this.begin_drag(axis, keep, coordinate, hit.surface, event);
        control.place(axis, coordinate, keep, 'drag');
        return 'Drag to slide the section';
    }

    private begin_drag(axis: SectionAxis, keep: boolean, start_mm: number, anchor: THREE.Vector3, event: PointerEvent): void {
        const tiles = this.tiles!;
        tiles.frame.updateWorldMatrix(true, false);
        const direction = new THREE.Vector3().setComponent(INDEX[axis], 1)
            .applyMatrix3(new THREE.Matrix3().setFromMatrix4(tiles.frame.matrixWorld));
        const world_per_mm = direction.length();
        const [low, high] = this.limits(axis);
        const span_mm = Number.isFinite(high - low) ? high - low : 100;
        if (world_per_mm > 0) this.drag = { axis, keep, start_mm, anchor: anchor.clone(), direction: direction.normalize(), start_y: event.clientY, span_mm, world_per_mm };
    }

    /** Moves the plane under the pointer while the drag is owned; true when it was. */
    public move(event: PointerEvent): boolean {
        const drag = this.drag, tiles = this.tiles, control = this.control;
        if (!drag || !tiles || !control) return false;
        const projected = closest_on_axis(drag.anchor, drag.direction, this.host.ray.ray);
        // Looking along the axis: vertical motion, one viewport height for the whole part.
        const offset_mm = projected === null
            ? -(event.clientY - drag.start_y) / Math.max(1, this.host.canvas.clientHeight) * drag.span_mm
            : projected / drag.world_per_mm;
        // The bed can move while the pointer is held. Only pointer displacement changes the part coordinate.
        const coordinate = this.clamp(drag.axis, drag.start_mm + offset_mm);
        control.place(drag.axis, coordinate, drag.keep, 'drag');
        this.host.wake();
        return true;
    }

    /** Ends a drag or a held comparison; true when the release was this tool's. */
    public release(): boolean {
        const control = this.control;
        if (this.compare_by === 'pointer') { this.compare_by = null; control?.compare(false); return true; }
        const drag = this.drag;
        if (!drag) return false;
        this.drag = null;
        const section = control?.state.section;
        if (section) control.place(section.axis, section.coordinate_mm, section.keep_positive, 'release');
        return true;
    }

    /** Escape during a drag puts the plane back where the drag started. */
    public cancel(): boolean {
        const drag = this.drag;
        if (this.compare_by) { this.end_compare(); return true; }
        if (!drag) return false;
        this.drag = null;
        this.control?.place(drag.axis, drag.start_mm, drag.keep, 'release');
        return true;
    }

    /** Steps the plane by one pitch (Shift: a tenth) and settles after a pause. */
    private step(sign: number, fine: boolean): boolean {
        const control = this.control, tiles = this.tiles;
        const section = control?.state.section;
        if (!control || !tiles || !section) return false;
        const pitch = tiles.pitch_mm > 0 ? tiles.pitch_mm : 0.1;
        const coordinate = this.clamp(section.axis, section.coordinate_mm + sign * pitch * (fine ? 0.1 : 1));
        control.place(section.axis, coordinate, section.keep_positive, 'drag');
        if (this.settle !== null) clearTimeout(this.settle);
        this.settle = setTimeout(() => {
            this.settle = null;
            const now = control.state.section;
            if (now) control.place(now.axis, now.coordinate_mm, now.keep_positive, 'release');
        }, SETTLE_MS);
        return true;
    }

    /** A wheel over the stock with the gauge in hand steps the plane instead of zooming. */
    public wheel(event: WheelEvent, held: InspectInstrument | null): boolean {
        if (held !== 'section' || !this.control?.state.section) return false;
        const machine = this.host.parts.focused;
        const corners = machine ? this.host.parts.bounds(machine) : null;
        if (!corners || !this.host.ray.ray.intersectsBox(new THREE.Box3().setFromPoints(corners))) return false;
        const delta = event.deltaY || event.deltaX;
        if (!delta) return false;
        event.preventDefault();
        return this.step(delta < 0 ? 1 : -1, event.shiftKey);
    }

    /** Keys: B held compares anywhere in the close-up; with the gauge, arrows step, Enter turns, Space flips. */
    public key(event: KeyboardEvent, held: InspectInstrument | null): boolean {
        const control = this.control;
        if (!control) return false;
        if (event.key === 'b' || event.key === 'B') {
            if (event.ctrlKey || event.metaKey || event.altKey) return false;
            if (!event.repeat && !this.compare_by) this.begin_key_compare();
            return true;
        }
        if (event.key === 'Escape') return this.cancel();
        if (held === 'trace' && event.key === 'ArrowLeft' && event.altKey && control.state.trace) {
            if (!event.repeat) control.earlier_trace();
            return true;
        }
        const section = control.state.section;
        if (held !== 'section' || !section) return false;
        const step = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
        if (step !== undefined) return this.step(step, event.shiftKey);
        if (event.key === 'Enter') return this.gauge_action('axis');
        if (event.key === ' ') return this.gauge_action('flip');
        return false;
    }

    /** The physical knob and its keyboard equivalent act on the same section. */
    public gauge_action(action: 'axis' | 'flip'): boolean {
        const control = this.control;
        const section = control?.state.section;
        if (!control || !section) return false;
        if (action === 'flip') control.flip();
        else {
            const axis = AXES[(AXES.indexOf(section.axis) + 1) % 3];
            const around = this.last_point;
            const [low, high] = this.limits(axis);
            const coordinate = this.clamp(axis, around ? around[INDEX[axis]] : (low + high) / 2);
            control.place(axis, coordinate, section.keep_positive, 'release');
        }
        return true;
    }

    /** B is released on keyup, blur, a hidden tab, Escape, a tool switch or disposal. */
    private begin_key_compare(): void {
        this.compare_by = 'key';
        this.control?.compare(true);
        const away = (): boolean => !document.hasFocus() || document.activeElement instanceof HTMLIFrameElement;
        const stop = (event: Event): void => {
            if (event.type === 'keyup' && !['b', 'B'].includes((event as KeyboardEvent).key)) return;
            if (event.type === 'visibilitychange' && !document.hidden) return;
            // A panel page that takes focus hands it straight back; focus that stays in a frame or leaves the page would lose the keyup.
            if (event.type === 'blur') { setTimeout(() => { if (this.compare_by === 'key' && away()) this.end_compare(); }, 0); return; }
            this.end_compare();
        };
        window.addEventListener('keyup', stop, true);
        window.addEventListener('blur', stop);
        document.addEventListener('visibilitychange', stop);
        this.stop_key = () => {
            window.removeEventListener('keyup', stop, true);
            window.removeEventListener('blur', stop);
            document.removeEventListener('visibilitychange', stop);
        };
    }

    private end_compare(): void {
        this.stop_key?.();
        this.stop_key = null;
        this.compare_by = null;
        this.control?.compare(false);
        this.host.wake();
    }

    /** Words for the pointer with an inspection tool in hand; collision rings explain themselves. */
    public hover(held: InspectInstrument): string {
        const control = this.control, tiles = this.tiles;
        if (!control || !tiles) return 'Inspection needs the live stock in view';
        const ring = tiles.collision_at(this.host.ray);
        if (ring) return `${collision_text(control.state, ring) ?? 'Collision'} · Alt-click to centre · Shift-click to dismiss`;
        const motion = control.state.trace ? tiles.trace_at(this.host.ray) : null;
        if (motion) return motion;
        const hit = this.host.pick();
        if (held === 'section') return hit?.surface ? 'Touch a face and drag to slide a section · wheel: one pitch (Shift: a tenth) · Enter turns it, Space flips' : 'Touch the stock to start a section';
        if (held === 'compare') return 'Press and hold on the stock, or hold B, to see the starting stock';
        return control.state.trace ? 'Click the stock to put the trace away · Shift-click: colour by speed · Alt-click: earlier motion' : 'Click the stock to show the executed tool motion';
    }

    /** Putting a tool back takes its drawing with it; the trace stays until clicked away. */
    public put_away(previous: InspectInstrument | null): void {
        if (this.settle !== null) { clearTimeout(this.settle); this.settle = null; }
        this.drag = null;
        if (previous === 'section') this.control?.clear_section();
        if (previous === 'compare' && this.compare_by === 'pointer') this.end_compare();
    }

    public dispose(): void {
        if (this.compare_by) this.end_compare();
        if (this.settle !== null) clearTimeout(this.settle);
    }
}
