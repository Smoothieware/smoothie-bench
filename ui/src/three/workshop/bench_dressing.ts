import * as THREE from 'three';

import type { BenchFrame } from './workshop_layout';
import { wall_top_y } from './workshop_layout';
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { DEFAULT_LOOK, panel_of, pen_of, stencil_of } from '../../workshop/plate_style';
import type { PlateLook } from '../../workshop/plate_style';

/** Draws a plate's face onto a canvas; the 3D plate and the workbench overlay share it. */
/** Where the written text ended up on the canvas, in pixels (the workbench draws its caret from it). */
export interface TextBox { centre_x: number; centre_y: number; half_width: number; size: number }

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

/** The name plate over a bench's pegboard; it carries its bench's slot id so a double click can find it. */
function plate(text: string, look: PlateLook, slot_id: string): THREE.Mesh {
    const canvas = document.createElement('canvas');
    canvas.width = 512; canvas.height = 80;
    paint_plate(canvas, text, look);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace; // else the colours come out washed out
    const mesh = new THREE.Mesh(new THREE.PlaneGeometry(0.5, 0.078), new THREE.MeshBasicMaterial({ map: texture }));
    mesh.name = 'bench-plate';
    mesh.userData['plate_slot'] = slot_id;
    return mesh;
}

/** The name plate of one bench. Desk lamps are items from the shop (task_lamp.ts), not part of the bench. */
export function bench_dressing(frame: BenchFrame, label: string, look: PlateLook = DEFAULT_LOOK): THREE.Group {
    const group = new THREE.Group();
    group.name = 'dressing';
    const back_z = -frame.depth / 2;
    const name = plate(label, look, frame.slot_id);
    name.position.set(frame.left_x + (frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m) / 2, wall_top_y(frame) - 0.235, back_z + 0.02);
    group.add(name);
    return group;
}
