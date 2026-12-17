// Ours
import type { Rng } from './cardboard';

/**
 * What ends up on a parcel's faces: the shipping label, stickers, printed handling marks, marker scrawl, an older
 * label torn half off, tape repairs, stains, scuffs, a crushed corner. Each decal draws in millimetres around its own
 * centre; `place` moves and turns the canvas there first. All of it is invented for the bench: the carrier, the
 * addresses and the numbers are synthetic.
 */

const SANS = 'Arial, Helvetica, "Liberation Sans", sans-serif';
const MARKER = '"Permanent Marker", "Comic Sans MS", "Segoe Print", "Bradley Hand", cursive';
/** Flexo ink printed on kraft: soaks in, never quite black. */
export const INK = 'rgba(28,22,20,0.86)';
const BLUE_INK = 'rgba(28,52,104,0.85)';

export type Ctx = CanvasRenderingContext2D;

/** Runs `draw` with the canvas moved to (x, y) mm on a face drawn at `ppm` pixels per mm, turned `deg`. */
export function place(context: Ctx, ppm: number, x: number, y: number, deg: number, draw: () => void, multiply = false): void {
    context.save();
    context.scale(ppm, ppm);
    context.translate(x, y);
    context.rotate((deg * Math.PI) / 180);
    if (multiply) context.globalCompositeOperation = 'multiply';
    draw();
    context.restore();
}

function text(context: Ctx, words: string, x: number, y: number, size: number, options: { bold?: boolean; align?: CanvasTextAlign; font?: string; color?: string } = {}): void {
    context.font = `${options.bold ? 'bold ' : ''}${size}px ${options.font ?? SANS}`;
    context.textAlign = options.align ?? 'left';
    context.textBaseline = 'middle';
    if (options.color !== undefined) context.fillStyle = options.color;
    context.fillText(words, x, y);
}

/** A paper rectangle with a soft shadow at its edge and a little curl at one corner. */
function paper(context: Ctx, w: number, h: number, rng: Rng, colour = '#f6f4ee'): void {
    context.fillStyle = 'rgba(40,25,10,0.25)';
    context.fillRect(-w / 2 + 0.6, -h / 2 + 0.8, w, h);
    context.fillStyle = colour;
    context.fillRect(-w / 2, -h / 2, w, h);
    // Thermal paper picks up grime.
    for (let index = 0; index < 20; index += 1) {
        context.fillStyle = `rgba(120,100,80,${rng.range(0.02, 0.07)})`;
        context.beginPath();
        context.ellipse(rng.range(-w / 2, w / 2), rng.range(-h / 2, h / 2), rng.range(2, 12), rng.range(1, 6), rng.range(0, 3), 0, Math.PI * 2);
        context.fill();
    }
    if (rng.chance(0.6)) {
        // A lifted corner: shaded triangle.
        const s = rng.range(4, 9);
        context.fillStyle = 'rgba(0,0,0,0.12)';
        context.beginPath(); context.moveTo(w / 2, -h / 2); context.lineTo(w / 2 - s, -h / 2); context.lineTo(w / 2, -h / 2 + s); context.fill();
    }
}

/** Random-looking bars of a 1D barcode, `w` by `h` mm. */
export function barcode(context: Ctx, rng: Rng, x: number, y: number, w: number, h: number): void {
    context.fillStyle = '#111';
    let at = x;
    while (at < x + w) {
        const bar = rng.pick([0.33, 0.33, 0.66, 1]);
        context.fillRect(at, y, bar, h);
        at += bar + rng.pick([0.33, 0.66, 0.66, 1]);
    }
}

/** A square 2D matrix code. */
function matrix_code(context: Ctx, rng: Rng, x: number, y: number, size: number): void {
    const cells = 18, cell = size / cells;
    context.fillStyle = '#111';
    for (let row = 0; row < cells; row += 1) for (let column = 0; column < cells; column += 1) {
        const edge = row === cells - 1 || column === 0;
        if (edge || rng.chance(0.47)) context.fillRect(x + column * cell, y + row * cell, cell, cell);
    }
}

