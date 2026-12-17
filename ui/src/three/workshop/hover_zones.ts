// External
import * as THREE from 'three';

// Ours
import { CORE, FRAME } from './zone_raster';

/** What a click on a spot of a machine does: step up to it (core) or select it (frame). */
export type Zone = 'core' | 'frame';

/** Grid of sampled cells over a machine's screen box. */
interface Grid { cols: number; rows: number; cell: number; cell_y: number; zones: (Zone | null)[] }

interface Shape { zone: Zone; loops: Array<Array<[number, number]>>; sketch: Array<Array<[number, number]>>; label: [number, number]; count: number }

const COLOUR: Record<Zone, { line: string; tint: string; words: string }> = {
    core: { line: '#4ade80', tint: '74,222,128', words: 'Use machine' },
    frame: { line: '#ffb454', tint: '255,180,84', words: 'Select machine' },
};
/** The camera must rest this long before a machine is sampled. */
const REST_MS = 60;
const FADE_MS = 90;

/** Dilate a mask by one cell, then fill every hole in it. */
function close_mask(mask: Uint8Array, cols: number, rows: number): Uint8Array {
    const grown = new Uint8Array(mask.length);
    for (let y = 0; y < rows; y += 1) for (let x = 0; x < cols; x += 1) {
        if (mask[y * cols + x] === 0) continue;
        for (let dy = -1; dy <= 1; dy += 1) for (let dx = -1; dx <= 1; dx += 1) {
            const [nx, ny] = [x + dx, y + dy];
            if (nx >= 0 && ny >= 0 && nx < cols && ny < rows) grown[ny * cols + nx] = 1;
        }
    }
    // Empty cells that cannot reach the border are holes.
    const outside = new Uint8Array(mask.length);
    const stack: number[] = [];
    const push = (x: number, y: number): void => { const at = y * cols + x; if (grown[at] === 0 && outside[at] === 0) { outside[at] = 1; stack.push(at); } };
    for (let x = 0; x < cols; x += 1) { push(x, 0); push(x, rows - 1); }
    for (let y = 0; y < rows; y += 1) { push(0, y); push(cols - 1, y); }
    for (let at = stack.pop(); at !== undefined; at = stack.pop()) {
        const [x, y] = [at % cols, Math.floor(at / cols)];
        if (x > 0) push(x - 1, y);
        if (x < cols - 1) push(x + 1, y);
        if (y > 0) push(x, y - 1);
        if (y < rows - 1) push(x, y + 1);
    }
    for (let at = 0; at < grown.length; at += 1) if (outside[at] === 0) grown[at] = 1;
    return grown;
}

/** Closed outlines around the filled cells, in cell-corner coordinates. */
function trace(mask: Uint8Array, cols: number, rows: number): Array<Array<[number, number]>> {
    const is_set = (x: number, y: number): boolean => x >= 0 && y >= 0 && x < cols && y < rows && mask[y * cols + x] === 1;
    const edges = new Map<number, Array<[number, number]>>();
    const key = (x: number, y: number): number => y * (cols + 1) + x;
    const add = (ax: number, ay: number, bx: number, by: number): void => {
        const list = edges.get(key(ax, ay));
        if (list === undefined) edges.set(key(ax, ay), [[bx, by]]); else list.push([bx, by]);
    };
    for (let y = 0; y < rows; y += 1) for (let x = 0; x < cols; x += 1) {
        if (!is_set(x, y)) continue;
        if (!is_set(x, y - 1)) add(x, y, x + 1, y);
        if (!is_set(x + 1, y)) add(x + 1, y, x + 1, y + 1);
        if (!is_set(x, y + 1)) add(x + 1, y + 1, x, y + 1);
        if (!is_set(x - 1, y)) add(x, y + 1, x, y);
    }
    const loops: Array<Array<[number, number]>> = [];
    for (const [start_key, list] of edges) {
        while (list.length > 0) {
            const loop: Array<[number, number]> = [[start_key % (cols + 1), Math.floor(start_key / (cols + 1))]];
            let to = list.pop();
            while (to !== undefined) {
                loop.push(to);
                if (key(to[0], to[1]) === start_key) break;
                to = edges.get(key(to[0], to[1]))?.pop();
            }
            if (loop.length > 4) loops.push(loop);
        }
    }
    return loops;
}

/** Round the corners: each pass cuts every corner at a quarter of its sides. */
function round_loop(loop: Array<[number, number]>, passes: number): Array<[number, number]> {
    let points = loop.slice(0, -1);
    for (let pass = 0; pass < passes; pass += 1) {
        const next: Array<[number, number]> = [];
        points.forEach((a, index) => {
            const b = points[(index + 1) % points.length] as [number, number];
            next.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]], [0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        });
        points = next;
    }
    return points;
}

