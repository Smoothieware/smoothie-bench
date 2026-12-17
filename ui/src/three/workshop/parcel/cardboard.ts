// External
import * as THREE from 'three';

// Ours
import { noise_at } from '../textures';

/**
 * Procedural cardboard: kraft fibre, the corrugation showing through the liner, cut edges with their flutes. Every
 * drawing is seeded, so a parcel looks the same after each room rebuild. Textures made here are shared between
 * parcels and marked `userData.shared`, which `dispose_visual` leaves alone.
 */

/** A seeded random sequence: the same seed gives the same parcel every time. */
export class Rng {
    private state: number;
    public constructor(seed: number) { this.state = (Math.abs(Math.floor(seed)) % 2147483646) + 1; }
    /** 0..1 */
    public next(): number { this.state = (this.state * 48271) % 2147483647; return (this.state - 1) / 2147483646; }
    public range(low: number, high: number): number { return low + (high - low) * this.next(); }
    public int(low: number, high: number): number { return Math.floor(this.range(low, high + 1)); }
    public pick<T>(list: readonly T[]): T { return list[Math.min(list.length - 1, Math.floor(this.next() * list.length))]!; }
    public chance(p: number): boolean { return this.next() < p; }
}

/** A stable number for a text (an item id), the seed of its parcel. */
export function seed_of(text: string): number {
    let hash = 2166136261;
    for (let index = 0; index < text.length; index += 1) hash = Math.imul(hash ^ text.charCodeAt(index), 16777619);
    return (hash >>> 0) % 2147483646;
}

/** Whether a 2D canvas can be drawn here (no DOM in the model export scripts; happy-dom has no 2D context). */
export function can_paint(): boolean {
    if (typeof document === 'undefined') return false;
    try { return document.createElement('canvas').getContext('2d') !== null; } catch { return false; }
}

export function canvas_of(width: number, height: number): { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D } | null {
    if (!can_paint()) return null;
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(4, Math.round(width)); canvas.height = Math.max(4, Math.round(height));
    const context = canvas.getContext('2d');
    return context === null ? null : { canvas, context };
}

/** Marks a texture as shared so disposing one parcel does not free it for the others. */
export function shared<T extends THREE.Texture>(texture: T): T { texture.userData.shared = true; return texture; }

/** Kraft tones: the outer liner of an ordinary box, a darker heavy-duty one, and the paler inner liner. */
export type Kraft = 'outer' | 'heavy' | 'inner' | 'white';
const TONE: Record<Kraft, readonly [number, number, number]> = {
    outer: [196, 151, 100],
    heavy: [176, 132, 84],
    inner: [214, 186, 143],
    white: [232, 226, 214],
};

const tiles = new Map<string, HTMLCanvasElement>();

/**
 * A 512 px square tile of kraft liner that repeats without a seam: mottled pulp, short fibres of both darker and
 * lighter colour, and the faint stripes of the flutes glued under the liner (horizontal in the tile).
 */
export function kraft_tile(tone: Kraft): HTMLCanvasElement | null {
    const known = tiles.get(tone);
    if (known !== undefined) return known;
    const made = canvas_of(512, 512);
    if (made === null) return null;
    const { canvas, context } = made;
    const [r, g, b] = TONE[tone];
    const rng = new Rng(seed_of(`kraft:${tone}`));
    context.fillStyle = `rgb(${r},${g},${b})`;
    context.fillRect(0, 0, 512, 512);
    // Pulp clouds, drawn wrapped so the tile repeats.
    for (let index = 0; index < 90; index += 1) {
        const x = rng.range(0, 512), y = rng.range(0, 512), radius = rng.range(20, 90);
        const shade = rng.range(-14, 12);
        for (const [dx, dy] of [[0, 0], [512, 0], [-512, 0], [0, 512], [0, -512]] as const) {
            const gradient = context.createRadialGradient(x + dx, y + dy, 0, x + dx, y + dy, radius);
            gradient.addColorStop(0, `rgba(${shade > 0 ? '255,240,215' : '70,40,15'},${Math.abs(shade) / 240})`);
            gradient.addColorStop(1, 'rgba(0,0,0,0)');
            context.fillStyle = gradient;
            context.fillRect(x + dx - radius, y + dy - radius, radius * 2, radius * 2);
        }
    }
    // Flutes under the liner: soft light and dark bands about 8 px apart.
    if (tone !== 'white') {
        for (let y = 0; y < 512; y += 8) {
            context.fillStyle = 'rgba(60,35,10,0.045)';
            context.fillRect(0, y, 512, 3);
            context.fillStyle = 'rgba(255,235,200,0.03)';
            context.fillRect(0, y + 4, 512, 2);
        }
    }
    // Fibres.
    for (let index = 0; index < 5200; index += 1) {
        const x = rng.range(0, 512), y = rng.range(0, 512);
        const angle = rng.range(0, Math.PI), length = rng.range(1.5, 7);
        const dark = rng.chance(0.62);
        context.strokeStyle = dark ? `rgba(80,48,20,${rng.range(0.05, 0.22)})` : `rgba(255,236,200,${rng.range(0.05, 0.2)})`;
        context.lineWidth = rng.range(0.4, 1.1);
        context.beginPath();
        context.moveTo(x, y);
        context.lineTo(x + Math.cos(angle) * length, y + Math.sin(angle) * length);
        context.stroke();
    }
    // A few dark specks of recycled pulp.
    for (let index = 0; index < 140; index += 1) {
        context.fillStyle = `rgba(30,20,10,${rng.range(0.15, 0.5)})`;
        context.fillRect(rng.range(0, 512), rng.range(0, 512), rng.range(0.6, 1.8), rng.range(0.6, 1.8));
    }
    tiles.set(tone, canvas);
    return canvas;
}