export interface LabelInfo {
    /** Tracking number, also printed under the barcode. */
    tracking: string;
    weight_kg: number;
    /** A short description of the contents, printed small. */
    contents: string;
    service: string;
}

/** A 100 x 150 mm thermal shipping label from an invented carrier, for the workshop. */
export function shipping_label(context: Ctx, rng: Rng, info: LabelInfo): void {
    const w = 100, h = 150, l = -w / 2, t = -h / 2;
    paper(context, w, h, rng);
    context.fillStyle = '#151515';
    context.fillRect(l + 4, t + 4, 30, 12);
    text(context, 'BL', l + 19, t + 10.5, 9, { bold: true, align: 'center', color: '#f6f4ee' });
    text(context, 'BENCHLINE', l + 37, t + 7.5, 6.5, { bold: true, color: '#151515' });
    text(context, 'PARCEL NETWORK', l + 37, t + 13.5, 3.6, { color: '#151515' });
    text(context, info.service, l + w - 4, t + 10, 6, { bold: true, align: 'right' });
    context.fillRect(l + 3, t + 19, w - 6, 0.7);
    text(context, 'FROM: Workshop Supply Depot, Unit 4', l + 4, t + 24, 3.2);
    text(context, 'SHIP TO:', l + 4, t + 31, 3.4, { bold: true });
    text(context, 'THE WORKSHOP', l + 4, t + 37.5, 6, { bold: true });
    text(context, 'Bench row, Smoothie Lane 7', l + 4, t + 44, 4);
    text(context, 'Simulation Valley  SB-1000', l + 4, t + 49.5, 4);
    context.fillRect(l + 3, t + 54, w - 6, 0.7);
    context.fillRect(l + 3, t + 56, 40, 22);
    text(context, `S${rng.int(1, 9)} ${rng.int(10, 99)}`, l + 23, t + 67, 11, { bold: true, align: 'center', color: '#f6f4ee' });
    matrix_code(context, rng, l + w - 26, t + 56, 22);
    text(context, `${info.weight_kg.toFixed(1)} kg`, l + 48, t + 61, 5, { bold: true, color: '#151515' });
    text(context, '1 / 1', l + 48, t + 68, 4);
    text(context, `REF ${rng.int(100000, 999999)}`, l + 48, t + 74, 3);
    context.fillRect(l + 3, t + 80, w - 6, 0.7);
    barcode(context, rng, l + 8, t + 84, w - 16, 34);
    text(context, info.tracking, 0, t + 123, 4.6, { align: 'center', bold: true, color: '#151515' });
    context.fillRect(l + 3, t + 128, w - 6, 0.7);
    text(context, `Contents: ${info.contents}`.slice(0, 48), l + 4, t + 133, 3.2);
    text(context, 'Signature not required', l + 4, t + 139, 3);
    text(context, 'Synthetic bench label', l + 4, t + 144.5, 2.6, { color: '#555' });
}

/** A clear pouch with a printed front: "Packing list enclosed", the folded list visible inside. */
export function packing_pouch(context: Ctx, rng: Rng): void {
    const w = 120, h = 95;
    context.fillStyle = 'rgba(40,25,10,0.2)';
    context.fillRect(-w / 2 + 0.6, -h / 2 + 0.8, w, h);
    context.fillStyle = '#f4f2ec';
    context.fillRect(-w / 2 + 6, -h / 2 + 18, w - 12, h - 24);
    context.fillStyle = 'rgba(0,0,0,0.5)';
    for (let line = 0; line < 9; line += 1) context.fillRect(-w / 2 + 12, -h / 2 + 30 + line * 6, rng.range(30, w - 30), 1.1);
    context.fillStyle = '#c8211e';
    context.fillRect(-w / 2, -h / 2, w, 15);
    text(context, 'PACKING LIST ENCLOSED', 0, -h / 2 + 7.8, 7.4, { bold: true, align: 'center', color: '#fff' });
    // The plastic sleeve's sheen and crinkles.
    const sheen = context.createLinearGradient(-w / 2, -h / 2, w / 2, h / 2);
    sheen.addColorStop(0, 'rgba(255,255,255,0.0)');
    sheen.addColorStop(0.45, 'rgba(255,255,255,0.28)');
    sheen.addColorStop(0.55, 'rgba(255,255,255,0.0)');
    context.fillStyle = sheen;
    context.fillRect(-w / 2, -h / 2, w, h);
    context.strokeStyle = 'rgba(255,255,255,0.5)';
    context.lineWidth = 0.6;
    context.strokeRect(-w / 2, -h / 2, w, h);
}

