/**
 * Brings an element into view inside its own window only. `scrollIntoView` also moves every scrollable box further out,
 * the laptop and the room included.
 */
export function reveal(element: HTMLElement | null | undefined, is_at_top = false): void {
    if (!element) return;
    let pane = element.parentElement;
    while (pane !== null && !/auto|scroll/.test(getComputedStyle(pane).overflowY)) pane = pane.parentElement;
    if (pane === null) return;
    const outer = pane.getBoundingClientRect();
    const inner = element.getBoundingClientRect();
    const above = inner.top - outer.top;
    const below = inner.bottom - outer.bottom;
    if (is_at_top || above < 0) pane.scrollTop += above;
    else if (below > 0) pane.scrollTop += Math.min(below, above);
}
