// External
import * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import { DEFAULT_LOOK, look_of_item, panel_of, pen_of, stencil_of } from '../../workshop/plate_style';
import type { PlateLook } from '../../workshop/plate_style';

/** Where the written text ended up on the canvas, in pixels (the workbench draws its caret from it). */
export interface TextBox { centre_x: number; centre_y: number; half_width: number; size: number }

/** Draws a plate's face onto a canvas; the plate on the wall and the one on the desk share it. */
export function paint_plate(canvas: HTMLCanvasElement, text: string, look: PlateLook): TextBox | null {
    const draw = canvas.getContext('2d');
    if (draw === null) return null;
    const panel = panel_of(look);
    const stencil = stencil_of(look);
    const { width, height } = canvas;
    draw.fillStyle = panel.edge; draw.fillRect(0, 0, width, height);
    draw.fillStyle = panel.face; draw.fillRect(panel.edge_px, panel.edge_px, width - 2 * panel.edge_px, height - 2 * panel.edge_px);
    if (panel.has_screws) {
        draw.fillStyle = panel.edge;
        for (const [x, y] of [[0.035, 0.2], [0.965, 0.2], [0.035, 0.8], [0.965, 0.8]] as const) { draw.beginPath(); draw.arc(width * x, height * y, height * 0.06, 0, Math.PI * 2); draw.fill(); }
    }
    const shown = text.slice(0, 28);
    let size = height * 0.5;
    draw.textAlign = 'center'; draw.textBaseline = 'middle'; draw.fillStyle = pen_of(look).colour;
    const set_font = (): void => { draw.font = `${stencil.is_italic ? 'italic ' : ''}${stencil.weight} ${Math.round(size)}px ${stencil.family}`; };
    set_font();
    while (size > 10 && draw.measureText(shown).width > width * 0.84) { size -= 2; set_font(); }
    draw.fillText(shown, width / 2, height * 0.53);
    return { centre_x: width / 2, centre_y: height * 0.53, half_width: draw.measureText(shown).width / 2, size };
}

const MM = 0.001;

/** The plate as it hangs on the pegboard: a thin slab whose front face carries the name, in the look stored on the item. */
export function build_plate_visual(item: Item, entry: ShopEntry): THREE.Group {
    const [w, d, h] = entry.size_mm.map(v => v * MM) as [number, number, number];
    const look: PlateLook = look_of_item(item) ?? DEFAULT_LOOK;
    const canvas = document.createElement('canvas');
    canvas.width = 512; canvas.height = Math.round(512 * (h / w));
    paint_plate(canvas, item.name, look);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace; // else the colours come out washed out
    const edge = new THREE.MeshStandardMaterial({ color: panel_of(look).edge, roughness: 0.7 });
    const face = new THREE.MeshBasicMaterial({ map: texture });
    const slab = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), [edge, edge, edge, edge, face, edge]);
    slab.name = 'body';
    const group = new THREE.Group();
    group.name = 'visual:name_plate';
    group.add(slab);
    return group;
}