/** Red "FRAGILE" sticker with a broken glass. */
export function fragile_sticker(context: Ctx, rng: Rng): void {
    const w = 110, h = 55;
    paper(context, w, h, rng, '#d42a22');
    context.strokeStyle = '#fff'; context.lineWidth = 1.6;
    context.strokeRect(-w / 2 + 3, -h / 2 + 3, w - 6, h - 6);
    text(context, 'FRAGILE', 12, -6, 17, { bold: true, align: 'center', color: '#fff' });
    text(context, 'HANDLE WITH CARE', 12, 12, 6.5, { bold: true, align: 'center', color: '#fff' });
    // Glass with a crack.
    context.strokeStyle = '#fff'; context.lineWidth = 2;
    context.beginPath();
    context.moveTo(-46, -18); context.lineTo(-30, -18); context.lineTo(-33, -2); context.quadraticCurveTo(-38, 4, -38, 6);
    context.lineTo(-38, 14); context.lineTo(-33, 17); context.lineTo(-43, 17); context.lineTo(-38, 14); context.moveTo(-38, 6);
    context.quadraticCurveTo(-43, 4, -43, -2); context.lineTo(-46, -18);
    context.stroke();
    context.lineWidth = 1.2;
    context.beginPath(); context.moveTo(-39, -18); context.lineTo(-37, -11); context.lineTo(-41, -7); context.lineTo(-38, -2); context.stroke();
}

/** Yellow and black heavy-goods sticker with the weight. */
export function heavy_sticker(context: Ctx, rng: Rng, kg: number): void {
    const s = 80;
    paper(context, s, s, rng, '#f2c418');
    context.fillStyle = '#111';
    context.fillRect(-s / 2 + 3, -s / 2 + 3, s - 6, 18);
    text(context, 'HEAVY', 0, -s / 2 + 12.5, 13, { bold: true, align: 'center', color: '#f2c418' });
    text(context, `${Math.round(kg)} kg`, 0, 6, 22, { bold: true, align: 'center', color: '#111' });
    text(context, 'TEAM LIFT', 0, 28, 8, { bold: true, align: 'center', color: '#111' });
}

/** A tilt indicator: a white sticker with an arrow-shaped window and beads that would run out if tipped. */
export function tilt_indicator(context: Ctx, rng: Rng): void {
    const w = 46, h = 76;
    paper(context, w, h, rng, '#fbfbf6');
    text(context, 'TILT', 0, -h / 2 + 7, 6, { bold: true, align: 'center', color: '#1b1b1b' });
    context.fillStyle = '#26323d';
    context.beginPath(); context.moveTo(0, -h / 2 + 14); context.lineTo(14, -h / 2 + 28); context.lineTo(5, -h / 2 + 28); context.lineTo(5, 16); context.lineTo(-5, 16); context.lineTo(-5, -h / 2 + 28); context.lineTo(-14, -h / 2 + 28); context.fill();
    context.fillStyle = '#e8eef2';
    context.fillRect(-2.5, -8, 5, 22);
    context.fillStyle = '#1d7ad1';
    for (let bead = 0; bead < 3; bead += 1) { context.beginPath(); context.arc(0, 11 - bead * 2.4, 1.1, 0, Math.PI * 2); context.fill(); }
    text(context, 'DO NOT TIP', 0, h / 2 - 12, 4.6, { bold: true, align: 'center', color: '#c8211e' });
    text(context, 'Indicator', 0, h / 2 - 6, 3.4, { align: 'center', color: '#333' });
}