/** A loop drawn as if by hand: resampled and pushed sideways by a slow, uneven wobble (the same loop and seed always give the same line). */
function wobble(loop: Array<[number, number]>, seed: number, amount: number): Array<[number, number]> {
    const out: Array<[number, number]> = [];
    let along = 0;
    for (let at = 0; at < loop.length; at += 1) {
        const [a, b] = [loop[at] as [number, number], loop[(at + 1) % loop.length] as [number, number]];
        const length = Math.hypot(b[0] - a[0], b[1] - a[1]);
        if (length === 0) continue;
        const [nx, ny] = [-(b[1] - a[1]) / length, (b[0] - a[0]) / length];
        for (let step = 0; step < length; step += 6) {
            const t = along + step;
            const push = amount * (Math.sin(t / 21 + seed) * 0.7 + Math.sin(t / 8.3 + seed * 2.1) * 0.4);
            out.push([a[0] + ((b[0] - a[0]) * step) / length + nx * push, a[1] + ((b[1] - a[1]) * step) / length + ny * push]);
        }
        along += length;
    }
    return out;
}

/**
 * Dashed, hand-drawn-looking, rounded outlines over the machine under the pointer, one colour where a click steps up to it (the core) and another
 * where a click only selects it (the frame). The zones are not drawn from guesses: every cell of a coarse grid over the machine is
 * asked the same question a click asks (`sample`), so the outline is exactly where the click does that.
 */
export class HoverZones {
    private readonly layer: HTMLCanvasElement;
    private readonly pen: CanvasRenderingContext2D | null;
    private target: { id: string; group: THREE.Object3D } | null = null;
    private grid: Grid | null = null;
    private shapes: Shape[] = [];
    private pointer: Zone | null = null;
    /** Where the pointer is, in canvas pixels: labels keep clear of it. */
    private at: readonly [number, number] | null = null;
    private pose = '';
    private is_done = false;
    private moved_at = 0;
    private shown_at = 0;
    private handle = 0;
    private is_contrast = false;
    private is_calm = false;

    public constructor(
        private readonly canvas: HTMLCanvasElement,
        private readonly camera: () => THREE.Camera,
        /** What a click on each texel of a view `width` by `height` texels would hit on the machine (see `ZoneRaster`). */
        private readonly raster: (id: string, width: number, height: number) => Uint8Array,
    ) {
        this.layer = document.createElement('canvas');
        this.layer.setAttribute('aria-hidden', 'true');
        this.layer.dataset.testid = 'hover-zones';
        Object.assign(this.layer.style, { position: 'fixed', pointerEvents: 'none', zIndex: '1', left: '0', top: '0' });
        this.pen = this.layer.getContext('2d');
        canvas.after(this.layer);
        if (import.meta.env.DEV) (window as unknown as { __zones?: () => unknown }).__zones = () => ({ target: this.target?.id ?? null, grid: this.grid === null ? null : { cols: this.grid.cols, rows: this.grid.rows, cell: this.grid.cell, core: this.grid.zones.filter(z => z === 'core').length, frame: this.grid.zones.filter(z => z === 'frame').length }, shapes: this.shapes.map(shape => ({ zone: shape.zone, loops: shape.loops.length, count: shape.count })), is_done: this.is_done, layer: [this.layer.width, this.layer.height] });
    }

    public set_contrast(value: boolean): void { this.is_contrast = value; }
    public set_calm(value: boolean): void { this.is_calm = value; }

    /** The zone the pointer is over now (it takes the tint), or null. */
    public set_pointer(zone: Zone | null, at: readonly [number, number] | null = null): void { this.pointer = zone; this.at = at; }

    /** The machine to outline, or null for none. */
    public show(target: { id: string; group: THREE.Object3D } | null): void {
        if (target?.id === this.target?.id) return;
        this.target = target;
        this.grid = null;
        this.shapes = [];
        this.pose = '';
        this.is_done = false;
        this.shown_at = performance.now();
        if (target !== null && this.handle === 0) this.handle = requestAnimationFrame(this.tick);
        if (target === null) this.clear();
    }

    public dispose(): void {
        cancelAnimationFrame(this.handle);
        this.handle = 0;
        this.layer.remove();
    }

    private clear(): void {
        this.pen?.clearRect(0, 0, this.layer.width, this.layer.height);
    }

