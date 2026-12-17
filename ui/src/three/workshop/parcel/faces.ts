// External
import * as THREE from 'three';

// Ours
import { Rng, canvas_of, fill_kraft, seed_of, shared } from './cardboard';
import type { Kraft } from './cardboard';
import {
    INK, box_certificate, fragile_sticker, handling_row, heavy_sticker, machine_print, marker, old_label, packing_pouch, place, puncture,
    recycle_mark, shipping_label, stain, tape_patch, this_way_up, tilt_indicator, two_person_lift, weather,
} from './decals';

/** The faces of a carton, painted once per parcel. Top: x right, z down the canvas; sides as seen from outside. */
export interface CartonFaces {
    top: THREE.Texture | null;
    front: THREE.Texture | null;
    back: THREE.Texture | null;
    left: THREE.Texture | null;
    right: THREE.Texture | null;
    bottom: THREE.Texture | null;
}

export type CartonStyle = 'carton' | 'machine' | 'pallet';

export interface CartonLook {
    /** Seeds every random choice: the parcel's item id. */
    seed: string;
    style: CartonStyle;
    /** Outer size in mm: width (x), depth (z), height (y). */
    size_mm: readonly [number, number, number];
    weight_kg: number;
    contents: string;
}

/** Pixels per millimetre for a face: sharp text on small boxes, capped for big ones. */
function ppm_for(w: number, h: number): number { return Math.min(3, 1024 / Math.max(w, h)); }