/** Printed "this way up": two arrows over a bar. */
export function this_way_up(context: Ctx, size: number, ink = INK): void {
    context.fillStyle = ink;
    const u = size / 10;
    for (const dx of [-2.6, 2.6]) {
        context.beginPath();
        context.moveTo(dx * u, -4.5 * u); context.lineTo((dx + 2) * u, -1.5 * u); context.lineTo((dx + 0.8) * u, -1.5 * u);
        context.lineTo((dx + 0.8) * u, 3 * u); context.lineTo((dx - 0.8) * u, 3 * u); context.lineTo((dx - 0.8) * u, -1.5 * u); context.lineTo((dx - 2) * u, -1.5 * u);
        context.fill();
    }
    context.fillRect(-5 * u, 3.8 * u, 10 * u, 1 * u);
    context.strokeStyle = ink; context.lineWidth = u * 0.4;
    context.strokeRect(-5.6 * u, -5.4 * u, 11.2 * u, 11.2 * u);
}

/** The row of printed handling symbols: keep dry, fragile, this way up, do not stack. */
export function handling_row(context: Ctx, ink = INK): void {
    const s = 26;
    context.strokeStyle = ink; context.fillStyle = ink; context.lineWidth = 1.2;
    for (let index = 0; index < 4; index += 1) context.strokeRect(-2 * s + index * s + 1, -s / 2, s - 2, s);
    // Umbrella with rain.
    let x = -1.5 * s;
    context.beginPath(); context.arc(x, 0, 8, Math.PI, 0); context.closePath(); context.fill();
    context.beginPath(); context.moveTo(x, 0); context.lineTo(x, 8); context.arc(x - 2, 8, 2, 0, Math.PI); context.stroke();
    for (const dx of [-7, -2, 3, 8]) { context.beginPath(); context.moveTo(x + dx, -11); context.lineTo(x + dx - 1, -9); context.stroke(); }
    // Glass.
    x = -0.5 * s;
    context.beginPath(); context.moveTo(x - 6, -9); context.lineTo(x + 6, -9); context.quadraticCurveTo(x + 6, 1, x, 2); context.quadraticCurveTo(x - 6, 1, x - 6, -9); context.fill();
    context.fillRect(x - 0.8, 2, 1.6, 6); context.fillRect(x - 5, 8, 10, 1.6);
    // Up arrows.
    x = 0.5 * s;
    for (const dx of [-4, 4]) { context.beginPath(); context.moveTo(x + dx, -10); context.lineTo(x + dx + 3.5, -5); context.lineTo(x + dx - 3.5, -5); context.fill(); context.fillRect(x + dx - 1, -5, 2, 12); }
    context.fillRect(x - 9, 9, 18, 1.5);
    // Do not stack: boxes with a cross.
    x = 1.5 * s;
    context.strokeRect(x - 6, -2, 12, 9); context.strokeRect(x - 5, -10, 10, 7);
    context.lineWidth = 1.8;
    context.beginPath(); context.moveTo(x - 9, -12); context.lineTo(x + 9, 10); context.moveTo(x + 9, -12); context.lineTo(x - 9, 10); context.stroke();
}

/** The round maker's stamp found on the bottom flap of every corrugated box. */
export function box_certificate(context: Ctx, double_wall: boolean, ink = INK): void {
    context.strokeStyle = ink; context.fillStyle = ink; context.lineWidth = 1.1;
    context.beginPath(); context.arc(0, 0, 28, 0, Math.PI * 2); context.stroke();
    context.beginPath(); context.arc(0, 0, 24, 0, Math.PI * 2); context.stroke();
    text(context, 'BOX MAKER', 0, -14, 4.4, { bold: true, align: 'center' });
    text(context, double_wall ? 'DOUBLE WALL' : 'SINGLE WALL', 0, -6, 3.8, { align: 'center' });
    text(context, double_wall ? 'EDGE CRUSH 48' : 'EDGE CRUSH 32', 0, 2, 3.8, { bold: true, align: 'center' });
    text(context, double_wall ? 'GROSS WT 45 kg' : 'GROSS WT 30 kg', 0, 10, 3.4, { align: 'center' });
    text(context, 'SIZE LIMIT 2300 mm', 0, 17, 3, { align: 'center' });
}