    /** The camera and the machine's place, as one string: when it changes the zones are sampled again. */
    private pose_of(group: THREE.Object3D): string {
        const camera = this.camera();
        camera.updateMatrixWorld();
        group.updateWorldMatrix(true, false);
        return `${camera.matrixWorld.elements.join(',')}|${group.matrixWorld.elements.join(',')}`;
    }

    private fit_layer(): { width: number; height: number } {
        const rect = this.canvas.getBoundingClientRect();
        const ratio = Math.min(window.devicePixelRatio, 2);
        const [w, h] = [Math.round(rect.width * ratio), Math.round(rect.height * ratio)];
        if (this.layer.width !== w || this.layer.height !== h) { this.layer.width = w; this.layer.height = h; }
        Object.assign(this.layer.style, { left: `${rect.left}px`, top: `${rect.top}px`, width: `${rect.width}px`, height: `${rect.height}px` });
        return { width: rect.width, height: rect.height };
    }

    /** Read what a click would hit everywhere in the view, in one pass of the graphics card. */
    private sample_all(id: string, width: number, height: number): void {
        const cell = Math.max(5, Math.round(Math.max(width, height) / 220));
        const [cols, rows] = [Math.ceil(width / cell), Math.ceil(height / cell)];
        const texels = this.raster(id, cols, rows);
        const zones: (Zone | null)[] = Array.from(texels, value => (value === CORE ? 'core' : value === FRAME ? 'frame' : null));
        this.grid = { cols, rows, cell: width / cols, cell_y: height / rows, zones };
    }

    private build(): void {
        const grid = this.grid;
        const is_first = this.shapes.length === 0;
        this.shapes = [];
        if (grid === null) return;
        let core_mask: Uint8Array | null = null;
        for (const zone of ['core', 'frame'] as const) {
            const raw = new Uint8Array(grid.zones.length);
            let count = 0, sum_x = 0, sum_y = 0;
            grid.zones.forEach((value, at) => { if (value === zone) { raw[at] = 1; count += 1; sum_x += at % grid.cols; sum_y += Math.floor(at / grid.cols); } });
            if (count < 2) continue;
            const mask = close_mask(raw, grid.cols, grid.rows);
            // The zones never overlap: the frame's outline goes round the core, not under it.
            if (zone === 'core') core_mask = mask;
            else if (core_mask !== null) for (let at = 0; at < mask.length; at += 1) if (core_mask[at] === 1) mask[at] = 0;
            const loops = trace(mask, grid.cols, grid.rows).map(loop => round_loop(loop, 2).map(([x, y]): [number, number] => [x * grid.cell, y * grid.cell_y]));
            // The label sits on the sampled cell nearest the zone's centre of mass, so it is always on the zone.
            const [mx, my] = [sum_x / count, sum_y / count];
            let best = -1, best_distance = Infinity;
            grid.zones.forEach((value, at) => {
                if (value !== zone) return;
                const distance = Math.hypot((at % grid.cols) - mx, Math.floor(at / grid.cols) - my);
                if (distance < best_distance) { best = at; best_distance = distance; }
            });
            this.shapes.push({ zone, loops: loops.map(loop => wobble(loop, 1.3, 1.7)), sketch: loops.map(loop => wobble(loop, 4.1, 1.5)), count, label: [((best % grid.cols) + 0.5) * grid.cell, (Math.floor(best / grid.cols) + 0.5) * grid.cell_y] });
        }
        if (is_first) this.shown_at = performance.now();
    }

    private readonly tick = (): void => {
        this.handle = 0;
        const target = this.target;
        if (target === null) return;
        this.handle = requestAnimationFrame(this.tick);
        const { width, height } = this.fit_layer();
        const pose = this.pose_of(target.group);
        const now = performance.now();
        // Sample at once on the first frame, then again at most every REST_MS while the view moves: the outlines never wait for the camera to be still.
        if (pose !== this.pose) { this.pose = pose; this.is_done = false; }
        if (!this.is_done && (this.grid === null || now - this.moved_at >= REST_MS)) {
            this.moved_at = now;
            this.sample_all(target.id, width, height); this.build(); this.is_done = true;
        }
        this.paint(width, height, now);
    };

    /** The zone under the pointer, read from the sampled cells so it always agrees with what is drawn. */
    private zone_under_pointer(): Zone | null {
        const grid = this.grid;
        if (grid === null || this.at === null) return this.pointer;
        const [x, y] = [Math.floor(this.at[0] / grid.cell), Math.floor(this.at[1] / grid.cell_y)];
        if (x < 0 || y < 0 || x >= grid.cols || y >= grid.rows) return null;
        // Cells are samples: a neighbour of the pointer's own cell settles a pointer on an edge.
        return grid.zones[y * grid.cols + x] ?? this.pointer;
    }

