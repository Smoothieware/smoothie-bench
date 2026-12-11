/** Dragging the bench name sideways moves the bench along the row. */

/** Horizontal drag that moves the bench one place. */
export const BENCH_DRAG_STEP_PX = 80;

/** Places to move for a drag of `dx_px`, kept inside a row of `count` benches; negative is left. */
export function bench_drag_places(dx_px: number, index: number, count: number): number {
    const places = Math.trunc(dx_px / BENCH_DRAG_STEP_PX);
    return Math.max(-index, Math.min(places, count - 1 - index));
}

/** Pointer handlers for the name; `move` gets the places once the drag ends. */
export function use_bench_drag(index: () => number, count: () => number, move: (places: number) => void) {
    let from_x: number | null = null;
    function start_bench_drag(event: PointerEvent): void {
        from_x = event.clientX;
        if (event.currentTarget instanceof Element) event.currentTarget.setPointerCapture(event.pointerId);
    }
    function end_bench_drag(event: PointerEvent): void {
        const places = from_x === null ? 0 : bench_drag_places(event.clientX - from_x, index(), count());
        from_x = null;
        if (places !== 0) move(places);
    }
    return { start_bench_drag, end_bench_drag };
}
