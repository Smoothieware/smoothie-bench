import type * as THREE from 'three';

// Ours
import { first_bench_part, bench_part_click } from './drawer_control';
import type { DrawerControl } from './drawer_control';
import type { BenchFrame } from './workshop_layout';
import type { WorkshopSceneEvents } from './scene_events';
import type { FocusLevel } from '../../workshop/tuning';

/** A point on the screen in client pixels. */
export interface ScreenPoint { x: number; y: number }

/** Whether a point lies inside the box dragged from `a` to `b`, whichever corner came first. */
export function in_box(point: ScreenPoint, a: ScreenPoint, b: ScreenPoint): boolean {
    return point.x >= Math.min(a.x, b.x) && point.x <= Math.max(a.x, b.x) && point.y >= Math.min(a.y, b.y) && point.y <= Math.max(a.y, b.y);
}

/** Draws a selection box following the pointer from `start` until release, then reports its two corners. */
export function drag_box(start: PointerEvent, done: (a: ScreenPoint, b: ScreenPoint) => void): () => void {
    const a = { x: start.clientX, y: start.clientY };
    const box = document.createElement('div');
    box.dataset.testid = 'selection-box';
    box.style.cssText = 'position:fixed;border:1px dashed #6ea8fe;background:rgba(110,168,254,0.15);pointer-events:none;z-index:5';
    const draw = (event: PointerEvent): void => {
        if (event.pointerId !== start.pointerId) return;
        if (!box.isConnected) document.body.appendChild(box);
        box.style.left = `${Math.min(a.x, event.clientX)}px`;
        box.style.top = `${Math.min(a.y, event.clientY)}px`;
        box.style.width = `${Math.abs(event.clientX - a.x)}px`;
        box.style.height = `${Math.abs(event.clientY - a.y)}px`;
    };
    const cancel = (): void => {
        window.removeEventListener('pointermove', draw);
        window.removeEventListener('pointerup', end);
        window.removeEventListener('pointercancel', interrupted);
        window.removeEventListener('blur', cancel);
        box.remove();
    };
    const interrupted = (event: PointerEvent): void => { if (event.pointerId === start.pointerId) cancel(); };
    const end = (event: PointerEvent): void => {
        if (event.pointerId !== start.pointerId || event.button !== 0) return;
        cancel();
        done(a, { x: event.clientX, y: event.clientY });
    };
    window.addEventListener('pointermove', draw);
    window.addEventListener('pointerup', end);
    window.addEventListener('pointercancel', interrupted);
    window.addEventListener('blur', cancel);
    return cancel;
}

/** The ids of the objects whose centres are seen inside the box. */
export function ids_in_box(objects: ReadonlyMap<string, THREE.Object3D>, camera: THREE.Camera, view: DOMRect, a: ScreenPoint, b: ScreenPoint): string[] {
    return [...objects].filter(([, object]) => {
        const seen = object.position.clone().project(camera);
        return in_box({ x: view.left + ((seen.x + 1) / 2) * view.width, y: view.top + ((1 - seen.y) / 2) * view.height }, a, b);
    }).map(([id]) => id);
}

interface BenchPress {
    room: THREE.Group;
    ray: THREE.Raycaster;
    frames: readonly BenchFrame[];
    drawers: DrawerControl;
    events: WorkshopSceneEvents;
    level: FocusLevel;
    canvas: HTMLCanvasElement;
    meshes: ReadonlyMap<string, THREE.Object3D>;
    camera: THREE.Camera;
}

/** A drawer front toggles its tray. A drag on an empty bench top selects the enclosed items. */
export function press_bench(event: PointerEvent, host: BenchPress): (() => void) | undefined {
    const part = first_bench_part(host.ray, host.room);
    if (!part) return;
    const click = bench_part_click(part);
    const index = host.frames.findIndex(frame => frame.slot_id === click.slot_id);
    if (index < 0) return;
    if (click.drawer !== null) {
        if (click.is_front && host.drawers.wanted(click.slot_id) === click.drawer) {
            host.drawers.close(click.slot_id);
            return;
        }
        host.drawers.open(click.slot_id, click.drawer);
    }
    host.events.on_focus_request(index, click.level);
    if (click.level !== 'surface' || host.level !== 'surface') return;
    return drag_box(event, (a, b) => {
        if (Math.hypot(b.x - a.x, b.y - a.y) < 5) return;
        host.events.on_box_select(ids_in_box(host.meshes, host.camera, host.canvas.getBoundingClientRect(), a, b));
    });
}
