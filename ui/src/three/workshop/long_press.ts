/** How long a finger rests on something before it counts as a right click, and how far it may wander. */
const HOLD_MS = 500;
const SLOP_PX = 10;

/** Calls `fire` when a touch rests in one place on the element. Returns the function that detaches it. */
export function watch_long_press(element: HTMLElement, fire: (event: PointerEvent) => void): () => void {
    let timer: ReturnType<typeof setTimeout> | null = null;
    let start: { x: number; y: number } = { x: 0, y: 0 };
    const cancel = (): void => { if (timer !== null) clearTimeout(timer); timer = null; };
    const down = (event: PointerEvent): void => {
        cancel();
        if (event.pointerType !== 'touch') return;
        start = { x: event.clientX, y: event.clientY };
        timer = setTimeout(() => { timer = null; fire(event); }, HOLD_MS);
    };
    const move = (event: PointerEvent): void => { if (Math.hypot(event.clientX - start.x, event.clientY - start.y) > SLOP_PX) cancel(); };
    element.addEventListener('pointerdown', down);
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', cancel);
    window.addEventListener('pointercancel', cancel);
    return () => {
        cancel();
        element.removeEventListener('pointerdown', down);
        window.removeEventListener('pointermove', move);
        window.removeEventListener('pointerup', cancel);
        window.removeEventListener('pointercancel', cancel);
    };
}