/** Fills a face canvas with repeated kraft at `px_per_mm`; the flutes run along `flutes`. */
export function fill_kraft(context: CanvasRenderingContext2D, width: number, height: number, tone: Kraft, px_per_mm: number, flutes: 'x' | 'y' = 'x'): void {
    const tile = kraft_tile(tone);
    if (tile === null) { context.fillStyle = `rgb(${TONE[tone].join(',')})`; context.fillRect(0, 0, width, height); return; }
    const pattern = context.createPattern(tile, 'repeat');
    if (pattern === null) return;
    // A flute stripe is 8 px in the tile and about 6 mm on a real box.
    const scale = (px_per_mm * 6) / 8;
    pattern.setTransform(new DOMMatrix().rotate(flutes === 'y' ? 90 : 0).scale(scale));
    context.fillStyle = pattern;
    context.fillRect(0, 0, width, height);
}

const shared_textures = new Map<string, THREE.Texture>();

function remember<T extends THREE.Texture>(key: string, make: () => T | null): T | null {
    const known = shared_textures.get(key) as T | undefined;
    if (known !== undefined) return known;
    const made = make();
    if (made !== null) shared_textures.set(key, shared(made));
    return made;
}

/** Plain kraft for faces nobody prints on (inner liner, flaps' undersides), repeating every 128 mm. */
export function plain_kraft(tone: Kraft): THREE.Texture | null {
    return remember(`plain:${tone}`, () => {
        const tile = kraft_tile(tone);
        if (tile === null) return null;
        const texture = new THREE.CanvasTexture(tile);
        texture.colorSpace = THREE.SRGBColorSpace;
        texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
        return texture;
    });
}

/**
 * The cut edge of corrugated board: the two liners and the wavy flute between them. The texture's u runs along the
 * edge (one wave every 8 mm when the geometry's u is scaled to metres / 0.008) and v across the board.
 */
export function flute_edge(double_wall: boolean): THREE.Texture | null {
    return remember(`edge:${double_wall}`, () => {
        const made = canvas_of(64, 64);
        if (made === null) return null;
        const { canvas, context } = made;
        context.fillStyle = 'rgb(120,86,50)';
        context.fillRect(0, 0, 64, 64);
        const layers = double_wall ? 2 : 1;
        const band = 64 / layers;
        for (let layer = 0; layer < layers; layer += 1) {
            const top = layer * band;
            context.fillStyle = 'rgb(70,46,22)';
            context.fillRect(0, top + band * 0.18, 64, band * 0.64);
            context.strokeStyle = 'rgb(205,165,112)';
            context.lineWidth = band * 0.1;
            context.beginPath();
            for (let x = 0; x <= 64; x += 1) {
                const y = top + band / 2 + Math.sin((x / 64) * Math.PI * 2) * band * 0.27;
                if (x === 0) context.moveTo(x, y); else context.lineTo(x, y);
            }
            context.stroke();
        }
        context.fillStyle = 'rgb(198,156,104)';
        for (let layer = 0; layer <= layers; layer += 1) context.fillRect(0, layer * band - band * 0.09, 64, band * 0.18);
        const texture = new THREE.CanvasTexture(canvas);
        texture.colorSpace = THREE.SRGBColorSpace;
        texture.wrapS = THREE.RepeatWrapping; texture.wrapT = THREE.ClampToEdgeWrapping;
        return texture;
    });
}