    private paint(width: number, height: number, now: number): void {
        const pen = this.pen;
        if (pen === null) return;
        const hot = this.zone_under_pointer();
        const ratio = this.layer.width / Math.max(1, width);
        pen.setTransform(ratio, 0, 0, ratio, 0, 0);
        pen.clearRect(0, 0, width, height);
        // While the room is sampled again after a camera move the old outlines stay, dimmed, instead of blinking out.
        const fade = (this.is_calm ? 1 : Math.min(1, (now - this.shown_at) / FADE_MS));
        if (fade <= 0 || this.shapes.length === 0) return;
        const march = this.is_calm ? 0 : -(now / 45) % 16;
        const line = this.is_contrast ? 3 : 2;
        for (const shape of this.shapes) {
            const colour = COLOUR[shape.zone];
            const is_hot = hot === shape.zone;
            pen.globalAlpha = fade * (is_hot ? 1 : 0.8);
            pen.beginPath();
            for (const loop of shape.loops) {
                loop.forEach(([x, y], index) => { if (index === 0) pen.moveTo(x, y); else pen.lineTo(x, y); });
                pen.closePath();
            }
            pen.fillStyle = `rgba(${colour.tint},${is_hot ? 0.26 : 0.07})`;
            pen.fill('evenodd');
            pen.lineJoin = 'round';
            pen.lineCap = 'round';
            // No dark backing: a bold coloured dash on nothing, drawn twice and slightly apart, like a pen that went over it again.
            pen.strokeStyle = colour.line;
            pen.shadowColor = colour.line;
            pen.shadowBlur = is_hot ? 10 : 0;
            pen.setLineDash([12, 9]);
            pen.lineDashOffset = march;
            pen.lineWidth = (is_hot ? line + 2 : line + 1);
            this.stroke_loops(pen, shape.loops);
            pen.shadowBlur = 0;
            pen.globalAlpha = fade * (is_hot ? 0.55 : 0.4);
            pen.setLineDash([7, 13]);
            pen.lineDashOffset = march * 0.7 + 5;
            pen.lineWidth = Math.max(1.5, line - 0.5);
            this.stroke_loops(pen, shape.sketch);
            pen.shadowBlur = 0;
        }
        pen.setLineDash([]);
        // Labels last, so no outline runs over them. When both fall close together the frame's goes below.
        const placed: Array<[number, number]> = [];
        for (const shape of this.shapes) {
            const [x, y0] = shape.label;
            let y = placed.some(([px, py]) => Math.abs(px - x) < 120 && Math.abs(py - y0) < 28) ? y0 + 30 : y0;
            // The pointer's own tooltip sits right beside it: step aside.
            if (this.at !== null && Math.abs(this.at[0] - x) < 130 && Math.abs(this.at[1] - y) < 40) y = this.at[1] + (y >= this.at[1] ? 52 : -52);
            placed.push([x, y]);
            this.label(pen, COLOUR[shape.zone], x, y, hot === shape.zone, fade, width, height);
        }
        pen.globalAlpha = 1;
    }

    private stroke_loops(pen: CanvasRenderingContext2D, loops: Array<Array<[number, number]>>): void {
        pen.beginPath();
        for (const loop of loops) {
            loop.forEach(([x, y], index) => { if (index === 0) pen.moveTo(x, y); else pen.lineTo(x, y); });
            pen.closePath();
        }
        pen.stroke();
    }

    private label(pen: CanvasRenderingContext2D, colour: { line: string; words: string }, x: number, y: number, is_hot: boolean, fade: number, width: number, height: number): void {
        pen.font = `600 ${is_hot ? 13 : 12}px system-ui, sans-serif`;
        const text = colour.words;
        const w = pen.measureText(text).width + 22;
        const h = 24;
        const left = Math.min(width - w - 4, Math.max(4, x - w / 2));
        const top = Math.min(height - h - 4, Math.max(4, y - h / 2 - (is_hot ? 2 : 0)));
        pen.globalAlpha = fade * (is_hot ? 1 : 0.85);
        pen.beginPath();
        pen.roundRect(left, top, w, h, 12);
        pen.fillStyle = is_hot ? colour.line : 'rgba(10,14,24,0.82)';
        pen.fill();
        pen.lineWidth = 1.5;
        pen.strokeStyle = colour.line;
        pen.stroke();
        pen.fillStyle = is_hot ? '#07120b' : colour.line;
        pen.textBaseline = 'middle';
        pen.textAlign = 'center';
        pen.fillText(text, left + w / 2, top + h / 2 + 0.5);
    }
}