/** The three chasing arrows and a line about recycled fibre. */
export function recycle_mark(context: Ctx, ink = INK): void {
    context.strokeStyle = ink; context.fillStyle = ink; context.lineWidth = 2.2;
    for (let index = 0; index < 3; index += 1) {
        const a = (index * 2 * Math.PI) / 3 - Math.PI / 2;
        context.beginPath(); context.arc(0, 0, 9, a + 0.3, a + 1.75); context.stroke();
        const tip = a + 1.95;
        context.beginPath();
        context.moveTo(Math.cos(tip) * 9, Math.sin(tip) * 9);
        context.lineTo(Math.cos(a + 1.6) * 12.5, Math.sin(a + 1.6) * 12.5);
        context.lineTo(Math.cos(a + 1.6) * 5.5, Math.sin(a + 1.6) * 5.5);
        context.fill();
    }
    text(context, 'Made from recycled fibre. Please recycle.', 17, 0, 4, {});
}

/** Two figures lifting together. */
export function two_person_lift(context: Ctx, ink = INK): void {
    context.strokeStyle = ink; context.fillStyle = ink; context.lineWidth = 2.2; context.lineCap = 'round';
    for (const dx of [-14, 14]) {
        context.beginPath(); context.arc(dx, -16, 3.4, 0, Math.PI * 2); context.fill();
        context.beginPath(); context.moveTo(dx, -12); context.lineTo(dx, 2); context.lineTo(dx - 4, 14); context.moveTo(dx, 2); context.lineTo(dx + 4, 14);
        context.moveTo(dx, -8); context.lineTo(dx * 0.4, -3); context.stroke();
    }
    context.fillRect(-7, -8, 14, 9);
    text(context, '2 PERSON LIFT', 0, 22, 5, { bold: true, align: 'center' });
}

/** The maker's print on a machine carton: an outline of a small mill and its name. */
export function machine_print(context: Ctx, title: string, subtitle: string): void {
    context.strokeStyle = BLUE_INK; context.fillStyle = BLUE_INK; context.lineWidth = 2.4;
    context.strokeRect(-70, 20, 90, 10);
    context.strokeRect(-62, -40, 10, 60); context.strokeRect(-8, -40, 10, 60);
    context.strokeRect(-66, -48, 72, 10);
    context.strokeRect(-36, -38, 14, 26);
    context.beginPath(); context.moveTo(-29, -12); context.lineTo(-29, -2); context.stroke();
    context.fillRect(-46, 12, 34, 6);
    text(context, title, 32, -16, 18, { bold: true });
    text(context, subtitle, 32, 6, 8);
    context.fillRect(32, 14, 130, 1.6);
    text(context, 'SIMULATED EQUIPMENT', 32, 22, 5.5, { bold: true });
}

/** Handwriting in black marker. */
export function marker(context: Ctx, rng: Rng, words: string, size: number): void {
    context.font = `${size}px ${MARKER}`;
    context.textAlign = 'center'; context.textBaseline = 'middle';
    context.fillStyle = rng.chance(0.75) ? 'rgba(18,18,22,0.9)' : 'rgba(30,60,150,0.85)';
    context.fillText(words, 0, 0);
    if (rng.chance(0.4)) {
        context.strokeStyle = context.fillStyle; context.lineWidth = size * 0.09; context.lineCap = 'round';
        context.beginPath();
        const width = context.measureText(words).width;
        context.ellipse(0, 0, width * 0.7, size * 0.85, 0, 0, Math.PI * 2);
        context.stroke();
    }
}