export function face(w: number, h: number, tone: Kraft, flutes: 'x' | 'y', draw: (context: CanvasRenderingContext2D, ppm: number) => void): THREE.Texture | null {
    const ppm = ppm_for(w, h);
    const made = canvas_of(w * ppm, h * ppm);
    if (made === null) return null;
    fill_kraft(made.context, made.canvas.width, made.canvas.height, tone, ppm, flutes);
    draw(made.context, ppm);
    const texture = new THREE.CanvasTexture(made.canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.anisotropy = 4;
    return texture;
}

const looks = new Map<string, CartonFaces>();
const KEEP = 24;

/** Painted faces for a parcel, kept between room rebuilds (oldest dropped past a couple of dozen parcels). */
export function carton_faces(look: CartonLook): CartonFaces {
    const key = `${look.seed}:${look.style}:${look.size_mm.join('x')}`;
    const known = looks.get(key);
    if (known !== undefined) { looks.delete(key); looks.set(key, known); return known; }
    const made = paint_carton(look);
    for (const texture of Object.values(made)) if (texture !== null) shared(texture);
    looks.set(key, made);
    while (looks.size > KEEP) {
        const [oldest, faces] = looks.entries().next().value as [string, CartonFaces];
        looks.delete(oldest);
        for (const texture of Object.values(faces)) texture?.dispose();
    }
    return made;
}

/** Drops a parcel's faces once it is opened. */
export function forget_carton(seed: string): void {
    for (const [key, faces] of [...looks]) {
        if (!key.startsWith(`${seed}:`)) continue;
        looks.delete(key);
        for (const texture of Object.values(faces)) texture?.dispose();
    }
}

const SCRAWLS = ['#2', 'A-14', 'x3', 'KEEP DRY', 'B12', '3/4', 'OK', 'RTN', 'L', 'BAY 6', '17', 'MILL', 'SPARES'];

function paint_carton(look: CartonLook): CartonFaces {
    const [w, d, h] = look.size_mm;
    const rng = new Rng(seed_of(look.seed));
    const heavy = look.style !== 'carton';
    const tone: Kraft = heavy ? 'heavy' : rng.chance(0.15) ? 'inner' : 'outer';
    const rough = heavy ? rng.range(0.6, 1.1) : rng.range(0.4, 1.3);
    const reused = !heavy && rng.chance(0.4);
    const tracking = `BL ${rng.int(1000, 9999)} ${rng.int(1000, 9999)} ${rng.int(10, 99)}`;
    const ink = heavy ? 'rgba(28,52,104,0.85)' : INK;
    const label_on_front_half = rng.chance(0.5);
    const extras = { pouch: rng.chance(0.55), fragile: rng.chance(heavy ? 0.9 : 0.45), stain: rng.chance(0.35 * rough), hole: rng.chance(0.25 * rough) };
    const top = face(w, d, tone, 'y', (context, ppm) => {
        weather(context, new Rng(rng.int(1, 1e9)), w, d, ppm, rough * 0.6);
        const half = d / 2 - 30;
        // The label goes on one flap, turned so its long side runs along the box when the flap is narrow.
        const turned = half < 160;
        const fit = Math.min(1, turned ? Math.min((half - 6) / 100, (w * 0.55) / 150) : Math.min((half - 6) / 150, (w * 0.5) / 100));
        const label_y = label_on_front_half ? d / 2 + 26 + (half * 0.5) : d / 2 - 26 - (half * 0.5);
        const label_x = w * (rng.chance(0.5) ? 0.3 : 0.7) + rng.range(-8, 8);
        if (fit > 0.45) {
            place(context, ppm, label_x, label_y, (turned ? 90 : 0) + rng.range(-4, 4), () => {
                context.scale(fit, fit);
                shipping_label(context, new Rng(rng.int(1, 1e9)), { tracking, weight_kg: look.weight_kg, contents: look.contents, service: heavy ? 'FREIGHT' : rng.pick(['EXPRESS', 'STANDARD', 'NEXT DAY']) });
            });
        }
        const other_y = label_on_front_half ? d / 2 - 30 - half * 0.5 : d / 2 + 30 + half * 0.5;
        const other_x = label_x < w / 2 ? w * 0.68 : w * 0.32;
        const room = Math.min(half / 100, (w * 0.4) / 120);
        if (extras.pouch && room > 0.55) place(context, ppm, other_x, other_y, rng.range(-6, 6), () => { context.scale(Math.min(1, room), Math.min(1, room)); packing_pouch(context, new Rng(rng.int(1, 1e9))); });
        else if (rng.chance(0.7)) place(context, ppm, other_x, other_y, rng.range(-15, 15), () => marker(context, new Rng(rng.int(1, 1e9)), rng.pick(SCRAWLS), Math.min(28, half * 0.4)));
        if (extras.stain) place(context, ppm, rng.range(w * 0.15, w * 0.85), rng.range(d * 0.1, d * 0.9), 0, () => stain(context, new Rng(rng.int(1, 1e9)), rng.range(18, 38)), true);
    });
    const side = (fw: number, fh: number, which: 'front' | 'back' | 'left' | 'right'): THREE.Texture | null => face(fw, fh, tone, 'x', (context, ppm) => {
        const local = new Rng(rng.int(1, 1e9));
        weather(context, local, fw, fh, ppm, rough);
        const long = which === 'front' || which === 'back';
        const at = (x: number, y: number, deg: number, draw: () => void, multiply = false): void => place(context, ppm, x, y, deg, draw, multiply);
        if (heavy && long) {
            const s = Math.min(1, (fw * 0.8) / 240, (fh * 0.5) / 80);
            at(fw * 0.42, fh * 0.32, 0, () => { context.scale(s, s); machine_print(context, look.style === 'pallet' ? 'CNC ROUTER' : 'CNC MACHINE', 'Desktop machine tool, fully assembled'); }, true);
        }
        if (!long) {
            const s = Math.min(1.4, (fw * 0.25) / 11);
            at(fw * 0.18, fh * 0.16, 0, () => this_way_up(context, 11 * s, ink), true);
            at(fw * 0.82, fh * 0.16, 0, () => this_way_up(context, 11 * s, ink), true);
            if (heavy) at(fw * 0.5, fh * 0.62, 0, () => { const k = Math.min(1.3, fw / 160); context.scale(k, k); two_person_lift(context, ink); }, true);
        }
        if (which === 'front') {
            const k = Math.min(1, (fw * 0.5) / 104, (fh * 0.4) / 26);
            at(fw - 60 * k - 10, fh - 22 * k, 0, () => { context.scale(k, k); handling_row(context, ink); }, true);
            if (heavy) {
                at(fw * 0.86, fh * 0.3, rng.range(-3, 3), () => { const s = Math.min(1, fh / 260); context.scale(s, s); heavy_sticker(context, local, look.weight_kg); });
                at(fw * 0.12, fh * 0.62, 0, () => { const s = Math.min(1, fh / 220); context.scale(s, s); tilt_indicator(context, local); });
            }
        }
        if (which === 'back') {
            const k = Math.min(1, fw / 260);
            at(14 * k, fh - 14 * k, 0, () => { context.scale(k, k); recycle_mark(context, ink); }, true);
        }
        if (extras.fragile && which === (heavy ? 'front' : rng.pick(['front', 'back', 'left', 'right']))) {
            const k = Math.min(1, (fw * 0.5) / 110, (fh * 0.4) / 55);
            at(fw * (heavy ? 0.5 : local.range(0.3, 0.7)), fh * (heavy ? 0.8 : local.range(0.35, 0.65)), local.range(-8, 8), () => { context.scale(k, k); fragile_sticker(context, local); });
        }
        if (reused && which === 'left') {
            const k = Math.min(1, fw / 140, fh / 120);
            at(fw * 0.45, fh * 0.55, local.range(-10, 10), () => { context.scale(k, k); old_label(context, local); });
        }
        if (reused && which === 'back') at(fw * 0.62, fh * 0.45, local.range(-12, 12), () => marker(context, local, local.pick(SCRAWLS), Math.min(34, fh * 0.2)));
        if (local.chance(0.35)) {
            // Tape stuck across the top edge, bent over from the lid.
            const len = Math.min(fh * 0.5, local.range(50, 110));
            at(local.range(fw * 0.15, fw * 0.85), len / 2 - 4, 90 + local.range(-6, 6), () => tape_patch(context, local, len));
        }
        if (extras.hole && which === 'right') at(fw * local.range(0.3, 0.7), fh * local.range(0.5, 0.8), local.range(0, 180), () => puncture(context, local, local.range(10, 18)));
        if (extras.stain && which === 'left') at(fw * 0.4, fh * 0.75, 0, () => stain(context, local, local.range(20, 45)), true);
        if (heavy && long && look.style === 'machine') at(fw * 0.16, fh * 0.2, -4, () => marker(context, local, `${Math.round(look.weight_kg)} KG`, Math.min(36, fh * 0.12)));
    });
    return {
        top,
        front: side(w, h, 'front'),
        back: side(w, h, 'back'),
        left: side(d, h, 'left'),
        right: side(d, h, 'right'),
        bottom: face(w, d, tone, 'y', (context, ppm) => {
            weather(context, new Rng(rng.int(1, 1e9)), w, d, ppm, rough * 1.5);
            place(context, ppm, w * 0.2, d * 0.75, 0, () => box_certificate(context, heavy, ink), true);
        }),
    };
}
