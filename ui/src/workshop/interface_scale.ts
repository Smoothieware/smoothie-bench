/** The scales offered for the workshop's panels and text, in percent. */
export const INTERFACE_SCALES = [80, 90, 100, 115, 130, 150] as const;

/** Applies a scale by resizing the root font, which every panel measures itself in; 100 restores the browser's own. */
export function apply_interface_scale(percent: number): void {
    document.documentElement.style.fontSize = percent === 100 ? '' : `${percent}%`;
}
