/**
 * The latest picture of each machine's running smoothie-control screen, posted by the hidden runner frames and drawn by the
 * 3D scene on that machine's panel. Keyed by workshop item id; a version number tells the scene when to redraw.
 */
export interface PanelFrame { version: number; image: CanvasImageSource; width: number; height: number }

const frames = new Map<string, PanelFrame>();
let next_version = 0;

export function set_panel_frame(item_id: string, image: ImageBitmap): void {
    const old = frames.get(item_id);
    if (old !== undefined && old.image instanceof ImageBitmap) old.image.close();
    next_version += 1;
    frames.set(item_id, { version: next_version, image, width: image.width, height: image.height });
}

export function panel_frame(item_id: string): PanelFrame | undefined { return frames.get(item_id); }

export function clear_panel_frame(item_id: string): void {
    const old = frames.get(item_id);
    if (old !== undefined && old.image instanceof ImageBitmap) old.image.close();
    frames.delete(item_id);
}

if (import.meta.env.DEV) (window as unknown as { __panel_frames?: unknown }).__panel_frames = () => [...frames.entries()].map(([id, frame]) => [id, frame.version, frame.width, frame.height]);