/** What is left of an older label: torn paper, a scrap of barcode, crossed out in marker. */
export function old_label(context: Ctx, rng: Rng): void {
    const w = 90, h = 70;
    context.save();
    context.beginPath();
    context.moveTo(-w / 2, -h / 2);
    for (let x = -w / 2; x <= w / 2; x += 6) context.lineTo(x, -h / 2 + rng.range(0, 8));
    context.lineTo(w / 2, h / 2 - rng.range(10, 30));
    for (let x = w / 2; x >= -w / 2; x -= 5) context.lineTo(x, h / 2 - rng.range(0, 24));
    context.closePath();
    context.clip();
    context.fillStyle = 'rgba(238,234,222,0.92)';
    context.fillRect(-w / 2, -h / 2, w, h);
    // Paper torn down to the fibre in patches.
    for (let index = 0; index < 7; index += 1) {
        context.fillStyle = `rgba(210,190,160,${rng.range(0.5, 0.9)})`;
        context.beginPath(); context.ellipse(rng.range(-w / 2, w / 2), rng.range(-h / 2, h / 2), rng.range(4, 14), rng.range(3, 8), rng.range(0, 3), 0, Math.PI * 2); context.fill();
    }
    context.globalAlpha = 0.55;
    barcode(context, rng, -w / 2 + 8, -8, w - 20, 18);
    context.globalAlpha = 0.5;
    text(context, 'RETURN TO SENDER', -w / 2 + 8, -24, 5, { bold: true, color: '#333' });
    context.restore();
    context.strokeStyle = 'rgba(15,15,18,0.92)'; context.lineWidth = 3.2; context.lineCap = 'round';
    context.beginPath();
    for (let pass = 0; pass < 3; pass += 1) { context.moveTo(-w / 2 + rng.range(0, 8), -h / 2 + pass * 18 + rng.range(0, 6)); context.lineTo(w / 2 - rng.range(0, 8), -h / 2 + pass * 18 + rng.range(14, 24)); }
    context.stroke();
}

/** A strip of tape stuck on for no clear reason, ends torn ragged. */
export function tape_patch(context: Ctx, rng: Rng, length: number, colour = 'rgba(160,104,48,0.62)'): void {
    const w = 48;
    context.fillStyle = colour;
    context.beginPath();
    context.moveTo(-length / 2, -w / 2);
    for (let y = -w / 2; y <= w / 2; y += 4) context.lineTo(-length / 2 + rng.range(-2.5, 2.5), y);
    for (let y = w / 2; y >= -w / 2; y -= 4) context.lineTo(length / 2 + rng.range(-2.5, 2.5), y);
    context.closePath();
    context.fill();
    context.fillStyle = 'rgba(255,255,255,0.14)';
    context.fillRect(-length / 2, -w / 2, length, 1.4);
    for (let index = 0; index < 4; index += 1) {
        context.strokeStyle = 'rgba(255,255,255,0.15)'; context.lineWidth = 0.8;
        const x = rng.range(-length / 2, length / 2);
        context.beginPath(); context.moveTo(x, -w / 2); context.lineTo(x + rng.range(-6, 6), w / 2); context.stroke();
    }
}

/** A dried water or coffee ring. */
export function stain(context: Ctx, rng: Rng, radius: number): void {
    const ring = context.createRadialGradient(0, 0, radius * 0.55, 0, 0, radius);
    const dark = rng.chance(0.5) ? '70,40,15' : '90,60,30';
    ring.addColorStop(0, `rgba(${dark},0.05)`);
    ring.addColorStop(0.85, `rgba(${dark},0.12)`);
    ring.addColorStop(0.95, `rgba(${dark},0.32)`);
    ring.addColorStop(1, `rgba(${dark},0)`);
    context.fillStyle = ring;
    context.save();
    context.scale(1, rng.range(0.75, 1));
    context.beginPath(); context.arc(0, 0, radius, 0, Math.PI * 2); context.fill();
    context.restore();
}

/** A jagged puncture with the flutes showing inside. */
export function puncture(context: Ctx, rng: Rng, size: number): void {
    context.fillStyle = 'rgba(40,24,10,0.35)';
    context.beginPath(); context.ellipse(1, 1.5, size * 0.75, size * 0.42, 0, 0, Math.PI * 2); context.fill();
    context.fillStyle = 'rgb(116,80,44)';
    context.beginPath();
    for (let index = 0; index < 12; index += 1) {
        const a = (index / 12) * Math.PI * 2, r = size * rng.range(0.32, 0.6);
        if (index === 0) context.moveTo(Math.cos(a) * r, Math.sin(a) * r * 0.6); else context.lineTo(Math.cos(a) * r, Math.sin(a) * r * 0.6);
    }
    context.closePath(); context.fill();
    context.strokeStyle = 'rgba(210,170,120,0.9)'; context.lineWidth = 0.8;
    for (let x = -size * 0.4; x < size * 0.4; x += 2.4) { context.beginPath(); context.moveTo(x, -size * 0.2); context.lineTo(x + 0.8, size * 0.2); context.stroke(); }
}