/** A soft height map of the flutes for `bumpMap`, so light catches the ribs a little. */
export function flute_bump(): THREE.Texture | null {
    return remember('bump', () => {
        const made = canvas_of(16, 64);
        if (made === null) return null;
        const { canvas, context } = made;
        for (let y = 0; y < 64; y += 1) {
            const value = Math.round(128 + Math.sin((y / 64) * Math.PI * 2 * 8) * 60 + (noise_at(y) - 0.5) * 10);
            context.fillStyle = `rgb(${value},${value},${value})`;
            context.fillRect(0, y, 16, 1);
        }
        const texture = new THREE.CanvasTexture(canvas);
        texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
        return texture;
    });
}

/**
 * Packing tape: glossy, slightly wrinkled, with the odd trapped bubble. `kind` picks brown, clear or printed tape.
 * The texture's u runs along the tape (one repeat per 200 mm when the geometry's u is scaled to metres / 0.2).
 */
export type TapeKind = 'brown' | 'clear' | 'fragile' | 'paper';
export function tape_texture(kind: TapeKind): THREE.Texture | null {
    return remember(`tape:${kind}`, () => {
        const made = canvas_of(512, 64);
        if (made === null) return null;
        const { canvas, context } = made;
        const rng = new Rng(seed_of(`tape:${kind}`));
        const base = kind === 'brown' ? 'rgba(150,96,42,0.93)' : kind === 'clear' ? 'rgba(236,222,190,0.42)' : kind === 'paper' ? 'rgba(190,146,92,0.98)' : 'rgba(246,244,238,0.97)';
        context.fillStyle = base;
        context.fillRect(0, 0, 512, 64);
        // Wrinkles running along and across, and bubbles.
        for (let index = 0; index < 26; index += 1) {
            const x = rng.range(0, 512);
            context.strokeStyle = `rgba(255,255,255,${rng.range(0.05, 0.18)})`;
            context.lineWidth = rng.range(0.6, 2);
            context.beginPath();
            context.moveTo(x, 0);
            context.bezierCurveTo(x + rng.range(-12, 12), 20, x + rng.range(-12, 12), 44, x + rng.range(-8, 8), 64);
            context.stroke();
        }
        for (let index = 0; index < 8; index += 1) {
            context.strokeStyle = `rgba(0,0,0,${rng.range(0.03, 0.08)})`;
            context.lineWidth = 1;
            const y = rng.range(4, 60);
            context.beginPath(); context.moveTo(0, y); context.lineTo(512, y + rng.range(-3, 3)); context.stroke();
        }
        for (let index = 0; index < 5; index += 1) {
            const x = rng.range(10, 500), y = rng.range(8, 56), radius = rng.range(2, 6);
            context.fillStyle = 'rgba(255,255,255,0.22)';
            context.beginPath(); context.ellipse(x, y, radius * 1.6, radius, 0, 0, Math.PI * 2); context.fill();
        }
        if (kind === 'fragile') {
            context.font = 'bold 30px Arial, Helvetica, sans-serif';
            context.textBaseline = 'middle';
            for (let x = 8; x < 512; x += 256) {
                context.fillStyle = '#c8211e';
                context.fillText('FRAGILE', x, 33);
                context.font = 'bold 15px Arial, Helvetica, sans-serif';
                context.fillText('HANDLE WITH CARE', x + 134, 33);
                context.font = 'bold 30px Arial, Helvetica, sans-serif';
            }
            context.fillStyle = '#c8211e';
            context.fillRect(0, 2, 512, 4); context.fillRect(0, 58, 512, 4);
        }
        // Edges catch light.
        context.fillStyle = 'rgba(255,255,255,0.18)';
        context.fillRect(0, 0, 512, 2); context.fillRect(0, 62, 512, 2);
        const texture = new THREE.CanvasTexture(canvas);
        texture.colorSpace = THREE.SRGBColorSpace;
        texture.wrapS = THREE.RepeatWrapping; texture.wrapT = THREE.ClampToEdgeWrapping;
        return texture;
    });
}

/**
 * Scales the texture coordinates of one face of a `BoxGeometry` (0 +x, 1 -x, 2 +y, 3 -y, 4 +z, 5 -z) into the
 * rectangle u0..u1, v0..v1, so several meshes can share one painted canvas, or a repeating texture tiles in metres.
 */
export function face_uv(geometry: THREE.BufferGeometry, face: number, u0: number, u1: number, v0: number, v1: number): void {
    const uv = geometry.getAttribute('uv') as THREE.BufferAttribute;
    for (let vertex = face * 4; vertex < face * 4 + 4; vertex += 1) {
        uv.setXY(vertex, u0 + (u1 - u0) * uv.getX(vertex), v0 + (v1 - v0) * uv.getY(vertex));
    }
    uv.needsUpdate = true;
}
