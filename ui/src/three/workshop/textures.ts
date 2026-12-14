// External
import * as THREE from 'three';

/** Draws a small canvas texture; plain white where no 2D canvas exists (unit tests). */
export function paint(width: number, height: number, draw: (context: CanvasRenderingContext2D) => void): THREE.CanvasTexture {
    const canvas = document.createElement('canvas');
    canvas.width = width; canvas.height = height;
    const context = canvas.getContext('2d');
    if (context !== null) draw(context);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.wrapS = THREE.RepeatWrapping; texture.wrapT = THREE.RepeatWrapping;
    return texture;
}

/** A repeatable pseudo random number in 0..1, so every visit sees the same grain. */
export function noise_at(seed: number): number {
    const value = Math.sin(seed * 127.1 + 311.7) * 43758.5453;
    return value - Math.floor(value);
}

/** Wooden boards with grain lines; `base` is the lightest tone as [r, g, b]. */
export function wood(base: readonly [number, number, number], boards: number): THREE.CanvasTexture {
    return paint(512, 512, context => {
        const board = 512 / boards;
        for (let row = 0; row < boards; row += 1) {
            const shade = 0.82 + noise_at(row + 3) * 0.28;
            context.fillStyle = `rgb(${base.map(v => Math.round(v * shade)).join(',')})`;
            context.fillRect(0, row * board, 512, board);
            for (let line = 0; line < 40; line += 1) {
                const y = row * board + noise_at(row * 50 + line) * board;
                context.strokeStyle = `rgba(40,20,5,${0.05 + noise_at(line + row) * 0.12})`;
                context.lineWidth = 1 + noise_at(line * 3) * 2;
                context.beginPath();
                context.moveTo(0, y);
                context.bezierCurveTo(170, y + noise_at(line) * 12 - 6, 340, y - noise_at(line + 9) * 12 + 6, 512, y);
                context.stroke();
            }
            context.fillStyle = 'rgba(0,0,0,0.45)';
            context.fillRect(0, row * board, 512, 2);
            context.fillRect(noise_at(row * 7) * 512, row * board, 2, board);
        }
    });
}

/** Painted brickwork. */
export function brick(): THREE.CanvasTexture {
    return paint(512, 512, context => {
        context.fillStyle = '#59636b';
        context.fillRect(0, 0, 512, 512);
        for (let row = 0; row < 16; row += 1) {
            for (let column = -1; column < 8; column += 1) {
                const shade = 90 + noise_at(row * 31 + column) * 26;
                context.fillStyle = `rgb(${shade},${shade + 12},${shade + 20})`;
                context.fillRect(column * 64 + (row % 2) * 32 + 2, row * 32 + 2, 60, 28);
            }
        }
    });
}