/**
 * Wear over a whole face `w` by `h` mm: dirtier toward the bottom, rubbed lighter along the edges, scuff marks,
 * maybe a crushed corner with its creases, and a scatter of small dents.
 */
export function weather(context: Ctx, rng: Rng, w: number, h: number, ppm: number, rough: number): void {
    place(context, ppm, 0, 0, 0, () => {
        const ground = context.createLinearGradient(0, h, 0, h - Math.min(h * 0.4, 120));
        ground.addColorStop(0, `rgba(60,40,20,${0.2 * rough})`);
        ground.addColorStop(1, 'rgba(60,40,20,0)');
        context.fillStyle = ground;
        context.fillRect(0, 0, w, h);
        // Rubbed edges.
        context.strokeStyle = `rgba(240,215,175,${0.25 * rough})`; context.lineWidth = 2.2;
        context.strokeRect(1, 1, w - 2, h - 2);
        context.strokeStyle = `rgba(70,45,20,${0.18 * rough})`; context.lineWidth = 0.8;
        context.strokeRect(0.4, 0.4, w - 0.8, h - 0.8);
        // Scuffs.
        for (let index = 0; index < Math.round(6 * rough); index += 1) {
            const x = rng.range(0, w), y = rng.range(h * 0.2, h);
            context.strokeStyle = `rgba(${rng.chance(0.5) ? '60,55,50' : '235,215,185'},${rng.range(0.1, 0.25)})`;
            context.lineWidth = rng.range(1, 4);
            context.lineCap = 'round';
            context.beginPath(); context.moveTo(x, y); context.quadraticCurveTo(x + rng.range(-20, 20), y + rng.range(-6, 6), x + rng.range(-40, 40), y + rng.range(-8, 8)); context.stroke();
        }
        // Dents: a soft dark crescent with a light rim.
        for (let index = 0; index < Math.round(3 * rough); index += 1) {
            const x = rng.range(10, w - 10), y = rng.range(10, h - 10), r = rng.range(4, 12);
            context.fillStyle = 'rgba(60,35,12,0.13)';
            context.beginPath(); context.ellipse(x, y, r, r * 0.6, rng.range(0, 3), 0, Math.PI * 2); context.fill();
            context.strokeStyle = 'rgba(255,240,210,0.18)'; context.lineWidth = 0.8;
            context.beginPath(); context.ellipse(x - 0.8, y - 0.8, r, r * 0.6, 0, Math.PI * 1.1, Math.PI * 1.9); context.stroke();
        }
        if (rng.chance(0.45 * rough)) {
            // A crushed corner: shading and creases fanning from the corner.
            const left = rng.chance(0.5), top = rng.chance(0.6);
            const cx = left ? 0 : w, cy = top ? 0 : h, s = rng.range(28, 60);
            const shade = context.createRadialGradient(cx, cy, 0, cx, cy, s);
            shade.addColorStop(0, 'rgba(50,28,8,0.38)');
            shade.addColorStop(1, 'rgba(50,28,8,0)');
            context.fillStyle = shade;
            context.fillRect(cx - s, cy - s, s * 2, s * 2);
            context.lineWidth = 0.9;
            for (let index = 0; index < 5; index += 1) {
                const a = rng.range(0, Math.PI / 2), r = s * rng.range(0.4, 0.95);
                const ex = cx + (left ? 1 : -1) * Math.cos(a) * r, ey = cy + (top ? 1 : -1) * Math.sin(a) * r;
                context.strokeStyle = 'rgba(45,25,8,0.45)';
                context.beginPath(); context.moveTo(cx, cy); context.lineTo(ex, ey); context.stroke();
                context.strokeStyle = 'rgba(255,235,200,0.3)';
                context.beginPath(); context.moveTo(cx + 0.8, cy + 0.8); context.lineTo(ex + 0.8, ey + 0.8); context.stroke();
            }
        }
    });
}
