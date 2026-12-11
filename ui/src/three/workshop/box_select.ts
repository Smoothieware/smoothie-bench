import type * as THREE from 'three';

/** A point on the screen in client pixels. */
export interface ScreenPoint { x: number; y: number }

/** Whether a point lies inside the box dragged from `a` to `b`, whichever corner came first. */
export function in_box(point: ScreenPoint, a: ScreenPoint, b: ScreenPoint): boolean {
    return point.x >= Math.min(a.x, b.x) && point.x <= Math.max(a.x, b.x) && point.y >= Math.min(a.y, b.y) && point.y <= Math.max(a.y, b.y);
}

/** Draws a selection box following the pointer from `start` until release, then reports its two corners. */
export function drag_box(start: PointerEvent, done: (a: ScreenPoint, b: ScreenPoint) => void): void {
    const a = { x: start.clientX, y: start.clientY };
    const box = document.createElement('div');
    box.dataset.testid = 'selection-box';
    box.style.cssText = 'position:fixed;border:1px dashed #6ea8fe;background:rgba(110,168,254,0.15);pointer-events:none;z-index:5';
    const draw = (event: PointerEvent): void => {
        if (!box.isConnected) document.body.appendChild(box);
        box.style.left = `${Math.min(a.x, event.clientX)}px`;
        box.style.top = `${Math.min(a.y, event.clientY)}px`;
        box.style.width = `${Math.abs(event.clientX - a.x)}px`;
        box.style.height = `${Math.abs(event.clientY - a.y)}px`;
    };
    const end = (event: PointerEvent): void => {
        window.removeEventListener('pointermove', draw);
        box.remove();
        done(a, { x: event.clientX, y: event.clientY });
    };
    window.addEventListener('pointermove', draw);
    window.addEventListener('pointerup', end, { once: true });
}

/** The ids of the objects whose centres are seen inside the box. */
export function ids_in_box(objects: ReadonlyMap<string, THREE.Object3D>, camera: THREE.Camera, view: DOMRect, a: ScreenPoint, b: ScreenPoint): string[] {
    return [...objects].filter(([, object]) => {
        const seen = object.position.clone().project(camera);
        return in_box({ x: view.left + ((seen.x + 1) / 2) * view.width, y: view.top + ((1 - seen.y) / 2) * view.height }, a, b);
    }).map(([id]) => id);
}
